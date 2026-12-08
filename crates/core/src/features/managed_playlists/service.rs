use std::sync::Arc;

use chrono::{DateTime, Utc};
use thiserror::Error;
use uuid::Uuid;

use crate::features::music_library::domain::{PlaylistId, TrackId};
use crate::platform::clock::Clock;

use super::domain::{
    ManagedPlaylist, ManagedPlaylistProvision, ManagedPlaylistRefresh,
    ManagedPlaylistValidationError, ManagedRefreshOutcome, RefreshRunFinish, RefreshRunRecord,
    RefreshStrategy,
};
use super::ports::{ManagedPlaylistStore, ManagedPlaylistStoreError};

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
    store: Arc<dyn ManagedPlaylistStore>,
    clock: Clock,
}

impl ManagedPlaylistService {
    pub fn new(store: Arc<dyn ManagedPlaylistStore>, clock: Clock) -> Self {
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

#[cfg(test)]
mod tests {
    use std::sync::Mutex;

    use async_trait::async_trait;

    use super::*;
    use crate::features::managed_playlists::domain::{
        ManagedPlaylistKind, ManagedTags, RefreshCadence, TemplateKey,
    };

    struct FakeStore {
        playlist: ManagedPlaylist,
        refresh_outcome: Mutex<Option<ManagedRefreshOutcome>>,
        observed_due_at: Mutex<Option<DateTime<Utc>>>,
        observed_started_at: Mutex<Option<DateTime<Utc>>>,
    }

    impl FakeStore {
        fn with_outcome(playlist: ManagedPlaylist, outcome: ManagedRefreshOutcome) -> Self {
            Self {
                playlist,
                refresh_outcome: Mutex::new(Some(outcome)),
                observed_due_at: Mutex::new(None),
                observed_started_at: Mutex::new(None),
            }
        }
    }

    #[async_trait]
    impl ManagedPlaylistStore for FakeStore {
        async fn ensure_system_curator(&self) -> Result<Uuid, ManagedPlaylistStoreError> {
            Ok(self.playlist.owner_id)
        }

        async fn provision(
            &self,
            _spec: &ManagedPlaylistProvision,
        ) -> Result<ManagedPlaylist, ManagedPlaylistStoreError> {
            Ok(self.playlist.clone())
        }

        async fn find(
            &self,
            _playlist_id: &PlaylistId,
        ) -> Result<Option<ManagedPlaylist>, ManagedPlaylistStoreError> {
            Ok(Some(self.playlist.clone()))
        }

        async fn apply_refresh(
            &self,
            _playlist_id: &PlaylistId,
            _refresh: &ManagedPlaylistRefresh,
        ) -> Result<ManagedRefreshOutcome, ManagedPlaylistStoreError> {
            Ok(self
                .refresh_outcome
                .lock()
                .unwrap()
                .take()
                .unwrap_or(ManagedRefreshOutcome::Missing))
        }

        async fn record_refresh_error(
            &self,
            _playlist_id: &PlaylistId,
            _error: Option<&str>,
        ) -> Result<bool, ManagedPlaylistStoreError> {
            Ok(true)
        }

        async fn list_due(
            &self,
            now: DateTime<Utc>,
            _limit: u32,
        ) -> Result<Vec<ManagedPlaylist>, ManagedPlaylistStoreError> {
            *self.observed_due_at.lock().unwrap() = Some(now);
            Ok(vec![self.playlist.clone()])
        }

        async fn start_run(
            &self,
            _playlist_id: &PlaylistId,
            _strategy: RefreshStrategy,
            started_at: DateTime<Utc>,
        ) -> Result<Uuid, ManagedPlaylistStoreError> {
            *self.observed_started_at.lock().unwrap() = Some(started_at);
            Ok(Uuid::now_v7())
        }

        async fn finish_run(
            &self,
            _run_id: Uuid,
            _finish: &RefreshRunFinish,
        ) -> Result<(), ManagedPlaylistStoreError> {
            Ok(())
        }

        async fn list_runs(
            &self,
            _playlist_id: &PlaylistId,
            _limit: u32,
        ) -> Result<Vec<RefreshRunRecord>, ManagedPlaylistStoreError> {
            Ok(Vec::new())
        }
    }

    fn sample_managed(now: DateTime<Utc>) -> ManagedPlaylist {
        ManagedPlaylist {
            playlist_id: PlaylistId::new(),
            owner_id: Uuid::now_v7(),
            name: "Gym Music".to_owned(),
            comment: None,
            public: true,
            revision: 0,
            track_count: 0,
            duration_ms: 0,
            template_key: TemplateKey::new("mood.gym").unwrap(),
            kind: ManagedPlaylistKind::Algotorial,
            naming_group: None,
            tags: ManagedTags::from_raw(&["gym".to_owned()]),
            source_spec: serde_json::json!({}),
            cadence: RefreshCadence::from_seconds(86_400).unwrap(),
            next_refresh_at: now,
            last_refreshed_at: None,
            readonly: true,
            artwork_source_url: None,
            artwork_revision: 0,
            enabled: true,
            last_error: None,
        }
    }

    #[tokio::test]
    async fn service_maps_outcomes_and_uses_injected_clock() {
        let now = DateTime::from_timestamp(1_700_000_000, 0).unwrap();
        let playlist = sample_managed(now);
        let refresh = ManagedPlaylistRefresh::new(
            None,
            crate::features::music_library::domain::CommentPatch::Keep,
            Vec::new(),
            now,
            now,
            None,
            false,
        )
        .unwrap();

        let store = Arc::new(FakeStore::with_outcome(
            playlist.clone(),
            ManagedRefreshOutcome::Applied(Box::new(playlist.clone())),
        ));
        let service = ManagedPlaylistService::new(
            Arc::clone(&store) as Arc<dyn ManagedPlaylistStore>,
            Clock::from_fn(move || now),
        );

        let due = service.list_due(10).await.unwrap();
        assert_eq!(due.len(), 1);
        assert_eq!(*store.observed_due_at.lock().unwrap(), Some(now));

        service
            .start_run(&playlist.playlist_id, RefreshStrategy::YtmEditorial)
            .await
            .unwrap();
        assert_eq!(*store.observed_started_at.lock().unwrap(), Some(now));

        let applied = service
            .apply_refresh(&playlist.playlist_id, &refresh)
            .await
            .unwrap();
        assert_eq!(applied.playlist_id, playlist.playlist_id);

        let missing_err = service
            .apply_refresh(&playlist.playlist_id, &refresh)
            .await
            .unwrap_err();
        assert!(matches!(missing_err, ManagedPlaylistError::NotFound));

        let unknown = TrackId::new();
        let unknown_store = Arc::new(FakeStore::with_outcome(
            playlist.clone(),
            ManagedRefreshOutcome::UnknownTrack {
                track_id: unknown.clone(),
            },
        ));
        let unknown_service =
            ManagedPlaylistService::new(unknown_store, Clock::from_fn(move || now));
        let err = unknown_service
            .apply_refresh(&playlist.playlist_id, &refresh)
            .await
            .unwrap_err();
        assert!(matches!(
            err,
            ManagedPlaylistError::UnknownTrack { track_id } if track_id == unknown
        ));
    }
}
