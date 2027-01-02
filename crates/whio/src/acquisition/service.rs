use std::{
    collections::HashSet,
    path::{Component, Path, PathBuf},
    sync::Arc,
    time::Duration,
};

use sqlx::PgPool;
use uuid::Uuid;

use crate::integrations::{beets::Beets, musicbrainz::client::MusicBrainzClient, slskd::Slskd};
use crate::library::TrackRepositoryError;
use crate::library::catalogue::{CatalogueError, CompletionService, LibraryService, ProviderError};
use crate::library::domain::{AlbumId, TrackId};
use crate::platform::clock::Clock;

use super::config::AcquisitionConfig;
use super::domain::{AcquisitionOrigin, Attempt, AttemptFile, AttemptState, Request, RequestState};
use super::matching;
use super::ports::{
    AcquisitionTarget, CandidateLimit, ExpectedTrack, ImportError, ImportJob, ImportOutcome,
    ImportedItem, LookupError, MbRecording, Slot, TransferError, TransferHandle, TransferPhase,
    TransferRequest,
};
use super::storage::{self, StorageError};

const SEARCH_LIMIT: u16 = 500;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Step {
    Wait(Duration),
    Done,
}

#[derive(Debug, Clone)]
pub struct RequestOutcome {
    pub request: Request,
    pub created: bool,
}

#[derive(Debug, thiserror::Error)]
pub enum AcquisitionError {
    #[error("the acquisition request does not exist")]
    NotFound,
    #[error("an acquisition provider is unavailable")]
    Unavailable,
    #[error("an acquisition provider rejected the request")]
    Failed,
    #[error(transparent)]
    Repository(#[from] StorageError),
}

enum Pinned {
    NotFound(Option<(usize, Vec<usize>)>),
    Ambiguous(Option<(usize, Vec<usize>)>),
    Unique {
        target: AcquisitionTarget,
        artist: String,
        title: String,
        expected: Vec<ExpectedTrack>,
    },
}

pub struct AcquisitionService {
    pool: PgPool,
    slskd: Arc<Slskd>,
    musicbrainz: Arc<MusicBrainzClient>,
    beets: Arc<Beets>,
    completion: Arc<CompletionService>,
    library: Arc<LibraryService>,
    config: AcquisitionConfig,
    clock: Clock,
}

impl AcquisitionService {
    #[allow(clippy::too_many_arguments)]
    pub fn new(
        pool: PgPool,
        slskd: Arc<Slskd>,
        musicbrainz: Arc<MusicBrainzClient>,
        beets: Arc<Beets>,
        completion: Arc<CompletionService>,
        library: Arc<LibraryService>,
        config: AcquisitionConfig,
        clock: Clock,
    ) -> Self {
        Self {
            pool,
            slskd,
            musicbrainz,
            beets,
            completion,
            library,
            config,
            clock,
        }
    }

    pub async fn request(
        &self,
        origin: AcquisitionOrigin,
    ) -> Result<RequestOutcome, AcquisitionError> {
        let exists = match &origin {
            AcquisitionOrigin::Album(id) => self
                .library
                .album_detail(id, None)
                .await
                .map_err(|_| AcquisitionError::Failed)?
                .is_some(),
            AcquisitionOrigin::Track(id) => self
                .library
                .track(id)
                .await
                .map_err(|_| AcquisitionError::Failed)?
                .is_some(),
            AcquisitionOrigin::Release(_) | AcquisitionOrigin::Recording(_) => true,
        };
        if !exists {
            return Err(AcquisitionError::NotFound);
        }
        let (kind, id) = origin.key();
        if let Some(request) = storage::find_live_by_origin(&self.pool, kind, &id).await? {
            return Ok(RequestOutcome {
                request,
                created: false,
            });
        }
        loop {
            if let Some(request) =
                storage::insert_request(&self.pool, Uuid::now_v7(), &origin).await?
            {
                return Ok(RequestOutcome {
                    request,
                    created: true,
                });
            }
            if let Some(request) = storage::find_live_by_origin(&self.pool, kind, &id).await? {
                return Ok(RequestOutcome {
                    request,
                    created: false,
                });
            }
        }
    }

