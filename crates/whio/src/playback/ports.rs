use async_trait::async_trait;
use uuid::Uuid;

use crate::library::domain::{ProviderKind, TrackId};
use crate::platform::request::RequestContext;
use crate::playback::{PlaybackSource, ResolvedPlayback, providers::ProviderError};

#[derive(Debug, thiserror::Error)]
pub enum TrackDurationError {
    #[error("music library read failed")]
    Library,
}

#[async_trait]
pub trait TrackDurations: Send + Sync {
    async fn duration_ms(&self, track: &TrackId) -> Result<Option<u64>, TrackDurationError>;
}

#[async_trait]
pub trait PlaybackProvider: Send + Sync {
    fn kind(&self) -> ProviderKind;

    async fn resolve(
        &self,
        source: &PlaybackSource,
        user: Option<&Uuid>,
        context: &RequestContext,
    ) -> Result<Option<ResolvedPlayback>, ProviderError>;

    fn invalidate(&self, _source: &PlaybackSource) {}
}
