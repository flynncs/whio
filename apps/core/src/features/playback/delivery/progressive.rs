use std::{future::Future, time::Duration};

use axum::{
    body::Body,
    http::{HeaderMap, HeaderValue, StatusCode, header::CONTENT_TYPE},
};
use tokio_stream::StreamExt;

use super::{
    spool::{SpoolStrategy, failure_error},
    spool_cache::{Cached, SpoolKey},
};
use crate::features::playback::{
    AudioCodec, Container, DeliveryError, DeliveryResult, Representation, SourceAudio, SourceKey,
    StreamRequest,
    media::{ConversionInput, ConversionTarget, Converter, MediaInfo},
};

pub const DEFAULT_EXACT_LENGTH_WAIT_MS: u64 = 3_000;
pub const MAX_EXACT_LENGTH_WAIT_MS: u64 = 30_000;
const MP4_FINALIZE_WAIT: Duration = Duration::from_secs(30);
const MIN_RESERVE_BYTES: u64 = 4 * 1024 * 1024;
const FALLBACK_RESERVE_BYTES: u64 = 32 * 1024 * 1024;

pub(super) struct ProgressiveRequest<'a> {
    pub(super) key: &'a SourceKey,
    pub(super) representation: Representation,
    pub(super) source: &'a SourceAudio,
    pub(super) request: &'a StreamRequest,
    pub(super) duration_ms: Option<u64>,
    pub(super) duration_error: Option<DeliveryError>,
    pub(super) input_is_local_disk: bool,
    pub(super) client_range: Option<&'a str>,
}

pub(super) async fn deliver_offset<F, Fut>(
    converter: Option<&dyn Converter>,
    representation: Representation,
    time_offset_seconds: u32,
    open_input: F,
) -> Result<DeliveryResult, DeliveryError>
where
    F: FnOnce() -> Fut,
    Fut: Future<Output = Result<ConversionInput, DeliveryError>>,
{
    let Some(converter) = converter.filter(|converter| converter.available()) else {
        return Err(DeliveryError::ConversionUnavailable);
    };
    let input = open_input().await?;
    let body = converter
        .start(
            input,
            ConversionTarget {
                representation,
                time_offset_seconds: Some(time_offset_seconds),
                rate_constrained: false,
            },
        )
        .await?;
    let mut headers = HeaderMap::new();
    if let Some(content_type) = representation.content_type()
        && let Ok(value) = HeaderValue::from_str(content_type)
    {
        headers.insert(CONTENT_TYPE, value);
    }
    let stream = body
        .chunks
        .map(|chunk| chunk.map_err(|_| DeliveryError::Conversion));
    Ok(DeliveryResult {
        status: StatusCode::OK,
        headers,
        body: Body::from_stream(stream),
    })
}

fn wait_window_for(
    representation: Representation,
    input_is_local_disk: bool,
    exact_length_wait: Duration,
) -> Option<Duration> {
    let is_mp4 = matches!(
        representation,
        Representation::Transcoded(spec) if spec.container == Container::Mp4
    );
    let is_copy = matches!(
        representation,
        Representation::Transcoded(spec) if spec.codec == AudioCodec::Copy
    );
    let is_lossless = matches!(
        representation,
        Representation::Transcoded(spec) if spec.codec.is_lossless()
    );
    if is_mp4 {
        Some(exact_length_wait.max(MP4_FINALIZE_WAIT))
    } else if input_is_local_disk || is_copy || is_lossless {
        Some(exact_length_wait)
    } else {
        None
    }
}

pub(super) fn needs_length(request: &StreamRequest, client_range: Option<&str>) -> bool {
    client_range.is_some() || request.estimate_content_length
}

pub(super) async fn serve_existing_converted(
    spool: &SpoolStrategy,
    exact_length_wait: Duration,
    request: ProgressiveRequest<'_>,
    cached: &Cached,
) -> Result<DeliveryResult, DeliveryError> {
    let needs_length = needs_length(request.request, request.client_range);
    let spool_key = SpoolKey::new(request.key, request.representation);
    if needs_length {
        if let Some(wait) = wait_window_for(
            request.representation,
            request.input_is_local_disk,
            exact_length_wait,
        ) && !cached.spool.is_complete()
        {
            let _ = cached.spool.wait_complete(wait).await;
        }
        if cached.failed() {
            spool.invalidate(&spool_key, cached);
            return Err(failure_error(cached.spool.failure()));
        }
        if let Some(error) = request.duration_error
            && cached.advertised_length.get().is_none()
            && cached.spool.complete_length().is_none()
        {
            return Err(error);
        }
        let estimate = request.duration_ms.map(|ms| {
            request
                .representation
                .estimate_bytes(ms, request.source.bitrate_kbps)
        });
        return spool
            .serve_ranged(&spool_key, cached, estimate, request.client_range)
            .await;
    }
    spool.serve_chunked(&spool_key, cached).await
}

