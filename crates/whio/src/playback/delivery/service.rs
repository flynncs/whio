#[cfg(test)]
use async_trait::async_trait;
use std::{future::Future, sync::Arc, time::Duration};

use tokio::sync::{OwnedSemaphorePermit, Semaphore};

use super::{
    hls::HlsManager,
    local,
    progressive::{
        DEFAULT_EXACT_LENGTH_WAIT_MS, ProgressiveRequest, deliver_converted, deliver_offset,
        needs_length, serve_existing_converted,
    },
    source_audio,
    spool::{DEFAULT_SPOOL_IDLE_SECONDS, SpoolStrategy},
    spool_cache::{Cached, SpoolKey},
    types as session,
};
use crate::library::domain::{TrackId, YOUTUBE_MUSIC_PROVIDER_ID};
use crate::platform::clock::Clock;
use crate::playback::{
    ClientFormats, DeliveryError, DeliveryResult, Representation, ResolvedPlayback, SourceAudio,
    SourceKey, StreamRequest, TrackDurations,
    cache::{MediaCache, PromotedAudio},
    media::{ConversionInput, Converter, MediaFetcher},
    transcode::{TranscodeSpec, request_is_explicit_raw},
};

pub const DEFAULT_MAX_SESSIONS: usize = 16;

/// bounded spool and local-file delivery. owns bytes, ranges, session limits
/// and cancellation.
pub struct StreamDelivery {
    spool: SpoolStrategy,
    hls: HlsManager,
    sessions: Arc<Semaphore>,
    converter: Option<Arc<dyn Converter>>,
    hls_segmenter: Option<Arc<crate::playback::media::FfmpegHlsSegmenter>>,
    formats: ClientFormats,
    durations: Option<Arc<dyn TrackDurations>>,
    exact_length_wait: Duration,
    media_cache: Option<Arc<MediaCache>>,
}

/// how long a promotion waits for its remux to finish before giving up.
const PROMOTE_WAIT: Duration = Duration::from_secs(10 * 60);

impl StreamDelivery {
    pub fn new(
        fetcher: Arc<dyn MediaFetcher>,
        directory: std::path::PathBuf,
        max_sessions: usize,
    ) -> Self {
        Self {
            hls: HlsManager::new(
                directory.clone(),
                Duration::from_secs(DEFAULT_SPOOL_IDLE_SECONDS),
            ),
            spool: SpoolStrategy::new(fetcher, directory),
            sessions: Arc::new(Semaphore::new(max_sessions.max(1))),
            converter: None,
            hls_segmenter: None,
            formats: ClientFormats::default(),
            durations: None,
            exact_length_wait: Duration::from_millis(DEFAULT_EXACT_LENGTH_WAIT_MS),
            media_cache: None,
        }
    }

    /// keep completed faststart remuxes of remote sources in the cache.
    pub fn with_media_cache(mut self, cache: Arc<MediaCache>) -> Self {
        self.media_cache = Some(cache);
        self
    }

    /// once the faststart remux of a fragmented remote source completes,
    /// copy it into the persistent cache. only a cleanly completed spool with
    /// a non-zero length is promoted.
    fn promote_when_complete(
        &self,
        key: &SourceKey,
        source: &SourceAudio,
        representation: Representation,
    ) {
        let Some(cache) = self.media_cache.as_ref() else {
            return;
        };
        if representation != Representation::Transcoded(TranscodeSpec::mp4_copy())
            || !source.needs_mp4_container_repair()
            || !MediaCache::caches(key)
        {
            return;
        }
        let Some(cached) = self.spool.lookup(&SpoolKey::new(key, representation)) else {
            return;
        };
        let spool = Arc::clone(&cached.spool);
        let cache = Arc::clone(cache);
        let key = key.clone();
        let audio = PromotedAudio {
            codec: source.codec.clone(),
            bitrate_kbps: source.bitrate_kbps,
            sample_rate_hz: source.sample_rate_hz,
            channels: source.channels,
            duration_ms: source.duration_ms,
        };
        tokio::spawn(async move {
            let Some(length) = spool.wait_complete(PROMOTE_WAIT).await else {
                return;
            };
            if length == 0 || spool.failed() {
                return;
            }
            if let Err(error) = cache.promote(&key, spool.path(), length, audio).await {
                tracing::warn!(%error, "playback cache promotion failed");
            }
        });
    }