    pub async fn get(&self, id: Uuid) -> Result<Option<Request>, AcquisitionError> {
        Ok(storage::find_request(&self.pool, id).await?)
    }

    pub async fn live_track_origins(&self) -> Result<Vec<TrackId>, AcquisitionError> {
        Ok(storage::live_track_origins(&self.pool).await?)
    }

    pub async fn list_by_origin(
        &self,
        origin_ids: &[String],
    ) -> Result<Vec<Request>, AcquisitionError> {
        Ok(storage::list_latest_by_origins(&self.pool, origin_ids).await?)
    }

    #[tracing::instrument(skip_all, fields(request_id = %id, state = tracing::field::Empty, attempt = tracing::field::Empty))]
    pub async fn advance(&self, id: Uuid) -> Result<Step, AcquisitionError> {
        loop {
            let request = storage::find_request(&self.pool, id)
                .await?
                .ok_or(AcquisitionError::NotFound)?;
            tracing::Span::current().record("state", request.state.as_str());
            tracing::Span::current().record("attempt", request.attempts);

            let step = match request.state {
                RequestState::Pending => self.pin(&request).await?,
                RequestState::Searching => self.search(&request).await?,
                RequestState::Transferring | RequestState::Importing => {
                    self.advance_attempt(&request).await?
                }
                _ => Some(Step::Done),
            };
            if let Some(step) = step {
                return Ok(step);
            }
        }
    }

    async fn owns(&self, target: &AcquisitionTarget) -> Result<bool, AcquisitionError> {
        let res = match target {
            AcquisitionTarget::Release(id) => self.library.owns_release(&id.to_string()).await,
            AcquisitionTarget::Recording(id) => self.library.owns_recording(&id.to_string()).await,
        };
        res.map_err(|e| match e {
            CatalogueError::Repository(TrackRepositoryError::Unavailable)
            | CatalogueError::Provider(
                ProviderError::Disabled
                | ProviderError::ProviderUnavailable
                | ProviderError::Request(_),
            ) => AcquisitionError::Unavailable,
            _ => AcquisitionError::Failed,
        })
    }

    async fn pin(&self, request: &Request) -> Result<Option<Step>, AcquisitionError> {
        let pinned = match &request.origin {
            AcquisitionOrigin::Album(id) => self.pin_album(id).await?,
            AcquisitionOrigin::Track(id) => self.pin_track(id).await?,
            AcquisitionOrigin::Release(id) => {
                match self.musicbrainz.release(id).await.map_err(map_lookup)? {
                    Some(r) => Pinned::Unique {
                        target: AcquisitionTarget::Release(r.id),
                        artist: r.artist,
                        title: r.title,
                        expected: r.tracks,
                    },
                    None => Pinned::NotFound(None),
                }
            }
            AcquisitionOrigin::Recording(id) => {
                match self.musicbrainz.recording(id).await.map_err(map_lookup)? {
                    Some(r) => recording_pinned(r),
                    None => Pinned::NotFound(None),
                }
            }
        };
        let (state, code, summary) = match pinned {
            Pinned::NotFound(s) => (RequestState::ReleaseNotFound, "release_not_found", s),
            Pinned::Ambiguous(s) => (RequestState::ReleaseAmbiguous, "release_ambiguous", s),
            Pinned::Unique {
                target,
                artist,
                title,
                expected,
            } => {
                storage::set_target(&self.pool, request.id, &target, &artist, &title, &expected)
                    .await?;
                if self.owns(&target).await? {
                    storage::set_state(&self.pool, request.id, RequestState::AlreadyOwned, None)
                        .await?;
                    return Ok(Some(Step::Done));
                }
                storage::set_state(&self.pool, request.id, RequestState::Searching, None).await?;
                return Ok(None);
            }
        };
        let reason = summary.map_or_else(
            || code.to_owned(),
            |(entries, counts)| {
                let c: Vec<_> = counts.iter().map(usize::to_string).collect();
                format!(
                    "{code}: origin {entries} tracks; candidates {}",
                    c.join(",")
                )
            },
        );
        storage::set_state(&self.pool, request.id, state, Some(&reason)).await?;
        Ok(Some(Step::Done))
    }

