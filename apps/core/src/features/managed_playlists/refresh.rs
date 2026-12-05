//! Refreshing an editorial managed playlist: read its provider playlist,
//! keep the first tracks, swap music videos for studio recordings where a
//! strict match exists, make every track a library track and replace the
//! playlist's tracks in place.
//!
//! A failed refresh leaves the playlist's tracks as they were and records
//! the failure on the run and the playlist.

use std::{collections::HashSet, sync::Arc};

use chrono::{DateTime, Utc};
use serde_json::json;
use thiserror::Error;

use crate::{
    features::music_library::{
        catalogue::{
            CatalogueCandidate, CatalogueProvider, CatalogueSearch, ProviderError, SearchLimit,
            SearchQuery,
        },
        domain::{
            CommentPatch, PlaylistId, ProviderId, SourceIdentity, SourceScope, TrackId,
            YOUTUBE_MUSIC_PROVIDER_ID,
        },
    },
    platform::{
        clock::Clock,
        request::{RequestContext, RequestId},
    },
};

use super::{
    domain::{
        ManagedPlaylist, ManagedPlaylistKind, ManagedPlaylistRefresh, RefreshRunFinish,
        RefreshRunStatus, RefreshStrategy, bounded_error_message,
    },
    editorial::{
        EditorialCatalogue, EditorialPlaylist, EditorialPlaylistTracks, EditorialTrack,
        MAX_PLAYLIST_TRACKS, MoodParams, PlaylistSearch, PlaylistTrackLimit, VideoType,
    },
    ports::{RecordingLookup, TrackMaterializer},
    service::{ManagedPlaylistError, ManagedPlaylistService},
    source_spec::{EditorialOrigin, EditorialSourceSpec},
    studio_match::{SongKey, normalize_title, pick_studio},
};