    pub fn with_converter(mut self, converter: Arc<dyn Converter>) -> Self {
        self.converter = Some(converter);
        self
    }

    pub fn with_hls_segmenter(
        mut self,
        segmenter: Arc<crate::playback::media::FfmpegHlsSegmenter>,
    ) -> Self {
        self.hls_segmenter = Some(segmenter);
        self
    }

    pub fn with_client_formats(mut self, formats: ClientFormats) -> Self {
        self.formats = formats;
        self
    }

    pub fn with_track_durations(mut self, durations: Arc<dyn TrackDurations>) -> Self {
        self.durations = Some(durations);
        self
    }

    pub fn with_exact_length_wait(mut self, wait: Duration) -> Self {
        self.exact_length_wait = wait;
        self
    }

    pub fn with_spool_limits(mut self, per_spool: u64, total: u64) -> Self {
        self.spool = self.spool.with_limits(per_spool, total);
        self
    }

    pub fn with_spool_clock(mut self, clock: Clock) -> Self {
        self.spool = self.spool.with_clock(clock.clone());
        self.hls = self.hls.with_clock(clock);
        self
    }

    pub fn with_spool_idle(mut self, idle: Duration) -> Self {
        self.spool = self.spool.with_idle(idle);
        self.hls = self.hls.with_idle(idle);
        self
    }

    fn acquire_session(&self) -> Result<OwnedSemaphorePermit, DeliveryError> {
        self.sessions
            .clone()
            .try_acquire_owned()
            .map_err(|_| DeliveryError::Overloaded)
    }

    async fn track_duration(&self, track: &TrackId) -> Result<Option<u64>, DeliveryError> {
        let Some(durations) = self.durations.as_ref() else {
            return Ok(None);
        };
        durations
            .duration_ms(track)
            .await
            .map_err(DeliveryError::Duration)
    }

    pub(crate) fn source_audio(key: &SourceKey, resolved: &ResolvedPlayback) -> SourceAudio {
        source_audio::from_resolved(key, resolved)
    }

    async fn resolve_duration(
        &self,
        resolved_duration_ms: Option<u64>,
        track: &TrackId,
    ) -> (Option<u64>, Option<DeliveryError>) {
        match resolved_duration_ms {
            Some(duration) => (Some(duration), None),
            None => match self.track_duration(track).await {
                Ok(duration) => (duration, None),
                Err(error) => (None, Some(error)),
            },
        }
    }

    async fn deliver_representation(
        &self,
        key: &SourceKey,
        resolved: &ResolvedPlayback,
        request: &StreamRequest,
        track: &TrackId,
        client_range: Option<&str>,
    ) -> Result<DeliveryResult, DeliveryError> {
        let mut source = Self::source_audio(key, resolved);
        if source.fragmented_mp4 && !self.can_transcode() {
            source.fragmented_mp4 = false;
        }
        let representation = Representation::resolve(request, &self.formats, &source);
        self.deliver_resolved(
            key,
            resolved,
            &source,
            representation,
            request,
            track,
            client_range,
        )
        .await
    }

    async fn open_conversion_input(
        &self,
        key: &SourceKey,
        resolved: &ResolvedPlayback,
    ) -> Result<ConversionInput, DeliveryError> {
        match resolved {
            ResolvedPlayback::Remote(media) => {
                self.spool
                    .source(key, media)
                    .await?
                    .conversion_input()
                    .await
            }
            ResolvedPlayback::Local(media) => Ok(ConversionInput::Path(media.path().to_path_buf())),
        }
    }

    async fn serve_cached_original(
        &self,
        spool_key: &SpoolKey,
        cached: &Cached,
        client_range: Option<&str>,
    ) -> Option<Result<DeliveryResult, DeliveryError>> {
        let permit = match self.acquire_session() {
            Ok(permit) => permit,
            Err(error) => return Some(Err(error)),
        };
        match self.spool.serve(spool_key, cached, client_range).await {
            Ok(mut delivery) => {
                delivery.body = session::hold(delivery.body, permit);
                Some(Ok(delivery))
            }
            Err(DeliveryError::Spool) if cached.failed() => None,
            Err(error) => Some(Err(error)),
        }
    }