    async fn pin_album(&self, id: &AlbumId) -> Result<Pinned, AcquisitionError> {
        let Some(detail) = self
            .completion
            .album_detail(id, None)
            .await
            .map_err(|_| AcquisitionError::Failed)?
        else {
            return Ok(Pinned::NotFound(None));
        };
        let artist = detail
            .album
            .album_artist()
            .map(|a| a.name().to_owned())
            .unwrap_or_default();
        let title = detail.album.album().title().to_owned();
        let expected: Vec<ExpectedTrack> = matching::collapse_album_entries(&detail.entries)
            .iter()
            .map(|e| ExpectedTrack {
                disc: e.membership().disc_number().unwrap_or(1),
                position: e
                    .membership()
                    .track_number()
                    .unwrap_or_else(|| u16::try_from(e.membership().position()).unwrap_or(1)),
                title: e.track().title().to_owned(),
                length_ms: e.track().duration_ms().and_then(|d| u32::try_from(d).ok()),
            })
            .collect();
        let candidates = self
            .musicbrainz
            .release_candidates(&artist, &title)
            .await
            .map_err(map_lookup)?;
        let summary = (
            expected.len(),
            candidates.iter().map(|r| r.tracks.len()).collect(),
        );
        Ok(match matching::pin_release(candidates, &expected) {
            matching::Pinned::Unique(r) => Pinned::Unique {
                target: AcquisitionTarget::Release(r.id),
                artist: r.artist,
                title: r.title,
                expected: r.tracks,
            },
            matching::Pinned::NotFound => Pinned::NotFound(Some(summary)),
            matching::Pinned::Ambiguous => Pinned::Ambiguous(Some(summary)),
        })
    }

    async fn pin_track(&self, id: &TrackId) -> Result<Pinned, AcquisitionError> {
        let Some(track) = self
            .library
            .track(id)
            .await
            .map_err(|_| AcquisitionError::Failed)?
        else {
            return Ok(Pinned::NotFound(None));
        };
        let artist = track
            .artists()
            .first()
            .map(|a| a.name().to_owned())
            .unwrap_or_default();
        let title = track.title().to_owned();
        let length_ms = track.duration_ms().and_then(|d| u32::try_from(d).ok());
        let candidates = self
            .musicbrainz
            .recording_candidates(&artist, &title)
            .await
            .map_err(map_lookup)?;
        Ok(
            match matching::pin_recording(candidates, &title, length_ms) {
                matching::Pinned::Unique(rec) => recording_pinned(rec),
                matching::Pinned::NotFound => Pinned::NotFound(None),
                matching::Pinned::Ambiguous => Pinned::Ambiguous(None),
            },
        )
    }

    async fn search(&self, request: &Request) -> Result<Option<Step>, AcquisitionError> {
        if !request.candidates.is_empty() {
            return self.next_attempt(request).await;
        }
        let Some(target) = request.target else {
            return Ok(Some(Step::Done));
        };
        let artist = request.artist.as_deref().unwrap_or_default();
        let title = request.title.as_deref().unwrap_or_default();
        let limit = CandidateLimit::new(SEARCH_LIMIT).expect("valid");
        for text in matching::query_texts(artist, title) {
            let candidates = self
                .slskd
                .search(&text, limit)
                .await
                .map_err(map_transfer)?;
            let accepted = match target {
                AcquisitionTarget::Release(_) => {
                    let lens: Vec<_> = request
                        .expected_tracks
                        .iter()
                        .map(|t| t.length_ms)
                        .collect();
                    matching::accepted_for_release(
                        candidates,
                        request.expected_tracks.len(),
                        &lens,
                        self.config.candidate_budget,
                    )
                }
                AcquisitionTarget::Recording(_) => matching::accepted_for_recording(
                    candidates,
                    title,
                    request.expected_tracks.first().and_then(|t| t.length_ms),
                    self.config.candidate_budget,
                ),
            };
            if !accepted.is_empty() {
                storage::set_candidates(&self.pool, request.id, &accepted).await?;
                let mut selected = request.clone();
                selected.candidates = accepted;
                return self.next_attempt(&selected).await;
            }
        }
        storage::set_state(
            &self.pool,
            request.id,
            RequestState::NoCandidate,
            Some("no_candidate"),
        )
        .await?;
        Ok(Some(Step::Done))
    }

