use std::sync::Arc;

use super::{
    domain::{DuplicateCandidate, EvictionReport, RetentionReport, SplitArtist},
    storage::{PostgresTrackRepository, TrackRepositoryError},
};

#[derive(Debug, thiserror::Error)]
pub enum MaintenanceError {
    #[error("music library is unavailable")]
    Unavailable,
    #[error("music library contains invalid data")]
    InvalidData,
}

impl From<TrackRepositoryError> for MaintenanceError {
    fn from(error: TrackRepositoryError) -> Self {
        match error {
            TrackRepositoryError::Unavailable => Self::Unavailable,
            TrackRepositoryError::Unsupported
            | TrackRepositoryError::InvalidData
            | TrackRepositoryError::UnknownLibraryId { .. } => Self::InvalidData,
        }
    }
}

pub struct MaintenanceService {
    store: Arc<PostgresTrackRepository>,
}

impl MaintenanceService {
    pub(super) fn new(store: Arc<PostgresTrackRepository>) -> Self {
        Self { store }
    }

    pub async fn duplicates(
        &self,
        limit: u32,
    ) -> Result<Vec<DuplicateCandidate>, MaintenanceError> {
        self.store
            .duplicate_candidates(limit)
            .await
            .map_err(Into::into)
    }

    pub async fn split_artists(&self, limit: u32) -> Result<Vec<SplitArtist>, MaintenanceError> {
        self.store.split_artists(limit).await.map_err(Into::into)
    }

    pub async fn retention_report(&self) -> Result<RetentionReport, MaintenanceError> {
        self.store.retention_report().await.map_err(Into::into)
    }

    pub async fn evict_unengaged(&self) -> Result<EvictionReport, MaintenanceError> {
        self.store.evict_unengaged().await.map_err(Into::into)
    }
}