    #[expect(clippy::too_many_arguments)]
    async fn serve_cached_converted(
        &self,
        key: &SourceKey,
        source: &SourceAudio,
        representation: Representation,
        request: &StreamRequest,
        track: &TrackId,
        client_range: Option<&str>,
        cached: &Cached,
    ) -> Option<Result<DeliveryResult, DeliveryError>> {
        let (duration_ms, duration_error) = if needs_length(request, client_range)
            && cached.spool.complete_length().is_none()
            && cached.advertised_length.get().is_none()
        {
            self.resolve_duration(source.duration_ms, track).await
        } else {
            (source.duration_ms, None)
        };
        let permit = match self.acquire_session() {
            Ok(permit) => permit,
            Err(error) => return Some(Err(error)),
        };
        let input_is_local_disk = self
            .spool
            .open_cached_original(key)
            .is_some_and(|orig| orig.spool.is_complete());
        match serve_existing_converted(
            &self.spool,
            self.exact_length_wait,
            ProgressiveRequest {
                key,
                representation,
                source,
                request,
                duration_ms,
                duration_error,
                input_is_local_disk,
                client_range,
            },
            cached,
        )
        .await
        {
            Ok(mut delivery) => {
                delivery.body = session::hold(delivery.body, permit);
                Some(Ok(delivery))
            }
            Err(DeliveryError::Spool | DeliveryError::Conversion) if cached.failed() => None,
            Err(error) => Some(Err(error)),
        }
    }

    #[expect(clippy::too_many_arguments)]
    async fn deliver_resolved(
        &self,
        key: &SourceKey,
        resolved: &ResolvedPlayback,
        source: &SourceAudio,
        representation: Representation,
        request: &StreamRequest,
        track: &TrackId,
        client_range: Option<&str>,
    ) -> Result<DeliveryResult, DeliveryError> {
        match (resolved, representation) {
            (ResolvedPlayback::Remote(media), Representation::Original) => {
                let delivery = self.spool.open(key, media, client_range).await?;
                self.spool.record_source_audio(key, source.clone());
                Ok(delivery)
            }
            (ResolvedPlayback::Remote(media), representation) => {
                let duration = media.metadata().duration_ms();
                let input_is_local_disk = self
                    .spool
                    .open_cached_original(key)
                    .is_some_and(|cached| cached.spool.is_complete());
                let delivery = self
                    .convert(
                        ConversionRequest {
                            key,
                            representation,
                            source,
                            request,
                            resolved_duration_ms: duration,
                            track,
                            input_is_local_disk,
                        },
                        || self.open_conversion_input(key, resolved),
                        client_range,
                    )
                    .await?;
                self.spool.record_source_audio(key, source.clone());
                self.promote_when_complete(key, source, representation);
                Ok(delivery)
            }
            (ResolvedPlayback::Local(media), Representation::Original) => {
                local::serve(media, client_range.map(str::to_owned)).await
            }
            (ResolvedPlayback::Local(_), representation) => {
                let delivery = self
                    .convert(
                        ConversionRequest {
                            key,
                            representation,
                            source,
                            request,
                            resolved_duration_ms: None,
                            track,
                            input_is_local_disk: true,
                        },
                        || self.open_conversion_input(key, resolved),
                        client_range,
                    )
                    .await?;
                // a cached copy of a remote source is local here, but the
                // source's own audio must stay what the provider serves.
                if !MediaCache::caches(key) {
                    self.spool.record_source_audio(key, source.clone());
                }
                Ok(delivery)
            }
        }
    }