/// Search results read when looking for a video's studio recording.
const STUDIO_SEARCH_LIMIT: u32 = 5;
/// Library tracks read when looking for a video's studio recording.
const RECORDING_LOOKUP_LIMIT: u32 = 50;
/// Playlist search results read to find a search origin's playlist.
const ORIGIN_SEARCH_LIMIT: u8 = 5;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SkipReason {
    Disabled,
    NotEditorial,
    NotPersonalized,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum RefreshOutcome {
    Refreshed {
        tracks: u32,
        status: RefreshRunStatus,
    },
    Skipped(SkipReason),
}

#[derive(Debug, Error)]
pub enum RefreshError {
    #[error("managed playlist was not found")]
    NotFound,

    /// The provider or library could not be reached; a later attempt may
    /// succeed.
    #[error("refresh failed and may succeed later: {0}")]
    Unavailable(String),

    /// The playlist's source cannot produce tracks as configured.
    #[error("refresh failed: {0}")]
    Failed(String),

    #[error(transparent)]
    Store(#[from] ManagedPlaylistError),
}

impl RefreshError {
    pub fn is_retryable(&self) -> bool {
        matches!(self, Self::Unavailable(_) | Self::Store(_))
    }
}

/// What a refresh found, recorded on its run.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct RefreshStats {
    pub selected: u32,
    pub music_videos: u32,
    pub library_matches: u32,
    pub studio_matches: u32,
    pub kept_videos: u32,
    pub studio_search_failures: u32,
}

struct Built {
    source: SourceIdentity,
    artwork_url: Option<String>,
    tracks: Vec<TrackId>,
    stats: RefreshStats,
}

/// One selected track before materialization: already a library track, or a
/// provider candidate still to become one.
enum Slot {
    Library(TrackId),
    Candidate(Box<CatalogueCandidate>),
}

impl Slot {
    fn candidate(candidate: CatalogueCandidate) -> Self {
        Self::Candidate(Box::new(candidate))
    }
}

pub struct EditorialRefresher {
    playlists: Arc<ManagedPlaylistService>,
    editorial: Arc<dyn EditorialCatalogue>,
    songs: Option<Arc<dyn CatalogueProvider>>,
    recordings: Arc<dyn RecordingLookup>,
    materializer: Arc<dyn TrackMaterializer>,
    clock: Clock,
}

impl EditorialRefresher {
    pub fn new(
        playlists: Arc<ManagedPlaylistService>,
        editorial: Arc<dyn EditorialCatalogue>,
        recordings: Arc<dyn RecordingLookup>,
        materializer: Arc<dyn TrackMaterializer>,
        clock: Clock,
    ) -> Self {
        Self {
            playlists,
            editorial,
            songs: None,
            recordings,
            materializer,
            clock,
        }
    }

    /// Searches this provider for the studio recordings of music videos.
    /// Without one, a video that has no library match stays a video.
    pub fn with_song_search(mut self, songs: Arc<dyn CatalogueProvider>) -> Self {
        self.songs = Some(songs);
        self
    }

    pub fn playlists(&self) -> &Arc<ManagedPlaylistService> {
        &self.playlists
    }

    pub async fn refresh(&self, playlist_id: &PlaylistId) -> Result<RefreshOutcome, RefreshError> {
        let playlist = self
            .playlists
            .find(playlist_id)
            .await?
            .ok_or(RefreshError::NotFound)?;
        if !playlist.enabled {
            return Ok(RefreshOutcome::Skipped(SkipReason::Disabled));
        }
        if !is_editorial(playlist.kind) {
            return Ok(RefreshOutcome::Skipped(SkipReason::NotEditorial));
        }

        let run = self
            .playlists
            .start_run_at(playlist_id, RefreshStrategy::YtmEditorial, self.clock.now())
            .await?;
        let context = RequestContext::new(RequestId::generate());

        let applied = match self.build(&playlist, &context).await {
            Ok(built) => self.apply(&playlist, built).await,
            Err(error) => Err(error),
        };

        match applied {
            Ok((tracks, stats, source)) => {
                let status = if stats.studio_search_failures > 0 {
                    RefreshRunStatus::DegradedFallback
                } else {
                    RefreshRunStatus::Succeeded
                };
                self.playlists
                    .finish_run(
                        run,
                        &finish(
                            self.clock.now(),
                            status,
                            Some(tracks),
                            Some(summary(&stats, &source)),
                            None,
                        ),
                    )
                    .await?;
                Ok(RefreshOutcome::Refreshed { tracks, status })
            }
            Err(error) => {
                let message = error.to_string();
                self.playlists
                    .finish_run(
                        run,
                        &finish(
                            self.clock.now(),
                            RefreshRunStatus::Failed,
                            None,
                            None,
                            Some(&message),
                        ),
                    )
                    .await?;
                self.playlists
                    .record_refresh_error(playlist_id, Some(&message))
                    .await?;
                Err(error)
            }
        }
    }

    async fn apply(
        &self,
        playlist: &ManagedPlaylist,
        built: Built,
    ) -> Result<(u32, RefreshStats, SourceIdentity), RefreshError> {
        let now = self.clock.now();
        let next = next_refresh(now, playlist.cadence.seconds());
        // New provider artwork replaces the stored one and bumps the cover
        // revision; artwork that vanished upstream keeps the last one.
        let current = playlist.artwork_source_url.as_ref().map(|url| url.as_str());
        let artwork = match built.artwork_url.as_deref() {
            Some(url) if Some(url) != current => Some(Some(url)),
            _ => None,
        };
        let count = u32::try_from(built.tracks.len()).unwrap_or(u32::MAX);
        let refresh = ManagedPlaylistRefresh::new(
            None,
            CommentPatch::Keep,
            built.tracks,
            now,
            next,
            artwork,
            artwork.is_some(),
        )
        .map_err(|error| RefreshError::Failed(error.to_string()))?;

        self.playlists
            .apply_refresh(&playlist.playlist_id, &refresh)
            .await
            .map_err(|error| match error {
                ManagedPlaylistError::NotFound => RefreshError::NotFound,
                ManagedPlaylistError::UnknownTrack { track_id } => {
                    RefreshError::Unavailable(format!("track {track_id} vanished during refresh"))
                }
                other => RefreshError::Store(other),
            })?;

        Ok((count, built.stats, built.source))
    }

    async fn build(
        &self,
        playlist: &ManagedPlaylist,
        context: &RequestContext,
    ) -> Result<Built, RefreshError> {
        let spec = EditorialSourceSpec::parse(&playlist.source_spec)
            .map_err(|error| RefreshError::Failed(error.to_string()))?;
        let fetched = self.source_tracks(&spec, context).await?;
        let selected = select_tracks(fetched.tracks, usize::from(spec.max_tracks));

        let mut stats = RefreshStats {
            selected: u32::try_from(selected.len()).unwrap_or(u32::MAX),
            ..RefreshStats::default()
        };
        let mut slots = Vec::with_capacity(selected.len());
        for track in selected {
            if track.video_type != Some(VideoType::Omv) {
                slots.push(Slot::candidate(track.candidate));
                continue;
            }
            stats.music_videos += 1;
            slots.push(
                self.studio_slot(track.candidate, &mut stats, context)
                    .await?,
            );
        }

        let tracks = self.materialize(slots).await?;
        if tracks.is_empty() {
            return Err(RefreshError::Failed(
                "the source playlist has no playable tracks".to_owned(),
            ));
        }

        Ok(Built {
            source: fetched.playlist.source,
            artwork_url: fetched
                .playlist
                .artwork
                .map(|artwork| artwork.reference().to_owned()),
            tracks,
            stats,
        })
    }

    /// The studio recording for a music video: a library track first, then a
    /// strict song search, else the video itself. A studio candidate carries
    /// the video as an alternate source, so a track first made from the video
    /// is upgraded in place.
    async fn studio_slot(
        &self,
        video: CatalogueCandidate,
        stats: &mut RefreshStats,
        context: &RequestContext,
    ) -> Result<Slot, RefreshError> {
        let Some(key) = SongKey::of(&video) else {
            stats.kept_videos += 1;
            return Ok(Slot::candidate(video));
        };

        if let Some(word) = longest_word(&key.title) {
            let artist = video.artists()[0].name();
            let recordings = self
                .recordings
                .recordings(artist, word, video.source(), RECORDING_LOOKUP_LIMIT)
                .await
                .map_err(|error| RefreshError::Unavailable(error.to_string()))?;
            if let Some(recording) = recordings.into_iter().find(|recording| {
                key.matches(
                    &recording.title,
                    recording.artists.iter().map(String::as_str),
                    recording.duration_ms,
                )
            }) {
                stats.library_matches += 1;
                return Ok(Slot::Library(recording.track_id));
            }
        }

        let Some(songs) = &self.songs else {
            stats.kept_videos += 1;
            return Ok(Slot::candidate(video));
        };
        let query = format!(
            "{} {}",
            video.artists()[0].name(),
            normalize_title(video.title())
        );
        let Some(search) = SearchQuery::new(query)
            .ok()
            .zip(SearchLimit::new(STUDIO_SEARCH_LIMIT).ok())
            .map(|(query, limit)| CatalogueSearch::new(query, limit))
        else {
            stats.kept_videos += 1;
            return Ok(Slot::candidate(video));
        };
        match songs.search_tracks(&search, context).await {
            Ok(results) => match pick_studio(&video, &results) {
                Some(studio) => {
                    stats.studio_matches += 1;
                    let mut alternates = studio.alternates().to_vec();
                    if !alternates.contains(video.source()) {
                        alternates.push(video.source().clone());
                    }
                    Ok(Slot::candidate(studio.clone().with_alternates(alternates)))
                }
                None => {
                    stats.kept_videos += 1;
                    Ok(Slot::candidate(video))
                }
            },
            Err(error) => {
                tracing::debug!(%error, "studio search failed; keeping the music video");
                stats.studio_search_failures += 1;
                stats.kept_videos += 1;
                Ok(Slot::candidate(video))
            }
        }
    }

    async fn materialize(&self, slots: Vec<Slot>) -> Result<Vec<TrackId>, RefreshError> {
        let candidates = slots
            .iter()
            .filter_map(|slot| match slot {
                Slot::Candidate(candidate) => Some(candidate.as_ref().clone()),
                Slot::Library(_) => None,
            })
            .collect::<Vec<_>>();
        let mut made = self
            .materializer
            .materialize(candidates)
            .await
            .map_err(|error| RefreshError::Unavailable(error.to_string()))?
            .into_iter();

        let mut seen = HashSet::new();
        let mut tracks = Vec::with_capacity(slots.len());
        for slot in slots {
            let track = match slot {
                Slot::Library(track) => track,
                Slot::Candidate(_) => made.next().ok_or_else(|| {
                    RefreshError::Unavailable("materialization lost a track".to_owned())
                })?,
            };
            if seen.insert(track.clone()) {
                tracks.push(track);
            }
        }
        Ok(tracks)
    }

    async fn source_tracks(
        &self,
        spec: &EditorialSourceSpec,
        context: &RequestContext,
    ) -> Result<EditorialPlaylistTracks, RefreshError> {
        fetch_editorial_tracks(self.editorial.as_ref(), spec, context).await
    }
}

/// Fetches tracks for an `EditorialSourceSpec` using the provided `EditorialCatalogue`.
pub async fn fetch_editorial_tracks(
    editorial: &dyn EditorialCatalogue,
    spec: &EditorialSourceSpec,
    context: &RequestContext,
) -> Result<EditorialPlaylistTracks, RefreshError> {
    let source = match &spec.origin {
        EditorialOrigin::Chart { .. } | EditorialOrigin::ChartGenre { .. } => {
            let country = spec
                .chart_country()
                .ok_or_else(|| RefreshError::Failed("chart country is invalid".to_owned()))?;
            let charts = editorial
                .charts(&country, context)
                .await
                .map_err(provider_failure)?;
            let found = match &spec.origin {
                EditorialOrigin::ChartGenre { genre, .. } => named(charts.genres, genre),
                _ => charts.playlists.into_iter().next(),
            };
            found
                .ok_or_else(|| RefreshError::Failed("the chart has no such playlist".to_owned()))?
                .source
        }
        EditorialOrigin::Mood { category } => {
            let params = mood_params(editorial, category, context).await?;
            editorial
                .mood_playlists(&params, context)
                .await
                .map_err(provider_failure)?
                .into_iter()
                .next()
                .ok_or_else(|| RefreshError::Failed("the mood has no playlists".to_owned()))?
                .source
        }
        EditorialOrigin::Search { query, scope } => {
            let search = PlaylistSearch::new(query, ORIGIN_SEARCH_LIMIT, (*scope).into())
                .map_err(|error| RefreshError::Failed(error.to_string()))?;
            editorial
                .search_playlists(&search, context)
                .await
                .map_err(provider_failure)?
                .into_iter()
                .next()
                .ok_or_else(|| {
                    RefreshError::Failed("the playlist search found nothing".to_owned())
                })?
                .source
        }
        EditorialOrigin::Playlist { playlist_id } => SourceIdentity::new(
            ProviderId::new(YOUTUBE_MUSIC_PROVIDER_ID.to_owned())
                .map_err(|error| RefreshError::Failed(error.to_string()))?,
            SourceScope::Global,
            playlist_id.clone(),
        )
        .map_err(|error| RefreshError::Failed(error.to_string()))?,
    };

    // Read past the kept count, since unplayable and repeated rows drop.
    let limit = spec.max_tracks.saturating_mul(2).min(MAX_PLAYLIST_TRACKS);
    let limit =
        PlaylistTrackLimit::new(limit).map_err(|error| RefreshError::Failed(error.to_string()))?;
    editorial
        .fetch_playlist(&source, limit, context)
        .await
        .map_err(provider_failure)
}

async fn mood_params(
    editorial: &dyn EditorialCatalogue,
    category: &str,
    context: &RequestContext,
) -> Result<MoodParams, RefreshError> {
    editorial
        .mood_categories(context)
        .await
        .map_err(provider_failure)?
        .into_iter()
        .flat_map(|section| section.categories)
        .find(|candidate| candidate.title.eq_ignore_ascii_case(category.trim()))
        .map(|found| found.params)
        .ok_or_else(|| RefreshError::Failed(format!("no mood category is named {category}")))
}

pub fn is_editorial(kind: ManagedPlaylistKind) -> bool {
    matches!(
        kind,
        ManagedPlaylistKind::EditorialChart | ManagedPlaylistKind::EditorialMood
    )
}

/// The first `max` tracks, each source once, in playlist order.
fn select_tracks(tracks: Vec<EditorialTrack>, max: usize) -> Vec<EditorialTrack> {
    let mut seen = HashSet::new();
    tracks
        .into_iter()
        .filter(|track| seen.insert(track.candidate.source().clone()))
        .take(max)
        .collect()
}

fn named(playlists: Vec<EditorialPlaylist>, title: &str) -> Option<EditorialPlaylist> {
    playlists
        .into_iter()
        .find(|playlist| playlist.title.eq_ignore_ascii_case(title.trim()))
}

/// The word of a normalized title most likely to narrow a library lookup.
fn longest_word(title: &str) -> Option<&str> {
    title.split(' ').max_by_key(|word| word.chars().count())
}

fn next_refresh(now: DateTime<Utc>, cadence_seconds: u64) -> DateTime<Utc> {
    i64::try_from(cadence_seconds)
        .ok()
        .and_then(chrono::TimeDelta::try_seconds)
        .and_then(|cadence| now.checked_add_signed(cadence))
        .unwrap_or(DateTime::<Utc>::MAX_UTC)
}

fn provider_failure(error: ProviderError) -> RefreshError {
    match error {
        ProviderError::Request(_)
        | ProviderError::ProviderUnavailable
        | ProviderError::Internal
        | ProviderError::MalformedResponse(_) => RefreshError::Unavailable(error.to_string()),
        ProviderError::Disabled
        | ProviderError::InvalidRequest
        | ProviderError::InvalidCatalogueData(_)
        | ProviderError::CredentialsRejected
        | ProviderError::Access
        | ProviderError::SourceNotFound
        | ProviderError::UnsupportedProvider => RefreshError::Failed(error.to_string()),
    }
}

fn finish(
    finished_at: DateTime<Utc>,
    status: RefreshRunStatus,
    tracks_written: Option<u32>,
    summary_json: Option<serde_json::Value>,
    error: Option<&str>,
) -> RefreshRunFinish {
    RefreshRunFinish {
        finished_at,
        status,
        strategy: RefreshStrategy::YtmEditorial,
        tracks_written,
        tracks_retained: None,
        llm_model: None,
        llm_tokens_in: None,
        llm_tokens_out: None,
        tool_calls_count: None,
        summary_json,
        error_message: bounded_error_message(error),
    }
}

fn summary(stats: &RefreshStats, source: &SourceIdentity) -> serde_json::Value {
    json!({
        "source": {
            "provider_id": source.provider_id().as_str(),
            "external_id": source.external_id(),
        },
        "selected": stats.selected,
        "music_videos": stats.music_videos,
        "library_matches": stats.library_matches,
        "studio_matches": stats.studio_matches,
        "kept_videos": stats.kept_videos,
        "studio_search_failures": stats.studio_search_failures,
    })
}

#[cfg(test)]
#[path = "refresh_tests.rs"]
mod tests;
