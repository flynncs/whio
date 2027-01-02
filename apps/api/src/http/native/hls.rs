use axum::{
    Extension,
    body::Body,
    extract::{Path, State},
    http::{
        HeaderValue, StatusCode,
        header::{CACHE_CONTROL, CONTENT_TYPE},
    },
    response::Response,
};

use crate::{
    AppState,
    http::native::{auth::AuthenticatedPrincipal, playback_errors::ApiError},
};
use whio::library::domain::TrackId;
use whio::platform::{
    http_response::{ErrorBody, invalid_request_response},
    raw_query::RawQuery,
    request::RequestContext,
};
use whio::playback::{
    AudioCodec, Container, TranscodeSpec,
    delivery::{
        DEFAULT_HLS_SEGMENT_SECONDS, HLS_PLAYLIST_CONTENT_TYPE, HLS_SEGMENT_CONTENT_TYPE,
        build_vod_playlist,
    },
    transcode::MAX_ENCODE_BITRATE_KBPS,
};

#[utoipa::path(
    get,
    path = "/playback/tracks/{track_id}/hls/playlist.m3u8",
    operation_id = "hlsPlaylist",
    tag = "playback",
    description = "an HLS playlist of fragmented mp4 segments. the segment and init urls carry the same query",
    params(
        ("track_id" = String, Path),
        ("codec" = Option<String>, Query, description = "aac (default) or alac"),
        ("maxBitRate" = Option<u32>, Query, description = "aac kbps, default 256"),
    ),
    responses(
        (status = 200, description = "the playlist", content_type = "application/vnd.apple.mpegurl"),
        (status = 400, description = "invalid_request", body = ErrorBody),
        (status = 401, description = "not signed in", body = ErrorBody),
        (status = 404, description = "no such track", body = ErrorBody),
    ),
)]
pub(crate) async fn playlist(
    State(state): State<AppState>,
    Extension(context): Extension<RequestContext>,
    principal: AuthenticatedPrincipal,
    Path(raw_id): Path<String>,
    query: RawQuery,
) -> Result<Response, ApiError> {
    let track_id = raw_id
        .parse::<TrackId>()
        .map_err(|error| ApiError::InvalidTrackId {
            context: context.clone(),
            error,
        })?;
    if parse_hls_spec(&query).is_err() {
        return Ok(invalid_request_response(context));
    }

    let user_uuid = principal.0.user_id.as_uuid();
    let duration_ms = state
        .streaming
        .hls_duration_ms(&track_id, None, Some(&user_uuid), &context)
        .await
        .map_err(|error| ApiError::PlaybackStream {
            context: context.clone(),
            error,
        })?;

    let suffix = query_suffix(&query);
    let init_uri = format!("init.mp4{suffix}");
    let body = build_vod_playlist(
        duration_ms,
        DEFAULT_HLS_SEGMENT_SECONDS,
        &init_uri,
        |index| format!("segment/{index}.m4s{suffix}"),
    );

    Ok(hls_response(
        HLS_PLAYLIST_CONTENT_TYPE,
        "private, no-store",
        body.into_bytes(),
    ))
}

#[utoipa::path(
    get,
    path = "/playback/tracks/{track_id}/hls/init.mp4",
    operation_id = "hlsInit",
    tag = "playback",
    params(
        ("track_id" = String, Path),
        ("codec" = Option<String>, Query, description = "aac (default) or alac"),
        ("maxBitRate" = Option<u32>, Query, description = "aac kbps, default 256"),
    ),
    responses(
        (status = 200, description = "the init segment", content_type = "video/mp4"),
        (status = 401, description = "not signed in", body = ErrorBody),
    ),
)]
pub(crate) async fn init(
    State(state): State<AppState>,
    Extension(context): Extension<RequestContext>,
    principal: AuthenticatedPrincipal,
    Path(raw_id): Path<String>,
    query: RawQuery,
) -> Result<Response, ApiError> {
    let track_id = raw_id
        .parse::<TrackId>()
        .map_err(|error| ApiError::InvalidTrackId {
            context: context.clone(),
            error,
        })?;
    let Ok(spec) = parse_hls_spec(&query) else {
        return Ok(invalid_request_response(context));
    };

    let user_uuid = principal.0.user_id.as_uuid();
    let bytes = state
        .streaming
        .hls_init(&track_id, None, spec, Some(&user_uuid), &context)
        .await
        .map_err(|error| ApiError::PlaybackStream {
            context: context.clone(),
            error,
        })?;

    Ok(hls_response(
        HLS_SEGMENT_CONTENT_TYPE,
        "private, max-age=3600",
        bytes,
    ))
}