    async fn convert<F, Fut>(
        &self,
        conversion: ConversionRequest<'_>,
        open_input: F,
        client_range: Option<&str>,
    ) -> Result<DeliveryResult, DeliveryError>
    where
        F: FnOnce() -> Fut,
        Fut: Future<Output = Result<ConversionInput, DeliveryError>>,
    {
        let ConversionRequest {
            key,
            representation,
            source,
            request,
            resolved_duration_ms,
            track,
            input_is_local_disk,
        } = conversion;

        if let Some(offset) = request.time_offset_seconds.filter(|seconds| *seconds > 0) {
            return deliver_offset(
                self.converter.as_deref(),
                representation,
                offset,
                open_input,
            )
            .await;
        }

        let (duration_ms, duration_error) =
            self.resolve_duration(resolved_duration_ms, track).await;

        deliver_converted(
            &self.spool,
            self.converter.as_deref(),
            self.exact_length_wait,
            ProgressiveRequest {
                key,
                representation,
                source,
                request,
                duration_ms,
                duration_error,
                input_is_local_disk,
                client_range,
            },
            open_input,
        )
        .await
    }
}

struct ConversionRequest<'a> {
    key: &'a SourceKey,
    representation: Representation,
    source: &'a SourceAudio,
    request: &'a StreamRequest,
    resolved_duration_ms: Option<u64>,
    track: &'a TrackId,
    input_is_local_disk: bool,
}

impl StreamDelivery {
    pub async fn deliver(
        &self,
        key: &SourceKey,
        resolved: &ResolvedPlayback,
        request: &StreamRequest,
        track: &TrackId,
        client_range: Option<String>,
    ) -> Result<DeliveryResult, DeliveryError> {
        let permit = self.acquire_session()?;
        let mut delivery = self
            .deliver_representation(key, resolved, request, track, client_range.as_deref())
            .await?;
        // the permit travels with the response body, so a session is only
        // released once the client has finished with it.
        delivery.body = session::hold(delivery.body, permit);
        Ok(delivery)
    }

    #[expect(clippy::too_many_arguments)]
    pub async fn deliver_spec(
        &self,
        key: &SourceKey,
        resolved: &ResolvedPlayback,
        spec: crate::playback::TranscodeSpec,
        time_offset_seconds: Option<u32>,
        estimate_content_length: bool,
        track: &TrackId,
        client_range: Option<String>,
    ) -> Result<DeliveryResult, DeliveryError> {
        let permit = self.acquire_session()?;
        let source = Self::source_audio(key, resolved);
        let request = StreamRequest {
            time_offset_seconds,
            estimate_content_length,
            ..StreamRequest::default()
        };
        let mut delivery = self
            .deliver_resolved(
                key,
                resolved,
                &source,
                Representation::Transcoded(spec),
                &request,
                track,
                client_range.as_deref(),
            )
            .await?;
        delivery.body = session::hold(delivery.body, permit);
        Ok(delivery)
    }

    pub async fn cached_spec(
        &self,
        key: &SourceKey,
        spec: crate::playback::TranscodeSpec,
        time_offset_seconds: Option<u32>,
        estimate_content_length: bool,
        track: &TrackId,
        client_range: Option<String>,
    ) -> Option<Result<DeliveryResult, DeliveryError>> {
        if time_offset_seconds.is_some_and(|seconds| seconds > 0) {
            return None;
        }
        let source = self.spool.source_audio(key)?;
        let representation = Representation::Transcoded(spec);
        let request = StreamRequest {
            time_offset_seconds,
            estimate_content_length,
            ..StreamRequest::default()
        };
        let spool_key = SpoolKey::new(key, representation);
        if let Some(cached) = self.spool.lookup(&spool_key) {
            return self
                .serve_cached_converted(
                    key,
                    &source,
                    representation,
                    &request,
                    track,
                    client_range.as_deref(),
                    &cached,
                )
                .await;
        }
        if let Some(orig) = self.spool.open_cached_original(key)
            && orig.info.content_length > 0
        {
            let permit = match self.acquire_session() {
                Ok(permit) => permit,
                Err(error) => return Some(Err(error)),
            };
            let conversion = ConversionRequest {
                key,
                representation,
                source: &source,
                request: &request,
                resolved_duration_ms: source.duration_ms,
                track,
                input_is_local_disk: orig.spool.is_complete(),
            };
            let delivery = self
                .convert(
                    conversion,
                    || orig.conversion_input(),
                    client_range.as_deref(),
                )
                .await
                .map(|mut delivery| {
                    delivery.body = session::hold(delivery.body, permit);
                    delivery
                });
            if delivery.is_ok() {
                self.promote_when_complete(key, &source, representation);
            }
            return Some(delivery);
        }
        None
    }

