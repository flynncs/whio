use std::{collections::HashMap, sync::Arc};

use uuid::Uuid;

use crate::library::{
    domain::{ProviderKind, TrackId},
    sources::{SourceQueries, SourceQueryError},
};
use crate::platform::request::RequestContext;
use crate::playback::{
    DeliveryError, DeliveryResult, LocalMedia, PlayableMedia, PlaybackDelivery, PlaybackSource,
    SourceAudio, SourceKey, StreamRequest, TranscodeSpec, cache::MediaCache,
    delivery::StreamDelivery, providers::ProviderError,
};

use super::{PlaybackProvider, next::NextTracks, prefetch::Prefetch};

#[derive(Debug, thiserror::Error)]
pub enum PlaybackError {
    #[error("track was not found")]
    TrackNotFound,

    #[error("no eligible source was found")]
    SourceNotFound,

    #[error("the source credentials were rejected")]
    CredentialsStale,

    #[error("playback is temporarily unavailable")]
    Unavailable,

    #[error("music library source query failed")]
    Library(#[source] SourceQueryError),

    #[error("playback provider access failed")]
    Internal(#[source] ProviderError),

    #[error("playback provider failed")]
    Provider(#[source] ProviderError),

    #[error("playback delivery failed")]
    Delivery(#[source] DeliveryError),
}

impl PlaybackError {
    fn from_provider(error: ProviderError) -> Self {
        match error {
            ProviderError::SourceNotFound => Self::SourceNotFound,
            ProviderError::CredentialsRejected => Self::CredentialsStale,
            ProviderError::Disabled
            | ProviderError::ProviderUnavailable
            | ProviderError::Request(_) => Self::Unavailable,
            ProviderError::Access => Self::Internal(error),
            error => Self::Provider(error),
        }
    }

    fn allows_fallback(&self) -> bool {
        match self {
            Self::SourceNotFound | Self::CredentialsStale | Self::Unavailable => true,
            Self::Delivery(error) => error.allows_fallback(),
            Self::Provider(_) => true,
            Self::Internal(_) | Self::Library(_) | Self::TrackNotFound => false,
        }
    }
}

#[derive(Debug)]
pub enum ResolvedPlayback {
    Remote(PlayableMedia),
    Local(LocalMedia),
}

const MAX_MEDIA_ATTEMPTS: usize = 3;

#[derive(Clone)]
pub(super) struct SourceResolver {
    providers: HashMap<ProviderKind, Arc<dyn PlaybackProvider>>,
    sources: Arc<SourceQueries>,
    cache: Option<Arc<MediaCache>>,
}

impl SourceResolver {
    pub(super) fn new(
        sources: Arc<SourceQueries>,
        providers: Vec<Arc<dyn PlaybackProvider>>,
    ) -> Self {
        Self {
            providers: providers
                .into_iter()
                .map(|provider| (provider.kind(), provider))
                .collect(),
            sources,
            cache: None,
        }
    }

    pub(super) async fn candidates(
        &self,
        track_id: &TrackId,
    ) -> Result<Vec<PlaybackSource>, PlaybackError> {
        let sources = self
            .sources
            .candidates(track_id)
            .await
            .map_err(PlaybackError::Library)?;
        let mut candidates: Vec<_> = sources
            .into_iter()
            .filter_map(PlaybackSource::from_identity)
            .collect();
        candidates.sort_by(PlaybackSource::compare);
        Ok(candidates)
    }

    pub(super) async fn resolve_source(
        &self,
        source: &PlaybackSource,
        user: Option<&Uuid>,
        context: &RequestContext,
    ) -> Result<Option<ResolvedPlayback>, PlaybackError> {
        let Some(provider) = self.providers.get(&source.kind()) else {
            return Ok(None);
        };
        // a cached copy is served like a local file, without the provider.
        if let Some(cache) = self.cache.as_ref()
            && let Some(media) = cache.lookup(&SourceKey::new(source)).await
        {
            return Ok(Some(ResolvedPlayback::Local(media)));
        }
        provider
            .resolve(source, user, context)
            .await
            .map_err(PlaybackError::Provider)
    }

    pub(super) fn invalidate(&self, source: &PlaybackSource) {
        if let Some(provider) = self.providers.get(&source.kind()) {
            provider.invalidate(source);
        }
    }
}

pub struct StreamingService {
    resolver: SourceResolver,
    delivery: Arc<dyn PlaybackDelivery>,
    prefetch: Option<Arc<Prefetch>>,
}

impl StreamingService {
    pub fn new(
        sources: Arc<SourceQueries>,
        providers: Vec<Arc<dyn PlaybackProvider>>,
        delivery: Arc<dyn PlaybackDelivery>,
    ) -> Self {
        Self {
            resolver: SourceResolver::new(sources, providers),
            delivery,
            prefetch: None,
        }
    }

    /// serve cached copies of remote sources before resolving them. set it
    /// before `with_prefetch`, which takes a copy of the resolver.
    pub fn with_media_cache(mut self, cache: Arc<MediaCache>) -> Self {
        debug_assert!(
            self.prefetch.is_none(),
            "set the media cache before prefetch"
        );
        self.resolver.cache = Some(cache);
        self
    }

    pub fn with_prefetch(mut self, next: Arc<dyn NextTracks>, count: usize) -> Self {
        self.prefetch = Some(Arc::new(Prefetch::new(
            next,
            self.resolver.clone(),
            Arc::clone(&self.delivery),
            count,
        )));
        self
    }

    pub fn can_transcode(&self) -> bool {
        self.delivery.can_transcode()
    }

    pub fn can_hls(&self) -> bool {
        self.delivery.can_hls()
    }

    async fn resolve_for_hls(
        &self,
        track_id: &TrackId,
        expected_source_tag: Option<&str>,
        user: Option<&Uuid>,
        context: &RequestContext,
    ) -> Result<(SourceKey, ResolvedPlayback), PlaybackError> {
        let candidates = self.candidates(track_id).await?;
        if candidates.is_empty() {
            return Err(PlaybackError::TrackNotFound);
        }
        if let Some(tag) = expected_source_tag {
            let Some(source) = candidates
                .into_iter()
                .find(|source| SourceKey::new(source).tag() == tag)
            else {
                return Err(PlaybackError::SourceNotFound);
            };
            let key = SourceKey::new(&source);
            let resolved = match self.resolve_source(&source, user, context).await {
                Ok(Some(resolved)) => resolved,
                Ok(None) => return Err(PlaybackError::SourceNotFound),
                Err(PlaybackError::Provider(error)) => {
                    return Err(PlaybackError::from_provider(error));
                }
                Err(error) => return Err(error),
            };
            return Ok((key, resolved));
        }

        let mut failure = PlaybackError::TrackNotFound;
        for source in candidates {
            let resolved = match self.resolve_source(&source, user, context).await {
                Ok(Some(resolved)) => resolved,
                Ok(None) => continue,
                Err(PlaybackError::Provider(error)) => {
                    let mapped = PlaybackError::from_provider(error);
                    if mapped.allows_fallback() {
                        failure = mapped;
                        continue;
                    }
                    return Err(mapped);
                }
                Err(error) if error.allows_fallback() => {
                    failure = error;
                    continue;
                }
                Err(error) => return Err(error),
            };
            return Ok((SourceKey::new(&source), resolved));
        }
        Err(failure)
    }

    async fn hls_source_key(
        &self,
        track_id: &TrackId,
        expected_source_tag: Option<&str>,
    ) -> Result<Option<SourceKey>, PlaybackError> {
        let candidates = self.candidates(track_id).await?;
        let found = match expected_source_tag {
            Some(tag) => candidates
                .into_iter()
                .find(|source| SourceKey::new(source).tag() == tag),
            None => candidates.into_iter().next(),
        };
        Ok(found.map(|source| SourceKey::new(&source)))
    }

    pub async fn hls_duration_ms(
        &self,
        track_id: &TrackId,
        expected_source_tag: Option<&str>,
        user: Option<&Uuid>,
        context: &RequestContext,
    ) -> Result<u64, PlaybackError> {
        if let Ok(Some(duration)) = self.delivery.track_duration_ms(track_id).await
            && duration > 0
        {
            return Ok(duration);
        }
        let (_key, resolved) = self
            .resolve_for_hls(track_id, expected_source_tag, user, context)
            .await?;
        self.delivery
            .hls_duration_ms(&resolved, track_id)
            .await
            .map_err(playback_delivery_error)
    }

    pub async fn hls_init(
        &self,
        track_id: &TrackId,
        expected_source_tag: Option<&str>,
        spec: TranscodeSpec,
        user: Option<&Uuid>,
        context: &RequestContext,
    ) -> Result<Vec<u8>, PlaybackError> {
        if let Some(key) = self.hls_source_key(track_id, expected_source_tag).await?
            && let Some(bytes) = self.delivery.hls_ready_init(&key, spec).await
        {
            return Ok(bytes);
        }
        let (key, resolved) = self
            .resolve_for_hls(track_id, expected_source_tag, user, context)
            .await?;
        self.delivery
            .hls_init(&key, &resolved, spec, track_id)
            .await
            .map_err(playback_delivery_error)
    }

    pub async fn hls_segment(
        &self,
        track_id: &TrackId,
        expected_source_tag: Option<&str>,
        spec: TranscodeSpec,
        segment_index: u32,
        user: Option<&Uuid>,
        context: &RequestContext,
    ) -> Result<Vec<u8>, PlaybackError> {
        if let Some(key) = self.hls_source_key(track_id, expected_source_tag).await?
            && let Some(bytes) = self
                .delivery
                .hls_ready_segment(&key, spec, segment_index)
                .await
        {
            return Ok(bytes);
        }
        let (key, resolved) = self
            .resolve_for_hls(track_id, expected_source_tag, user, context)
            .await?;
        self.delivery
            .hls_segment(&key, &resolved, spec, segment_index, track_id)
            .await
            .map_err(playback_delivery_error)
    }

    pub async fn inspect_source(
        &self,
        track_id: &TrackId,
        user: Option<&Uuid>,
        context: &RequestContext,
    ) -> Result<(SourceKey, SourceAudio), PlaybackError> {
        let mut failure = PlaybackError::TrackNotFound;
        for source in self.candidates(track_id).await? {
            let resolved = match self.resolve_source(&source, user, context).await {
                Ok(Some(resolved)) => resolved,
                Ok(None) => continue,
                Err(PlaybackError::Provider(error)) => {
                    let mapped = PlaybackError::from_provider(error);
                    if mapped.allows_fallback() {
                        failure = mapped;
                        continue;
                    }
                    return Err(mapped);
                }
                Err(error) if error.allows_fallback() => {
                    failure = error;
                    continue;
                }
                Err(error) => return Err(error),
            };
            let key = SourceKey::new(&source);
            let audio = StreamDelivery::source_audio(&key, &resolved);
            return Ok((key, audio));
        }
        Err(failure)
    }

    #[expect(clippy::too_many_arguments)]
    pub async fn stream_transcoded(
        &self,
        track_id: &TrackId,
        expected_source_tag: &str,
        spec: TranscodeSpec,
        time_offset_seconds: Option<u32>,
        estimate_content_length: bool,
        user: Option<&Uuid>,
        context: &RequestContext,
        range: Option<String>,
    ) -> Result<DeliveryResult, PlaybackError> {
        let candidates = self.candidates(track_id).await?;
        if candidates.is_empty() {
            return Err(PlaybackError::TrackNotFound);
        }
        let Some(source) = candidates
            .into_iter()
            .find(|source| SourceKey::new(source).tag() == expected_source_tag)
        else {
            return Err(PlaybackError::SourceNotFound);
        };
        let key = SourceKey::new(&source);
        if let Some(delivery) = self
            .delivery
            .cached_spec(
                &key,
                spec,
                time_offset_seconds,
                estimate_content_length,
                track_id,
                range.clone(),
            )
            .await
        {
            let delivery = delivery.map_err(playback_delivery_error)?;
            if source.kind() != ProviderKind::Local {
                self.prefetch_next(track_id, user, context);
            }
            return Ok(delivery);
        }
        for attempt in 1..=MAX_MEDIA_ATTEMPTS {
            let resolved = match self.resolve_source(&source, user, context).await {
                Ok(Some(resolved)) => resolved,
                Ok(None) => return Err(PlaybackError::SourceNotFound),
                Err(PlaybackError::Provider(error)) => {
                    return Err(PlaybackError::from_provider(error));
                }
                Err(error) => return Err(error),
            };
            match self
                .delivery
                .deliver_spec(
                    &key,
                    &resolved,
                    spec,
                    time_offset_seconds,
                    estimate_content_length,
                    track_id,
                    range.clone(),
                )
                .await
            {
                Ok(delivery) => return Ok(delivery),
                Err(error) if attempt < MAX_MEDIA_ATTEMPTS && error.allows_retry() => {
                    self.resolver.invalidate(&source);
                    continue;
                }
                Err(error) => return Err(playback_delivery_error(error)),
            }
        }
        unreachable!("last attempt returns")
    }

    pub async fn candidates(
        &self,
        track_id: &TrackId,
    ) -> Result<Vec<PlaybackSource>, PlaybackError> {
        self.resolver.candidates(track_id).await
    }

    pub async fn resolve_source(
        &self,
        source: &PlaybackSource,
        user: Option<&Uuid>,
        context: &RequestContext,
    ) -> Result<Option<ResolvedPlayback>, PlaybackError> {
        self.resolver.resolve_source(source, user, context).await
    }

    /// select eligible sources in preference order and deliver the first one
    /// that answers, retrying and falling back as needed.
    pub async fn stream(
        &self,
        track_id: &TrackId,
        user: Option<&Uuid>,
        context: &RequestContext,
        request: StreamRequest,
        range: Option<String>,
    ) -> Result<DeliveryResult, PlaybackError> {
        let mut failure = PlaybackError::TrackNotFound;
        for source in self.candidates(track_id).await? {
            match self
                .try_source(track_id, &source, user, context, &request, range.clone())
                .await
            {
                Ok(Some(delivery)) => return Ok(delivery),
                Ok(None) => continue,
                Err(error) if error.allows_fallback() => failure = error,
                Err(error) => return Err(error),
            }
        }
        Err(failure)
    }

    async fn try_source(
        &self,
        track_id: &TrackId,
        source: &PlaybackSource,
        user: Option<&Uuid>,
        context: &RequestContext,
        request: &StreamRequest,
        range: Option<String>,
    ) -> Result<Option<DeliveryResult>, PlaybackError> {
        let key = SourceKey::new(source);
        if let Some(delivery) = self
            .delivery
            .cached(&key, request, track_id, range.clone())
            .await
        {
            let delivery = delivery.map_err(playback_delivery_error)?;
            self.prefetch_next(track_id, user, context);
            return Ok(Some(delivery));
        }
        for attempt in 1..=MAX_MEDIA_ATTEMPTS {
            let resolved = match self.resolve_source(source, user, context).await {
                Ok(resolved) => resolved,
                Err(PlaybackError::Provider(error)) => {
                    return Err(PlaybackError::from_provider(error));
                }
                Err(error) => return Err(error),
            };
            let Some(resolved) = resolved else {
                return Ok(None);
            };
            match self
                .delivery
                .deliver(&key, &resolved, request, track_id, range.clone())
                .await
            {
                Ok(delivery) => {
                    // remote sources, served live or from the cache, warm the
                    // next track; a queue of local files needs no warming.
                    if source.kind() != ProviderKind::Local {
                        self.prefetch_next(track_id, user, context);
                    }
                    return Ok(Some(delivery));
                }
                Err(error) if attempt < MAX_MEDIA_ATTEMPTS && error.allows_retry() => {
                    self.resolver.invalidate(source);
                    continue;
                }
                Err(error) => return Err(playback_delivery_error(error)),
            }
        }
        unreachable!("last attempt returns")
    }

    fn prefetch_next(&self, track_id: &TrackId, user: Option<&Uuid>, context: &RequestContext) {
        let Some(prefetch) = self.prefetch.as_ref() else {
            return;
        };
        prefetch.after(track_id.clone(), user.copied(), context.clone());
    }
}

fn playback_delivery_error(error: DeliveryError) -> PlaybackError {
    match error {
        DeliveryError::Overloaded => PlaybackError::Unavailable,
        error => PlaybackError::Delivery(error),
    }
}
#[cfg(test)]
#[path = "service_tests.rs"]
mod tests;