    async fn next_attempt(&self, request: &Request) -> Result<Option<Step>, AcquisitionError> {
        let previous = storage::load_attempts(&self.pool, request.id).await?;
        let mut users: HashSet<String> = previous
            .iter()
            .flat_map(|a| &a.files)
            .map(|f| f.input().user().to_owned())
            .collect();
        for (idx, candidate) in request.candidates.iter().enumerate() {
            let number = u16::try_from(idx + 1).map_err(|_| AcquisitionError::Failed)?;
            if previous.iter().any(|a| a.number == number) {
                continue;
            }
            if candidate.files.is_empty() {
                storage::set_state(
                    &self.pool,
                    request.id,
                    RequestState::NoCandidate,
                    Some("no_candidate"),
                )
                .await?;
                return Ok(Some(Step::Done));
            }
            let user = candidate.user().ok_or(AcquisitionError::Failed)?;
            if !users.insert(user.to_owned()) {
                continue;
            }
            let files: Vec<_> = candidate
                .files
                .iter()
                .map(|f| AttemptFile::new(Uuid::now_v7(), f.clone()))
                .collect();
            storage::start_new_attempt(&self.pool, request.id, number, &files).await?;
            return Ok(None);
        }
        storage::set_state(
            &self.pool,
            request.id,
            RequestState::Exhausted,
            Some("exhausted"),
        )
        .await?;
        Ok(Some(Step::Done))
    }

    async fn advance_attempt(&self, request: &Request) -> Result<Option<Step>, AcquisitionError> {
        let attempts = storage::load_attempts(&self.pool, request.id).await?;
        let Some(attempt) = attempts.last() else {
            return self.next_attempt(request).await;
        };
        match attempt.state {
            AttemptState::Failed => self.next_attempt(request).await,
            AttemptState::Imported => {
                self.finish_attempt(
                    request,
                    attempt,
                    AttemptState::Imported,
                    RequestState::Completed,
                    None,
                    None,
                    &attempt.handles,
                    &attempt.delivered,
                    &attempt.imported,
                )
                .await
            }
            AttemptState::Importing => self.import_phase(request, attempt).await,
            AttemptState::Transferring => self.transfer_phase(request, attempt).await,
        }
    }