    pub async fn cached(
        &self,
        key: &SourceKey,
        request: &StreamRequest,
        track: &TrackId,
        client_range: Option<String>,
    ) -> Option<Result<DeliveryResult, DeliveryError>> {
        if request
            .time_offset_seconds
            .is_some_and(|seconds| seconds > 0)
        {
            return None;
        }

        if let Some(mut source) = self.spool.source_audio(key) {
            if source.fragmented_mp4 && !self.can_transcode() {
                source.fragmented_mp4 = false;
            }
            let representation = Representation::resolve(request, &self.formats, &source);
            let spool_key = SpoolKey::new(key, representation);
            match representation {
                Representation::Original => {
                    if let Some(cached) = self.spool.lookup(&spool_key) {
                        return self
                            .serve_cached_original(&spool_key, &cached, client_range.as_deref())
                            .await;
                    }
                }
                Representation::Transcoded(_) => {
                    if let Some(cached) = self.spool.lookup(&spool_key) {
                        return self
                            .serve_cached_converted(
                                key,
                                &source,
                                representation,
                                request,
                                track,
                                client_range.as_deref(),
                                &cached,
                            )
                            .await;
                    } else if let Some(orig) = self.spool.open_cached_original(key)
                        && orig.info.content_length > 0
                    {
                        let permit = match self.acquire_session() {
                            Ok(permit) => permit,
                            Err(error) => return Some(Err(error)),
                        };
                        let conversion = ConversionRequest {
                            key,
                            representation,
                            source: &source,
                            request,
                            resolved_duration_ms: source.duration_ms,
                            track,
                            input_is_local_disk: orig.spool.is_complete(),
                        };
                        let delivery = self
                            .convert(
                                conversion,
                                || orig.conversion_input(),
                                client_range.as_deref(),
                            )
                            .await
                            .map(|mut delivery| {
                                delivery.body = session::hold(delivery.body, permit);
                                delivery
                            });
                        if delivery.is_ok() {
                            self.promote_when_complete(key, &source, representation);
                        }
                        return Some(delivery);
                    }
                }
            }
            return None;
        }

        if !Representation::cannot_convert(request, &self.formats) {
            return None;
        }
        if key.provider_id() == YOUTUBE_MUSIC_PROVIDER_ID
            && self.can_transcode()
            && !request_is_explicit_raw(request, &self.formats)
        {
            return None;
        }
        let spool_key = SpoolKey::original(key);
        let cached = self.spool.lookup(&spool_key)?;
        self.serve_cached_original(&spool_key, &cached, client_range.as_deref())
            .await
    }

    pub fn is_cached(&self, key: &SourceKey) -> bool {
        self.spool.is_cached(key)
    }

    pub async fn warm(
        &self,
        key: &SourceKey,
        resolved: &ResolvedPlayback,
    ) -> Result<(), DeliveryError> {
        match resolved {
            ResolvedPlayback::Remote(media) => {
                self.spool.warm(key, media).await?;
                self.spool
                    .record_source_audio(key, Self::source_audio(key, resolved));
                Ok(())
            }
            ResolvedPlayback::Local(_) => Ok(()),
        }
    }

    pub fn can_transcode(&self) -> bool {
        self.converter
            .as_ref()
            .is_some_and(|converter| converter.available())
    }

    pub fn can_hls(&self) -> bool {
        self.hls_segmenter
            .as_ref()
            .is_some_and(|segmenter| segmenter.available())
    }

    pub async fn track_duration_ms(&self, track: &TrackId) -> Result<Option<u64>, DeliveryError> {
        self.track_duration(track).await
    }

    pub async fn hls_ready_init(
        &self,
        key: &SourceKey,
        spec: crate::playback::TranscodeSpec,
    ) -> Option<Vec<u8>> {
        self.hls.ready_init(key, spec).await
    }

