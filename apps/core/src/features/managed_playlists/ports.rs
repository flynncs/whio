use async_trait::async_trait;
use chrono::{DateTime, Utc};
use uuid::Uuid;

use crate::features::music_library::{
    catalogue::{CatalogueCandidate, CatalogueError, CatalogueMaterializer},
    domain::{PlaylistId, SourceIdentity, TrackId},
};

use super::domain::{
    ManagedPlaylist, ManagedPlaylistProvision, ManagedPlaylistRefresh, ManagedRefreshOutcome,
    RefreshRunFinish, RefreshRunRecord, RefreshStrategy,
};

#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum ManagedPlaylistStoreError {
    #[error("managed playlist data is invalid")]
    InvalidData,

    #[error("managed playlist store is unavailable")]
    Unavailable,
}

#[async_trait]
pub trait ManagedPlaylistStore: Send + Sync {
    async fn ensure_system_curator(&self) -> Result<Uuid, ManagedPlaylistStoreError>;

    async fn provision(
        &self,
        spec: &ManagedPlaylistProvision,
    ) -> Result<ManagedPlaylist, ManagedPlaylistStoreError>;

    async fn disable_excess_daily_mixes(
        &self,
        owner_id: Uuid,
        keep_count: usize,
    ) -> Result<u64, ManagedPlaylistStoreError> {
        let _ = (owner_id, keep_count);
        Ok(0)
    }

    async fn find(
        &self,
        playlist_id: &PlaylistId,
    ) -> Result<Option<ManagedPlaylist>, ManagedPlaylistStoreError>;

    async fn apply_refresh(
        &self,
        playlist_id: &PlaylistId,
        refresh: &ManagedPlaylistRefresh,
    ) -> Result<ManagedRefreshOutcome, ManagedPlaylistStoreError>;

    async fn record_refresh_error(
        &self,
        playlist_id: &PlaylistId,
        error: Option<&str>,
    ) -> Result<bool, ManagedPlaylistStoreError>;

    async fn list_due(
        &self,
        now: DateTime<Utc>,
        limit: u32,
    ) -> Result<Vec<ManagedPlaylist>, ManagedPlaylistStoreError>;

    async fn start_run(
        &self,
        playlist_id: &PlaylistId,
        strategy: RefreshStrategy,
        started_at: DateTime<Utc>,
    ) -> Result<Uuid, ManagedPlaylistStoreError>;

    async fn finish_run(
        &self,
        run_id: Uuid,
        finish: &RefreshRunFinish,
    ) -> Result<(), ManagedPlaylistStoreError>;

    async fn list_runs(
        &self,
        playlist_id: &PlaylistId,
        limit: u32,
    ) -> Result<Vec<RefreshRunRecord>, ManagedPlaylistStoreError>;

    async fn next_refresh_at(
        &self,
        owner_id: Uuid,
        kind: super::domain::ManagedPlaylistKind,
        now: DateTime<Utc>,
        cadence_seconds: u64,
    ) -> Result<DateTime<Utc>, ManagedPlaylistStoreError> {
        let _ = owner_id;
        Ok(super::domain::next_refresh_at_utc(
            kind,
            now,
            cadence_seconds,
        ))
    }
}

/// A library track that may be the studio recording of a music video.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LibraryRecording {
    pub track_id: TrackId,
    pub title: String,
    pub artists: Vec<String>,
    pub duration_ms: Option<u64>,
    /// The track has a local file, so it plays from the owned library.
    pub owned: bool,
}

/// Library tracks a music video might be swapped for.
#[async_trait]
pub trait RecordingLookup: Send + Sync {
    /// Tracks credited to `artist` whose title contains `title_word`, owned
    /// tracks first. A track whose only source is `video` is the video
    /// itself and is left out.
    async fn recordings(
        &self,
        artist: &str,
        title_word: &str,
        video: &SourceIdentity,
        limit: u32,
    ) -> Result<Vec<LibraryRecording>, ManagedPlaylistStoreError>;
}

/// Turns provider candidates into library tracks, in order.
#[async_trait]
pub trait TrackMaterializer: Send + Sync {
    async fn materialize(
        &self,
        candidates: Vec<CatalogueCandidate>,
    ) -> Result<Vec<TrackId>, CatalogueError>;
}

#[async_trait]
impl TrackMaterializer for CatalogueMaterializer {
    async fn materialize(
        &self,
        candidates: Vec<CatalogueCandidate>,
    ) -> Result<Vec<TrackId>, CatalogueError> {
        CatalogueMaterializer::materialize(self, candidates).await
    }
}
