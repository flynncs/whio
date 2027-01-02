use async_trait::async_trait;
use uuid::Uuid;

use crate::library::domain::{ProviderKind, TrackId};
use crate::platform::request::RequestContext;
use crate::playback::{
    DeliveryError, DeliveryResult, PlaybackSource, ResolvedPlayback, SourceKey, StreamRequest,
    TranscodeSpec, providers::ProviderError,
};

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

#[async_trait]
pub trait PlaybackDelivery: Send + Sync {
    async fn deliver(
        &self,
        key: &SourceKey,
        resolved: &ResolvedPlayback,
        request: &StreamRequest,
        track: &TrackId,
        client_range: Option<String>,
    ) -> Result<DeliveryResult, DeliveryError>;

    #[expect(clippy::too_many_arguments)]
    async fn deliver_spec(
        &self,
        key: &SourceKey,
        resolved: &ResolvedPlayback,
        spec: TranscodeSpec,
        time_offset_seconds: Option<u32>,
        estimate_content_length: bool,
        track: &TrackId,
        client_range: Option<String>,
    ) -> Result<DeliveryResult, DeliveryError>;

    async fn cached_spec(
        &self,
        _key: &SourceKey,
        _spec: TranscodeSpec,
        _time_offset_seconds: Option<u32>,
        _estimate_content_length: bool,
        _track: &TrackId,
        _client_range: Option<String>,
    ) -> Option<Result<DeliveryResult, DeliveryError>> {
        None
    }

    async fn cached(
        &self,
        key: &SourceKey,
        request: &StreamRequest,
        track: &TrackId,
        client_range: Option<String>,
    ) -> Option<Result<DeliveryResult, DeliveryError>>;

    fn is_cached(&self, key: &SourceKey) -> bool;

    async fn warm(&self, key: &SourceKey, resolved: &ResolvedPlayback)
    -> Result<(), DeliveryError>;

    fn can_transcode(&self) -> bool {
        false
    }

    fn can_hls(&self) -> bool {
        false
    }

    async fn track_duration_ms(&self, _track: &TrackId) -> Result<Option<u64>, DeliveryError> {
        Ok(None)
    }

    async fn hls_ready_init(&self, _key: &SourceKey, _spec: TranscodeSpec) -> Option<Vec<u8>> {
        None
    }

    async fn hls_ready_segment(
        &self,
        _key: &SourceKey,
        _spec: TranscodeSpec,
        _segment_index: u32,
    ) -> Option<Vec<u8>> {
        None
    }

    async fn hls_duration_ms(
        &self,
        _resolved: &ResolvedPlayback,
        _track: &TrackId,
    ) -> Result<u64, DeliveryError> {
        Err(DeliveryError::ConversionUnavailable)
    }

    async fn hls_init(
        &self,
        _key: &SourceKey,
        _resolved: &ResolvedPlayback,
        _spec: TranscodeSpec,
        _track: &TrackId,
    ) -> Result<Vec<u8>, DeliveryError> {
        Err(DeliveryError::ConversionUnavailable)
    }

    async fn hls_segment(
        &self,
        _key: &SourceKey,
        _resolved: &ResolvedPlayback,
        _spec: TranscodeSpec,
        _segment_index: u32,
        _track: &TrackId,
    ) -> Result<Vec<u8>, DeliveryError> {
        Err(DeliveryError::ConversionUnavailable)
    }
}