    pub async fn hls_ready_segment(
        &self,
        key: &SourceKey,
        spec: crate::playback::TranscodeSpec,
        segment_index: u32,
    ) -> Option<Vec<u8>> {
        self.hls.ready_segment(key, spec, segment_index).await
    }

    pub async fn hls_duration_ms(
        &self,
        resolved: &ResolvedPlayback,
        track: &TrackId,
    ) -> Result<u64, DeliveryError> {
        let metadata_duration = match resolved {
            ResolvedPlayback::Remote(media) => media.metadata().duration_ms(),
            ResolvedPlayback::Local(_) => None,
        };
        match metadata_duration {
            Some(duration) if duration > 0 => Ok(duration),
            _ => self
                .track_duration(track)
                .await?
                .filter(|duration| *duration > 0)
                .ok_or(DeliveryError::MissingDuration),
        }
    }

    pub async fn hls_init(
        &self,
        key: &SourceKey,
        resolved: &ResolvedPlayback,
        spec: crate::playback::TranscodeSpec,
        _track: &TrackId,
    ) -> Result<Vec<u8>, DeliveryError> {
        let segmenter = self
            .hls_segmenter
            .as_deref()
            .filter(|segmenter| segmenter.available())
            .ok_or(DeliveryError::ConversionUnavailable)?;
        let _permit = self.acquire_session()?;
        self.hls
            .serve_init(key, spec, segmenter, || {
                self.open_conversion_input(key, resolved)
            })
            .await
    }

    pub async fn hls_segment(
        &self,
        key: &SourceKey,
        resolved: &ResolvedPlayback,
        spec: crate::playback::TranscodeSpec,
        segment_index: u32,
        track: &TrackId,
    ) -> Result<Vec<u8>, DeliveryError> {
        let segmenter = self
            .hls_segmenter
            .as_deref()
            .filter(|segmenter| segmenter.available())
            .ok_or(DeliveryError::ConversionUnavailable)?;
        let _permit = self.acquire_session()?;
        let duration_ms = self.hls_duration_ms(resolved, track).await?;
        self.hls
            .serve_segment(key, spec, duration_ms, segment_index, segmenter, || {
                self.open_conversion_input(key, resolved)
            })
            .await
    }
}

#[cfg(test)]
mod tests {
    use std::{
        collections::HashMap,
        sync::{
            Arc,
            atomic::{AtomicUsize, Ordering},
        },
    };

    use axum::http::StatusCode;
    use bytes::Bytes;
    use tokio::sync::mpsc;
    use tokio_stream::StreamExt;

    use super::*;
    use crate::library::domain::{ProviderId, SourceIdentity, SourceScope, TrackId};
    use crate::playback::{
        AudioCodec, Container, LocalMedia, MediaMetadata, PlayableMedia, PlaybackSource,
        PlaybackUrl, TrackDurationError, TrackDurations, TranscodeSpec,
        media::{ConversionTarget, MediaBody, MediaFetchError, MediaInfo},
    };

    struct StubFetcher {
        bytes: Vec<u8>,
        probes: AtomicUsize,
    }

    impl StubFetcher {
        fn new(bytes: &[u8]) -> Self {
            Self {
                bytes: bytes.to_vec(),
                probes: AtomicUsize::new(0),
            }
        }
        fn probes(&self) -> usize {
            self.probes.load(Ordering::SeqCst)
        }
    }

    #[async_trait]
    impl MediaFetcher for StubFetcher {
        async fn probe(&self, _media: &PlayableMedia) -> Result<MediaInfo, MediaFetchError> {
            self.probes.fetch_add(1, Ordering::SeqCst);
            Ok(MediaInfo {
                content_length: self.bytes.len() as u64,
                supports_ranges: true,
                content_type: Some("audio/mp4".to_owned()),
            })
        }

        async fn open_continuous(
            &self,
            _media: &PlayableMedia,
        ) -> Result<MediaBody, MediaFetchError> {
            let chunk = Bytes::from(self.bytes.clone());
            Ok(MediaBody {
                content_length: Some(chunk.len() as u64),
                chunks: Box::pin(tokio_stream::once(Ok(chunk))),
            })
        }
    }