    async fn transfer_phase(
        &self,
        request: &Request,
        attempt: &Attempt,
    ) -> Result<Option<Step>, AcquisitionError> {
        if attempt.handles.is_empty() || attempt.handles.iter().any(Option::is_none) {
            if attempt.files.is_empty() {
                storage::record_attempt(
                    &self.pool,
                    request.id,
                    attempt.number,
                    AttemptState::Failed,
                    Some("no_candidate"),
                    &[],
                    &[],
                    &[],
                    RequestState::NoCandidate,
                    Some("no_candidate"),
                )
                .await?;
                return Ok(Some(Step::Done));
            }
            let reqs: Vec<_> = attempt
                .files
                .iter()
                .map(|f| TransferRequest {
                    key: f.key(),
                    input: f.input().clone(),
                })
                .collect();
            let slots = self.slskd.start(&reqs).await.map_err(map_transfer)?;
            let handles: Vec<Option<String>> = slots
                .iter()
                .map(|s| match s {
                    Slot::Accepted(h) => Some(h.as_str().to_owned()),
                    _ => None,
                })
                .collect();
            if slots.len() != attempt.files.len()
                || !slots.iter().all(|s| matches!(s, Slot::Accepted(_)))
            {
                return self
                    .finish_attempt(
                        request,
                        attempt,
                        AttemptState::Failed,
                        RequestState::Transferring,
                        Some("rejected"),
                        None,
                        &handles,
                        &[],
                        &[],
                    )
                    .await;
            }
            storage::record_attempt(
                &self.pool,
                request.id,
                attempt.number,
                AttemptState::Transferring,
                None,
                &handles,
                &[],
                &[],
                RequestState::Transferring,
                None,
            )
            .await?;
            return Ok(None);
        }

        let handles: Vec<_> = attempt
            .handles
            .iter()
            .flatten()
            .map(|h| TransferHandle::new(h.clone()))
            .collect();
        let slots = self.slskd.status(&handles).await.map_err(map_transfer)?;
        if slots.len() != handles.len() {
            return Err(AcquisitionError::Failed);
        }

        let delivered: Vec<PathBuf> = slots
            .iter()
            .filter_map(|s| match s {
                Slot::Accepted(p) => p.delivered.clone(),
                _ => None,
            })
            .collect();
        let complete = !slots.is_empty()
            && slots.iter().all(|s| matches!(s, Slot::Accepted(p) if p.phase == TransferPhase::ReportedComplete && p.delivered.is_some()));
        let expired = self.clock.now()
            >= attempt.created_at
                + chrono::Duration::from_std(self.config.transfer_timeout).unwrap_or_default();

        if complete {
            let mut ready = true;
            for path in &delivered {
                match self.check_staged(path) {
                    Ok(Some(_)) => {}
                    Ok(None) => ready = false,
                    Err(()) => {
                        return self
                            .fail_attempt(request, attempt, "staging_conflict", &delivered)
                            .await;
                    }
                }
            }
            if ready {
                storage::record_attempt(
                    &self.pool,
                    request.id,
                    attempt.number,
                    AttemptState::Importing,
                    None,
                    &attempt.handles,
                    &delivered,
                    &[],
                    RequestState::Importing,
                    None,
                )
                .await?;
                return Ok(None);
            }
            if !expired {
                return Ok(Some(Step::Wait(self.config.poll)));
            }
        }

        let failed = slots.iter().any(|s| match s {
            Slot::Missing | Slot::Rejected(_) => true,
            Slot::Accepted(p) => {
                matches!(p.phase, TransferPhase::Failed | TransferPhase::Cancelled)
            }
        });
        if failed || expired {
            return self
                .fail_attempt(
                    request,
                    attempt,
                    if failed {
                        "transfer_failed"
                    } else {
                        "transfer_timeout"
                    },
                    &delivered,
                )
                .await;
        }
        Ok(Some(Step::Wait(self.config.poll)))
    }

    async fn import_phase(
        &self,
        request: &Request,
        attempt: &Attempt,
    ) -> Result<Option<Step>, AcquisitionError> {
        let Some(target) = request.target else {
            return Ok(Some(Step::Done));
        };
        if self.owns(&target).await? {
            return self
                .finish_attempt(
                    request,
                    attempt,
                    AttemptState::Imported,
                    RequestState::Completed,
                    None,
                    None,
                    &attempt.handles,
                    &attempt.delivered,
                    &attempt.imported,
                )
                .await;
        }
        let delivered = attempt.delivered.clone();
        let paths: Vec<PathBuf> = delivered
            .iter()
            .filter_map(|p| self.check_staged(p).ok().flatten())
            .collect();
        if paths.len() != delivered.len() {
            return self
                .fail_attempt(request, attempt, "staging_conflict", &delivered)
                .await;
        }
        let staging = self
            .config
            .staging_dir()
            .ok_or(AcquisitionError::Failed)?
            .to_owned();
        let (req_id, num) = (request.id, attempt.number);
        let import_path = tokio::task::spawn_blocking(move || {
            build_import_input(&staging, req_id, num, target, &paths)
                .map_err(|_| AcquisitionError::Failed)
        })
        .await
        .map_err(|_| AcquisitionError::Failed)??;

        match self
            .beets
            .import(&ImportJob {
                target,
                path: import_path,
            })
            .await
        {
            Err(ImportError::Unavailable) => Err(AcquisitionError::Unavailable),
            Err(ImportError::Failed { status }) => {
                self.fail_attempt(
                    request,
                    attempt,
                    &format!("import_failed:{status:?}"),
                    &delivered,
                )
                .await
            }
            Err(ImportError::TimedOut) => {
                self.fail_attempt(request, attempt, "import_timed_out", &delivered)
                    .await
            }
            Err(ImportError::Stalled) => {
                self.fail_attempt(request, attempt, "import_stalled", &delivered)
                    .await
            }
            Ok(out) if out.items.is_empty() => {
                self.fail_attempt(request, attempt, "import_skipped", &delivered)
                    .await
            }
            Ok(out) if import_matches(&out, &target, request.expected_tracks.len()) => {
                self.finish_attempt(
                    request,
                    attempt,
                    AttemptState::Imported,
                    RequestState::Completed,
                    None,
                    None,
                    &attempt.handles,
                    &delivered,
                    &out.items,
                )
                .await
            }
            Ok(out) => {
                let reason = out
                    .items
                    .iter()
                    .map(|i| i.path.display().to_string())
                    .collect::<Vec<_>>()
                    .join(", ");
                self.finish_attempt(
                    request,
                    attempt,
                    AttemptState::Failed,
                    RequestState::ImportMismatch,
                    Some("import_mismatch"),
                    Some(&reason),
                    &attempt.handles,
                    &delivered,
                    &out.items,
                )
                .await
            }
        }
    }