#[utoipa::path(
    get,
    path = "/playback/tracks/{track_id}/hls/segment/{index}",
    operation_id = "hlsSegment",
    tag = "playback",
    params(
        ("track_id" = String, Path),
        ("index" = String, Path, description = "segment number, with or without .m4s"),
        ("codec" = Option<String>, Query, description = "aac (default) or alac"),
        ("maxBitRate" = Option<u32>, Query, description = "aac kbps, default 256"),
    ),
    responses(
        (status = 200, description = "a media segment", content_type = "video/mp4"),
        (status = 401, description = "not signed in", body = ErrorBody),
    ),
)]
pub(crate) async fn segment(
    State(state): State<AppState>,
    Extension(context): Extension<RequestContext>,
    principal: AuthenticatedPrincipal,
    Path((raw_id, raw_index)): Path<(String, String)>,
    query: RawQuery,
) -> Result<Response, ApiError> {
    let track_id = raw_id
        .parse::<TrackId>()
        .map_err(|error| ApiError::InvalidTrackId {
            context: context.clone(),
            error,
        })?;
    let trimmed = raw_index.trim();
    let digits = trimmed.strip_suffix(".m4s").unwrap_or(trimmed);
    let Ok(index) = digits.parse::<u32>() else {
        return Ok(invalid_request_response(context));
    };
    let Ok(spec) = parse_hls_spec(&query) else {
        return Ok(invalid_request_response(context));
    };

    let user_uuid = principal.0.user_id.as_uuid();
    let bytes = state
        .streaming
        .hls_segment(&track_id, None, spec, index, Some(&user_uuid), &context)
        .await
        .map_err(|error| ApiError::PlaybackStream {
            context: context.clone(),
            error,
        })?;

    Ok(hls_response(
        HLS_SEGMENT_CONTENT_TYPE,
        "private, max-age=3600",
        bytes,
    ))
}

fn parse_hls_spec(query: &RawQuery) -> Result<TranscodeSpec, ()> {
    let codec = match query.get("codec") {
        None => AudioCodec::Aac,
        Some(raw) if raw.trim().eq_ignore_ascii_case("aac") => AudioCodec::Aac,
        Some(raw) if raw.trim().eq_ignore_ascii_case("alac") => AudioCodec::Alac,
        Some(_) => return Err(()),
    };
    let max_bitrate = match query.get("maxBitRate") {
        None => None,
        Some(raw) => Some(raw.trim().parse::<u32>().map_err(|_| ())?),
    }
    .filter(|kbps| *kbps > 0)
    .map(|kbps| kbps.min(MAX_ENCODE_BITRATE_KBPS));

    let bitrate_kbps = match codec {
        AudioCodec::Alac => None,
        AudioCodec::Aac => codec.clamp_bitrate(max_bitrate),
        _ => None,
    };

    Ok(TranscodeSpec::new(Container::Mp4, codec, bitrate_kbps))
}

fn query_suffix(query: &RawQuery) -> String {
    if query.pairs().is_empty() {
        return String::new();
    }
    let mut serializer = form_urlencoded::Serializer::new(String::new());
    for (name, val) in query.pairs() {
        serializer.append_pair(name, val);
    }
    format!("?{}", serializer.finish())
}

fn hls_response(
    content_type: &'static str,
    cache_control: &'static str,
    bytes: Vec<u8>,
) -> Response {
    let mut response = Response::new(Body::from(bytes));
    *response.status_mut() = StatusCode::OK;
    response
        .headers_mut()
        .insert(CONTENT_TYPE, HeaderValue::from_static(content_type));
    response
        .headers_mut()
        .insert(CACHE_CONTROL, HeaderValue::from_static(cache_control));
    response
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_aac_and_alac_hls_query_specs() {
        let default_spec = parse_hls_spec(&RawQuery::parse("")).unwrap();
        assert_eq!(
            default_spec,
            TranscodeSpec::new(Container::Mp4, AudioCodec::Aac, Some(256))
        );

        let capped = parse_hls_spec(&RawQuery::parse("codec=aac&maxBitRate=128")).unwrap();
        assert_eq!(
            capped,
            TranscodeSpec::new(Container::Mp4, AudioCodec::Aac, Some(128))
        );

        let alac = parse_hls_spec(&RawQuery::parse("codec=alac&maxBitRate=128")).unwrap();
        assert_eq!(
            alac,
            TranscodeSpec::new(Container::Mp4, AudioCodec::Alac, None)
        );

        assert!(parse_hls_spec(&RawQuery::parse("codec=opus")).is_err());
    }
}
