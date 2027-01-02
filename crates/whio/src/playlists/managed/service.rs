use std::sync::Arc;

use chrono::{DateTime, Utc};
use thiserror::Error;
use uuid::Uuid;

use crate::library::domain::{PlaylistId, TrackId};
use crate::platform::clock::Clock;

use super::domain::{
    ManagedPlaylist, ManagedPlaylistProvision, ManagedPlaylistRefresh,
    ManagedPlaylistValidationError, ManagedRefreshOutcome, RefreshRunFinish, RefreshRunRecord,
    RefreshStrategy,
};
use super::storage::{ManagedPlaylistStoreError, PostgresManagedPlaylistStore};

#[derive(Debug, Error)]
pub enum ManagedPlaylistError {
    #[error(transparent)]
    Store(#[from] ManagedPlaylistStoreError),

    #[error(transparent)]
    Validation(#[from] ManagedPlaylistValidationError),

    #[error("track {track_id} is not in the library")]
    UnknownTrack { track_id: TrackId },

    #[error("managed playlist was not found")]
    NotFound,
}

pub struct ManagedPlaylistService {
    store: Arc<PostgresManagedPlaylistStore>,
    clock: Clock,
}

impl ManagedPlaylistService {
    pub fn new(store: Arc<PostgresManagedPlaylistStore>, clock: Clock) -> Self {
        Self { store, clock }
    }

    /// the postgres-backed service on the system clock.
    pub fn from_pool(pool: sqlx::PgPool) -> Self {
        Self::new(
            Arc::new(super::PostgresManagedPlaylistStore::new(pool)),
            Clock::system(),
        )
    }

    pub async fn ensure_system_curator(&self) -> Result<Uuid, ManagedPlaylistError> {
        Ok(self.store.ensure_system_curator().await?)
    }

    pub async fn provision(
        &self,
        spec: &ManagedPlaylistProvision,
    ) -> Result<ManagedPlaylist, ManagedPlaylistError> {
        Ok(self.store.provision(spec).await?)
    }

    pub async fn disable_excess_daily_mixes(
        &self,
        owner_id: Uuid,
        keep_count: usize,
    ) -> Result<u64, ManagedPlaylistError> {
        Ok(self
            .store
            .disable_excess_daily_mixes(owner_id, keep_count)
            .await?)
    }

    /// Every starter playlist, owned by the system curator. Idempotent: a
    /// template provisioned before is returned as it is.
    pub async fn provision_starter(&self) -> Result<Vec<ManagedPlaylist>, ManagedPlaylistError> {
        let curator = self.store.ensure_system_curator().await?;
        let mut provisioned = Vec::new();
        for spec in super::starter::starter_provisions(curator, self.clock.now())? {
            provisioned.push(self.store.provision(&spec).await?);
        }
        Ok(provisioned)
    }

    pub async fn find(
        &self,
        playlist_id: &PlaylistId,
    ) -> Result<Option<ManagedPlaylist>, ManagedPlaylistError> {
        Ok(self.store.find(playlist_id).await?)
    }

    pub async fn apply_refresh(
        &self,
        playlist_id: &PlaylistId,
        refresh: &ManagedPlaylistRefresh,
    ) -> Result<ManagedPlaylist, ManagedPlaylistError> {
        match self.store.apply_refresh(playlist_id, refresh).await? {
            ManagedRefreshOutcome::Applied(playlist) => Ok(*playlist),
            ManagedRefreshOutcome::Missing => Err(ManagedPlaylistError::NotFound),
            ManagedRefreshOutcome::UnknownTrack { track_id } => {
                Err(ManagedPlaylistError::UnknownTrack { track_id })
            }
        }
    }

    pub async fn record_refresh_error(
        &self,
        playlist_id: &PlaylistId,
        error: Option<&str>,
    ) -> Result<bool, ManagedPlaylistError> {
        Ok(self.store.record_refresh_error(playlist_id, error).await?)
    }

    pub async fn list_due(&self, limit: u32) -> Result<Vec<ManagedPlaylist>, ManagedPlaylistError> {
        self.list_due_at(self.clock.now(), limit).await
    }

    pub async fn list_due_at(
        &self,
        now: DateTime<Utc>,
        limit: u32,
    ) -> Result<Vec<ManagedPlaylist>, ManagedPlaylistError> {
        Ok(self.store.list_due(now, limit).await?)
    }

    pub async fn start_run(
        &self,
        playlist_id: &PlaylistId,
        strategy: RefreshStrategy,
    ) -> Result<Uuid, ManagedPlaylistError> {
        self.start_run_at(playlist_id, strategy, self.clock.now())
            .await
    }

    pub async fn start_run_at(
        &self,
        playlist_id: &PlaylistId,
        strategy: RefreshStrategy,
        started_at: DateTime<Utc>,
    ) -> Result<Uuid, ManagedPlaylistError> {
        Ok(self
            .store
            .start_run(playlist_id, strategy, started_at)
            .await?)
    }

    pub async fn finish_run(
        &self,
        run_id: Uuid,
        finish: &RefreshRunFinish,
    ) -> Result<(), ManagedPlaylistError> {
        Ok(self.store.finish_run(run_id, finish).await?)
    }

    pub async fn list_runs(
        &self,
        playlist_id: &PlaylistId,
        limit: u32,
    ) -> Result<Vec<RefreshRunRecord>, ManagedPlaylistError> {
        Ok(self.store.list_runs(playlist_id, limit).await?)
    }

    pub async fn next_refresh_at(
        &self,
        owner_id: Uuid,
        kind: super::domain::ManagedPlaylistKind,
        now: DateTime<Utc>,
        cadence_seconds: u64,
    ) -> Result<DateTime<Utc>, ManagedPlaylistError> {
        Ok(self
            .store
            .next_refresh_at(owner_id, kind, now, cadence_seconds)
            .await?)
    }
}