    async fn fail_attempt(
        &self,
        request: &Request,
        attempt: &Attempt,
        reason: &str,
        delivered: &[PathBuf],
    ) -> Result<Option<Step>, AcquisitionError> {
        self.finish_attempt(
            request,
            attempt,
            AttemptState::Failed,
            RequestState::Transferring,
            Some(reason),
            None,
            &attempt.handles,
            delivered,
            &[],
        )
        .await
    }

    #[allow(clippy::too_many_arguments)]
    async fn finish_attempt(
        &self,
        request: &Request,
        attempt: &Attempt,
        state: AttemptState,
        req_state: RequestState,
        reason: Option<&str>,
        req_reason: Option<&str>,
        handles: &[Option<String>],
        delivered: &[PathBuf],
        imported: &[ImportedItem],
    ) -> Result<Option<Step>, AcquisitionError> {
        if attempt.state == AttemptState::Transferring {
            for handle in handles.iter().flatten() {
                self.slskd
                    .cancel(&TransferHandle::new(handle.clone()), true)
                    .await
                    .map_err(map_transfer)?;
            }
        }
        if let Some(staging) = self.config.staging_dir() {
            let mut parents = HashSet::new();
            for path in delivered
                .iter()
                .filter_map(|p| self.check_staged(p).ok().flatten())
            {
                if tokio::fs::remove_file(&path).await.is_ok()
                    && let Some(parent) = path.parent()
                {
                    parents.insert(parent.to_path_buf());
                }
            }
            for parent in parents {
                if parent != staging && parent.starts_with(staging) {
                    let _ = tokio::fs::remove_dir(&parent).await;
                }
            }
            if let Ok(Some(dir)) = checked_import_dir(staging, request.id, attempt.number) {
                let _ = tokio::fs::remove_dir_all(dir).await;
            }
        }
        storage::record_attempt(
            &self.pool,
            request.id,
            attempt.number,
            state,
            reason,
            handles,
            delivered,
            imported,
            req_state,
            req_reason,
        )
        .await?;
        Ok(req_state.is_terminal().then_some(Step::Done))
    }

