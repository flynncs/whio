use std::{collections::HashMap, collections::hash_map::Entry, sync::Arc};

use chrono::{DateTime, Utc};
use parking_lot::Mutex;
use thiserror::Error;
use uuid::Uuid;

use crate::platform::clock::Clock;

use crate::library::{
    catalogue::{CatalogueError, LibraryService},
    domain::TrackId,
};
use crate::listens::{ListenError, ListenService};
use crate::listens::{
    ListenExtent, ListenOrigin, ListenOutcome, ListenSessionId, ListenSubmission,
};

use crate::playback::domain::{
    ActivitySession, PlaybackClient, PlaybackReport, PlaybackState, ScrobbleMode,
};

pub const SESSION_IDLE_TTL_MS: u64 = 10 * 60 * 1000;
pub const MAX_LIVE_SESSIONS_PER_PRINCIPAL: usize = 16;
pub const QUALIFICATION_LIMIT_MS: u64 = 240_000;

#[derive(Debug, Error)]
pub enum ActivityError {
    #[error("playback report named an unknown track")]
    UnknownTrack,

    #[error("live session identity is invalid")]
    SessionIdentity,

    #[error("music library read failed")]
    Catalogue(#[source] CatalogueError),

    #[error("listen submission failed")]
    Submission(#[source] ListenError),
}

pub struct PlaybackActivityService {
    listens: Arc<ListenService>,
    library: Arc<LibraryService>,
    clock: Clock,
    sessions: Mutex<LiveSessions>,
}

impl PlaybackActivityService {
    pub fn new(listens: Arc<ListenService>, library: Arc<LibraryService>) -> Self {
        Self {
            listens,
            library,
            clock: Clock::system(),
            sessions: Mutex::new(LiveSessions::default()),
        }
    }

    pub fn disabled(library: Arc<LibraryService>) -> Self {
        Self {
            listens: Arc::new(ListenService::disabled()),
            library,
            clock: Clock::system(),
            sessions: Mutex::new(LiveSessions::default()),
        }
    }

    pub fn with_clock(mut self, clock: Clock) -> Self {
        self.clock = clock;
        self
    }

    pub fn now(&self) -> DateTime<Utc> {
        self.clock.now()
    }

    pub async fn report(&self, report: &PlaybackReport) -> Result<ActivitySession, ActivityError> {
        let Some(track) = self
            .library
            .track(report.track_id())
            .await
            .map_err(ActivityError::Catalogue)?
        else {
            return Err(ActivityError::UnknownTrack);
        };

        let threshold = qualification_threshold(track.duration_ms());
        let key = (report.principal(), report.client().clone());

        let (snapshot, skip_submission, submission) = {
            let mut sessions = self.sessions.lock();
            sessions.expire(report.listen_at());

            let (session, skip_submission) = sessions.session_for(report, threshold)?;
            let is_standard = report.scrobble_mode() == ScrobbleMode::Standard;
            let qualified = is_standard && session.listened_ms() >= threshold;
            let early_stop_skip = report.state() == PlaybackState::Stopped
                && is_standard
                && !qualified
                && !session.submitted()
                && session.listened_ms() > 0;
            let submitting = (qualified || early_stop_skip) && !session.submitted();

            if submitting {
                session.mark_submitted();
            }

            let submission = submitting.then(|| {
                ListenSubmission::new(
                    report.principal(),
                    ListenOrigin::ReportPlayback,
                    report.track_id().clone(),
                    report.listen_at(),
                    Some(session.session_id().clone()),
                    Some(ListenExtent::new(
                        session.start_position_ms(),
                        session.listened_ms(),
                        qualified,
                    )),
                )
            });

            let snapshot = session.clone();

            (snapshot, skip_submission, submission)
        };

        if let Some(skip) = skip_submission {
            self.listens
                .submit_listen(&skip)
                .await
                .map_err(ActivityError::Submission)?;
        }

        let Some(submission) = submission else {
            self.sessions.lock().close_stopped(&key);

            return Ok(snapshot);
        };

        if let Err(error) = self.listens.submit_listen(&submission).await {
            self.sessions.lock().release(&key, &submission);

            return Err(ActivityError::Submission(error));
        }

        let mut sessions = self.sessions.lock();
        sessions.finish(&key, &submission);
        sessions.close_stopped(&key);

        Ok(snapshot)
    }

    pub fn now_playing(&self, principal: Uuid, at: DateTime<Utc>) -> Vec<ActivitySession> {
        let mut sessions = self.sessions.lock();
        sessions.expire(at);

        let mut live: Vec<ActivitySession> = sessions
            .live_for(principal)
            .map(|session| session.positioned_at(at))
            .collect();

        live.sort_by(|left, right| left.client().as_str().cmp(right.client().as_str()));

        live
    }

    pub fn expire_idle(&self, at: DateTime<Utc>) -> usize {
        self.sessions.lock().expire(at)
    }

    pub async fn submit_scrobble(
        &self,
        principal: Uuid,
        track_id: &TrackId,
        listen_at: DateTime<Utc>,
    ) -> Result<ListenOutcome, ActivityError> {
        let submission = ListenSubmission::new(
            principal,
            ListenOrigin::SubsonicScrobble,
            track_id.clone(),
            listen_at,
            None,
            None,
        );

        match self.listens.submit_listen(&submission).await {
            Ok(outcome) => {
                self.sessions.lock().mark_scrobbled(principal, track_id);
                Ok(outcome)
            }
            Err(ListenError::UnknownTrack) => Err(ActivityError::UnknownTrack),
            Err(error) => Err(ActivityError::Submission(error)),
        }
    }
}

#[derive(Default)]
struct LiveSessions {
    entries: HashMap<(Uuid, PlaybackClient), ActivitySession>,
}

impl LiveSessions {
    fn session_for(
        &mut self,
        report: &PlaybackReport,
        threshold: u64,
    ) -> Result<(&mut ActivitySession, Option<ListenSubmission>), ActivityError> {
        let key = (report.principal(), report.client().clone());
        let continuing = self.entries.get(&key).is_some_and(|session| {
            session.track_id() == report.track_id() && report.state() != PlaybackState::Starting
        });

        if !continuing && !self.entries.contains_key(&key) {
            self.evict_oldest_for(report.principal());
        }

        match self.entries.entry(key) {
            Entry::Occupied(mut occupied) => {
                if continuing {
                    occupied.get_mut().advance(
                        report.state(),
                        report.position_ms(),
                        report.playback_rate(),
                        report.scrobble_mode(),
                        report.listen_at(),
                    );
                    Ok((occupied.into_mut(), None))
                } else {
                    let skip = replaced_skip_submission(occupied.get(), report);
                    occupied.insert(ActivitySession::start(
                        report,
                        session_identity()?,
                        threshold,
                    ));
                    Ok((occupied.into_mut(), skip))
                }
            }
            Entry::Vacant(vacant) => Ok((
                vacant.insert(ActivitySession::start(
                    report,
                    session_identity()?,
                    threshold,
                )),
                None,
            )),
        }
    }

    fn mark_scrobbled(&mut self, principal: Uuid, track_id: &TrackId) {
        for ((session_principal, _), session) in &mut self.entries {
            if *session_principal == principal && session.track_id() == track_id {
                session.mark_already_submitted();
            }
        }
    }

    fn evict_oldest_for(&mut self, principal: Uuid) {
        let live = self.entries.keys().filter(|key| key.0 == principal).count();

        if live < MAX_LIVE_SESSIONS_PER_PRINCIPAL {
            return;
        }

        let oldest = self
            .entries
            .iter()
            .filter(|(key, _)| key.0 == principal)
            .min_by_key(|(_, session)| (session.keeps_progress(), session.last_event_at()))
            .map(|(key, _)| key.clone());

        if let Some(oldest) = oldest {
            self.entries.remove(&oldest);
        }
    }

    fn expire(&mut self, at: DateTime<Utc>) -> usize {
        let before = self.entries.len();

        self.entries
            .retain(|_, session| session.idle_ms(at) < SESSION_IDLE_TTL_MS);

        before - self.entries.len()
    }

    fn close_stopped(&mut self, key: &(Uuid, PlaybackClient)) {
        let settled = self.entries.get(key).is_some_and(|session| {
            session.state() == PlaybackState::Stopped && !session.submitting()
        });

        if settled {
            self.entries.remove(key);
        }
    }

    fn finish(&mut self, key: &(Uuid, PlaybackClient), submission: &ListenSubmission) {
        let Some(session) = self.entries.get_mut(key) else {
            return;
        };

        if Some(session.session_id()) == submission.session_id() {
            session.finish_submission();
        }
    }

    fn release(&mut self, key: &(Uuid, PlaybackClient), submission: &ListenSubmission) {
        let Some(session) = self.entries.get_mut(key) else {
            return;
        };

        if Some(session.session_id()) == submission.session_id() {
            session.clear_submitted();
        }
    }

    fn live_for(&self, principal: Uuid) -> impl Iterator<Item = &ActivitySession> {
        self.entries.values().filter(move |session| {
            session.principal() == principal && session.state() != PlaybackState::Stopped
        })
    }
}

fn replaced_skip_submission(
    prev: &ActivitySession,
    report: &PlaybackReport,
) -> Option<ListenSubmission> {
    if prev.track_id() == report.track_id()
        || prev.submitted()
        || prev.scrobble_mode() == ScrobbleMode::Ignored
    {
        return None;
    }

    let effective_listened_ms = prev.effective_listened_ms(report.listen_at());
    if effective_listened_ms == 0 || effective_listened_ms >= prev.qualification_threshold_ms() {
        return None;
    }

    let origin = match prev.scrobble_mode() {
        ScrobbleMode::NowPlayingOnly => ListenOrigin::SubsonicScrobble,
        ScrobbleMode::Standard | ScrobbleMode::Ignored => ListenOrigin::ReportPlayback,
    };

    Some(ListenSubmission::new(
        report.principal(),
        origin,
        prev.track_id().clone(),
        report.listen_at(),
        Some(prev.session_id().clone()),
        Some(ListenExtent::new(
            prev.start_position_ms(),
            effective_listened_ms,
            false,
        )),
    ))
}

fn qualification_threshold(duration_ms: Option<u64>) -> u64 {
    duration_ms
        .filter(|duration| *duration > 1)
        .map_or(QUALIFICATION_LIMIT_MS, |duration| {
            (duration / 2).min(QUALIFICATION_LIMIT_MS)
        })
}

fn session_identity() -> Result<ListenSessionId, ActivityError> {
    ListenSessionId::new(Uuid::now_v7().to_string()).map_err(|_| ActivityError::SessionIdentity)
}