    struct StubConverter {
        output: Vec<u8>,
        starts: AtomicUsize,
        available: bool,
    }

    impl StubConverter {
        fn new(output: &[u8]) -> Self {
            Self {
                output: output.to_vec(),
                starts: AtomicUsize::new(0),
                available: true,
            }
        }
    }

    #[async_trait]
    impl Converter for StubConverter {
        fn available(&self) -> bool {
            self.available
        }

        async fn start(
            &self,
            _input: ConversionInput,
            _target: ConversionTarget,
        ) -> Result<MediaBody, DeliveryError> {
            self.starts.fetch_add(1, Ordering::SeqCst);
            let (tx, rx) = mpsc::channel(2);
            let bytes = Bytes::from(self.output.clone());
            tokio::spawn(async move {
                let _ = tx.send(Ok(bytes)).await;
            });
            Ok(MediaBody {
                content_length: None,
                chunks: Box::pin(tokio_stream::wrappers::ReceiverStream::new(rx)),
            })
        }
    }

    struct StubDurations(Option<u64>);

    #[async_trait]
    impl TrackDurations for StubDurations {
        async fn duration_ms(&self, _track: &TrackId) -> Result<Option<u64>, TrackDurationError> {
            Ok(self.0)
        }
    }

    fn key(id: &str) -> SourceKey {
        let identity = SourceIdentity::new(
            ProviderId::new("youtube_music".to_owned()).unwrap(),
            SourceScope::Global,
            id.to_owned(),
        )
        .unwrap();
        SourceKey::new(&PlaybackSource::from_identity(identity).unwrap())
    }

    fn remote(url: &str, duration_ms: Option<u64>) -> ResolvedPlayback {
        ResolvedPlayback::Remote(PlayableMedia::new(
            PlaybackUrl::new(url.to_owned()).unwrap(),
            HashMap::new(),
            None,
            MediaMetadata::new(
                Some("audio/mp4".to_owned()),
                None,
                Some("aac".to_owned()),
                Some(128.0),
                duration_ms,
            )
            .unwrap(),
        ))
    }

    fn delivery(fetcher: Arc<dyn MediaFetcher>, max_sessions: usize) -> StreamDelivery {
        let dir = std::env::temp_dir().join(format!("whio-delivery-{}", uuid::Uuid::now_v7()));
        std::fs::create_dir_all(&dir).unwrap();
        StreamDelivery::new(fetcher, dir, max_sessions)
    }

    async fn read_body(result: DeliveryResult) -> (StatusCode, axum::http::HeaderMap, Vec<u8>) {
        let mut bytes = Vec::new();
        let mut stream = result.body.into_data_stream();
        while let Some(chunk) = stream.next().await {
            bytes.extend_from_slice(&chunk.unwrap());
        }
        (result.status, result.headers, bytes)
    }

    #[tokio::test]
    async fn spool_serves_full_and_ranged_bytes_and_reuses_cache() {
        let fetcher = Arc::new(StubFetcher::new(b"0123456789abcdef"));
        let svc = delivery(fetcher.clone(), 4);
        let k = key("reuse-test");
        let r = remote("https://media.example.test/a", Some(10_000));
        let track = TrackId::new();

        let first = svc
            .deliver(&k, &r, &StreamRequest::default(), &track, None)
            .await
            .unwrap();
        let (status, _, body) = read_body(first).await;
        assert_eq!(status, StatusCode::OK);
        assert_eq!(body, b"0123456789abcdef");

        let second = svc
            .deliver(
                &k,
                &r,
                &StreamRequest::default(),
                &track,
                Some("bytes=4-7".to_owned()),
            )
            .await
            .unwrap();
        let (status, _, body) = read_body(second).await;
        assert_eq!(status, StatusCode::PARTIAL_CONTENT);
        assert_eq!(body, b"4567");
        assert_eq!(fetcher.probes(), 1);

        let err = svc
            .deliver(
                &k,
                &r,
                &StreamRequest::default(),
                &track,
                Some("bytes=100-200".to_owned()),
            )
            .await
            .err()
            .unwrap();
        assert!(matches!(err, DeliveryError::Range { .. }));
    }