    fn check_staged(&self, relative: &Path) -> Result<Option<PathBuf>, ()> {
        self.config
            .staging_dir()
            .map_or(Err(()), |s| check_staged(s, relative))
    }
}

fn invalid_staging() -> std::io::Error {
    std::io::Error::new(std::io::ErrorKind::InvalidInput, "invalid staging node")
}

fn dir_exists(path: &Path) -> std::io::Result<bool> {
    match std::fs::symlink_metadata(path) {
        Ok(m) if m.is_dir() && !m.file_type().is_symlink() => Ok(true),
        Ok(_) => Err(invalid_staging()),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(false),
        Err(e) => Err(e),
    }
}

fn checked_import_dir(staging: &Path, id: Uuid, number: u16) -> std::io::Result<Option<PathBuf>> {
    if !super::config::root_is_trusted(staging) {
        return Err(invalid_staging());
    }
    let marker = staging.join(".whio-import");
    let dir = marker.join(format!("{id}-{number}"));
    if !dir_exists(staging)? || !dir_exists(&marker)? || !dir_exists(&dir)? {
        return Ok(None);
    }
    for entry in std::fs::read_dir(&dir)? {
        let meta = std::fs::symlink_metadata(entry?.path())?;
        if !meta.is_file() || meta.file_type().is_symlink() {
            return Err(invalid_staging());
        }
    }
    Ok(Some(dir))
}

fn build_import_input(
    staging: &Path,
    id: Uuid,
    number: u16,
    target: AcquisitionTarget,
    paths: &[PathBuf],
) -> std::io::Result<PathBuf> {
    if let Some(existing) = checked_import_dir(staging, id, number)? {
        std::fs::remove_dir_all(existing)?;
    }
    if !dir_exists(staging)? {
        return Err(invalid_staging());
    }
    let marker = staging.join(".whio-import");
    if !dir_exists(&marker)?
        && let Err(e) = std::fs::create_dir(&marker)
        && (e.kind() != std::io::ErrorKind::AlreadyExists || !dir_exists(&marker)?)
    {
        return Err(e);
    }
    let dir = marker.join(format!("{id}-{number}"));
    std::fs::create_dir(&dir)?;
    let mut linked = Vec::with_capacity(paths.len());
    for path in paths {
        let rel = path.strip_prefix(staging).map_err(|_| invalid_staging())?;
        if check_staged(staging, rel).ok().flatten().as_deref() != Some(path.as_path()) {
            return Err(invalid_staging());
        }
        let dest = dir.join(path.file_name().ok_or_else(invalid_staging)?);
        if std::fs::symlink_metadata(&dest).is_ok() {
            return Err(std::io::Error::from(std::io::ErrorKind::AlreadyExists));
        }
        match std::fs::hard_link(path, &dest) {
            Ok(()) => {}
            Err(e) if e.raw_os_error() == Some(libc::EXDEV) => {
                std::fs::copy(path, &dest)?;
            }
            Err(e) => return Err(e),
        }
        linked.push(dest);
    }
    match target {
        AcquisitionTarget::Release(_) => Ok(dir),
        AcquisitionTarget::Recording(_) => linked.into_iter().next().ok_or_else(invalid_staging),
    }
}

fn check_staged(staging: &Path, relative: &Path) -> Result<Option<PathBuf>, ()> {
    if relative.as_os_str().is_empty() || !super::config::root_is_trusted(staging) {
        return Err(());
    }
    let mut path = staging.to_path_buf();
    let mut comps = relative.components().peekable();
    while let Some(c) = comps.next() {
        let Component::Normal(seg) = c else {
            return Err(());
        };
        path.push(seg);
        let meta = match std::fs::symlink_metadata(&path) {
            Ok(m) => m,
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(None),
            Err(_) => return Err(()),
        };
        if meta.file_type().is_symlink()
            || (comps.peek().is_some() && !meta.is_dir())
            || (comps.peek().is_none() && !meta.is_file())
        {
            return Err(());
        }
    }
    Ok(Some(path))
}

fn recording_pinned(rec: MbRecording) -> Pinned {
    Pinned::Unique {
        target: AcquisitionTarget::Recording(rec.id),
        expected: vec![ExpectedTrack {
            disc: 1,
            position: 1,
            title: rec.title.clone(),
            length_ms: rec.length_ms,
        }],
        artist: rec.artist,
        title: rec.title,
    }
}

fn map_lookup(error: LookupError) -> AcquisitionError {
    match error {
        LookupError::Unavailable => AcquisitionError::Unavailable,
        LookupError::Malformed => AcquisitionError::Failed,
    }
}

fn map_transfer(error: TransferError) -> AcquisitionError {
    match error {
        TransferError::Unavailable => AcquisitionError::Unavailable,
        _ => AcquisitionError::Failed,
    }
}

fn import_matches(outcome: &ImportOutcome, target: &AcquisitionTarget, expected: usize) -> bool {
    let wanted = target.id().to_string();
    match target {
        AcquisitionTarget::Release(_) => {
            outcome.items.len() == expected
                && outcome
                    .items
                    .iter()
                    .all(|i| i.release_id.as_deref() == Some(wanted.as_str()))
        }
        AcquisitionTarget::Recording(_) => {
            outcome.items.len() == 1
                && outcome.items[0].recording_id.as_deref() == Some(wanted.as_str())
        }
    }
}
