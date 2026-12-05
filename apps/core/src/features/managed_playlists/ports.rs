use async_trait::async_trait;
use chrono::{DateTime, Utc};
use uuid::Uuid;

use crate::features::music_library::domain::PlaylistId;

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
}