    #[tokio::test]
    async fn session_limit_rejects_excess_concurrent_deliveries() {
        let fetcher = Arc::new(StubFetcher::new(b"abcdefgh"));
        let svc = delivery(fetcher, 1);
        let k = key("session-limit");
        let r = remote("https://media.example.test/s", None);
        let track = TrackId::new();

        let held = svc
            .deliver(&k, &r, &StreamRequest::default(), &track, None)
            .await
            .unwrap();
        let err = svc
            .deliver(&k, &r, &StreamRequest::default(), &track, None)
            .await
            .err()
            .unwrap();
        assert!(matches!(err, DeliveryError::Overloaded));
        drop(held);
    }

    #[tokio::test]
    async fn local_file_is_served_from_disk_without_fetcher() {
        let fetcher = Arc::new(StubFetcher::new(b"unused"));
        let svc = delivery(fetcher.clone(), 2);
        let path = std::env::temp_dir().join(format!("whio-local-{}.flac", uuid::Uuid::now_v7()));
        tokio::fs::write(&path, b"local-audio-bytes").await.unwrap();

        let media = LocalMedia::new(path.clone(), 17, Some("audio/flac".to_owned())).unwrap();
        let k = SourceKey::new(
            &PlaybackSource::from_identity(
                SourceIdentity::new(
                    ProviderId::new(crate::library::domain::LOCAL_PROVIDER_ID.to_owned()).unwrap(),
                    SourceScope::Named("/tmp".to_owned()),
                    path.to_string_lossy().into_owned(),
                )
                .unwrap(),
            )
            .unwrap(),
        );
        let result = svc
            .deliver(
                &k,
                &ResolvedPlayback::Local(media),
                &StreamRequest::default(),
                &TrackId::new(),
                Some("bytes=0-4".to_owned()),
            )
            .await
            .unwrap();
        let (status, _, body) = read_body(result).await;
        assert_eq!(status, StatusCode::PARTIAL_CONTENT);
        assert_eq!(body, b"local");
        assert_eq!(fetcher.probes(), 0);
        let _ = tokio::fs::remove_file(&path).await;
    }

    #[tokio::test]
    async fn deliver_spec_and_cached_spec_reuse_converted_spool_without_reresolve() {
        let fetcher = Arc::new(StubFetcher::new(b"raw-remote-bytes"));
        let converter = Arc::new(StubConverter::new(b"transcoded-mp3-output"));
        let svc = delivery(fetcher.clone(), 4)
            .with_converter(converter.clone())
            .with_track_durations(Arc::new(StubDurations(Some(30_000))));
        let k = key("transcode-cache");
        let r = remote("https://media.example.test/t", Some(30_000));
        let track = TrackId::new();
        let spec = TranscodeSpec::new(Container::Mp3, AudioCodec::Mp3, Some(192));

        let first = svc
            .deliver_spec(
                &k,
                &r,
                spec,
                None,
                true,
                &track,
                Some("bytes=0-9".to_owned()),
            )
            .await
            .unwrap();
        let (status, _, body) = read_body(first).await;
        assert_eq!(status, StatusCode::PARTIAL_CONTENT);
        assert_eq!(body, b"transcoded");

        let cached = svc
            .cached_spec(&k, spec, None, true, &track, Some("bytes=10-20".to_owned()))
            .await
            .expect("cached_spec should hit existing converted spool")
            .unwrap();
        let (status, _, body) = read_body(cached).await;
        assert_eq!(status, StatusCode::PARTIAL_CONTENT);
        assert_eq!(body, b"-mp3-output");
        assert_eq!(fetcher.probes(), 1);
        assert_eq!(converter.starts.load(Ordering::SeqCst), 1);
    }

    #[tokio::test]
    async fn track_duration_ms_returns_db_duration_for_hls() {
        let fetcher = Arc::new(StubFetcher::new(b""));
        let svc = delivery(fetcher, 2).with_track_durations(Arc::new(StubDurations(Some(185_000))));
        assert_eq!(
            svc.track_duration_ms(&TrackId::new()).await.unwrap(),
            Some(185_000)
        );
    }
}