pub(super) async fn deliver_converted<F, Fut>(
    spool: &SpoolStrategy,
    converter: Option<&dyn Converter>,
    exact_length_wait: Duration,
    request: ProgressiveRequest<'_>,
    open_input: F,
) -> Result<DeliveryResult, DeliveryError>
where
    F: FnOnce() -> Fut,
    Fut: Future<Output = Result<ConversionInput, DeliveryError>>,
{
    let needs_length = request.client_range.is_some() || request.request.estimate_content_length;
    let is_mp4 = matches!(
        request.representation,
        Representation::Transcoded(spec) if spec.container == Container::Mp4
    );
    let wait_window = wait_window_for(
        request.representation,
        request.input_is_local_disk,
        exact_length_wait,
    );
    let spool_key = SpoolKey::new(request.key, request.representation);

    if let Some(cached) = spool.lookup(&spool_key) {
        return serve_existing_converted(spool, exact_length_wait, request, &cached).await;
    }

    let Some(converter) = converter.filter(|converter| converter.available()) else {
        return Err(DeliveryError::ConversionUnavailable);
    };

    if needs_length
        && !is_mp4
        && let Some(error) = request.duration_error
    {
        return Err(error);
    }

    let estimate = request.duration_ms.map(|ms| {
        request
            .representation
            .estimate_bytes(ms, request.source.bitrate_kbps)
    });
    let content_type = request.representation.content_type().map(str::to_owned);

    if needs_length {
        if !is_mp4 && !request.input_is_local_disk && estimate.is_none() {
            return Err(DeliveryError::MissingDuration);
        }
        if let Some(est) = estimate {
            let preview_info = MediaInfo {
                content_length: est,
                supports_ranges: true,
                content_type: content_type.clone(),
            };
            SpoolStrategy::validate(&preview_info, request.client_range)?;
        }
    }

    let max_spool = spool.max_bytes();
    let min_reserve = MIN_RESERVE_BYTES.min(max_spool);
    let reserve_bytes = estimate
        .map(|est| est.saturating_mul(2).clamp(min_reserve, max_spool))
        .unwrap_or_else(|| FALLBACK_RESERVE_BYTES.min(max_spool));

    let rate_constrained = needs_length && !is_mp4;
    let target = ConversionTarget {
        representation: request.representation,
        time_offset_seconds: None,
        rate_constrained,
    };

    let cached = spool
        .start_unbounded_converted(
            &spool_key,
            content_type,
            reserve_bytes,
            converter,
            target,
            open_input,
        )
        .await?;

    if !needs_length {
        return spool.serve_chunked(&spool_key, &cached).await;
    }

    if let Some(wait) = wait_window {
        let _ = cached.spool.wait_complete(wait).await;
    }
    if cached.failed() {
        spool.invalidate(&spool_key, &cached);
        return Err(failure_error(cached.spool.failure()));
    }
    if let Some(error) = request.duration_error
        && cached.spool.complete_length().is_none()
    {
        return Err(error);
    }

    spool
        .serve_ranged(&spool_key, &cached, estimate, request.client_range)
        .await
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::features::playback::TranscodeSpec;

    #[test]
    fn remote_lossless_waits_for_exact_length_while_remote_lossy_stays_nonblocking() {
        let wait = Duration::from_secs(3);
        let flac =
            Representation::Transcoded(TranscodeSpec::new(Container::Flac, AudioCodec::Flac, None));
        let alac =
            Representation::Transcoded(TranscodeSpec::new(Container::Mp4, AudioCodec::Alac, None));
        let aac = Representation::Transcoded(TranscodeSpec::aac_encode(256));

        assert_eq!(wait_window_for(flac, false, wait), Some(wait));
        assert_eq!(wait_window_for(alac, false, wait), Some(MP4_FINALIZE_WAIT));
        assert_eq!(wait_window_for(aac, false, wait), None);
    }
}
