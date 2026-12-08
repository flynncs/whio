use std::sync::Arc;

use axum::{
    Extension,
    extract::{Path, State},
    http::{HeaderMap, header::RANGE},
    response::Response,
};

use crate::{
    app::http::native::{auth::AuthenticatedPrincipal, playback_errors::ApiError},
    features::{
        music_library::domain::TrackId,
        playback::{PlaybackError, StreamRequest},
    },
};
use whio_platform::{raw_query::RawQuery, request::RequestContext};

#[derive(Clone)]
pub(crate) struct NativeState(pub(crate) Arc<crate::features::playback::StreamingService>);

pub(crate) enum StreamFailure {
    InvalidId(uuid::Error),
    Stream(PlaybackError),
}

pub(crate) async fn stream_response(
    state: &NativeState,
    context: &RequestContext,
    raw_id: &str,
    query: &RawQuery,
    headers: &HeaderMap,
    principal: &AuthenticatedPrincipal,
) -> Result<Response, StreamFailure> {
    use crate::features::playback::delivery::into_response;

    let track_id = raw_id
        .parse::<TrackId>()
        .map_err(StreamFailure::InvalidId)?;

    let user_uuid = principal.0.user_id.as_uuid();
    let client_range = headers
        .get(RANGE)
        .and_then(|value| value.to_str().ok())
        .map(str::to_owned);
    let request = StreamRequest {
        format: query.get("format").map(str::to_owned),
        max_bitrate_kbps: query
            .get("maxBitRate")
            .and_then(|raw| raw.parse::<u32>().ok())
            .filter(|kbps| *kbps > 0),
        client: query.get("c").map(str::to_owned),
        time_offset_seconds: query
            .get("timeOffset")
            .and_then(|raw| raw.parse::<u32>().ok())
            .filter(|seconds| *seconds > 0),
        estimate_content_length: query
            .get("estimateContentLength")
            .is_some_and(|raw| raw.eq_ignore_ascii_case("true")),
    };

    state
        .0
        .stream(&track_id, Some(&user_uuid), context, request, client_range)
        .await
        .map(into_response)
        .map_err(StreamFailure::Stream)
}

pub(crate) async fn stream(
    State(state): State<NativeState>,
    Extension(context): Extension<RequestContext>,
    principal: AuthenticatedPrincipal,
    Path(track_id): Path<String>,
    query: RawQuery,
    headers: HeaderMap,
) -> Result<Response, ApiError> {
    stream_response(&state, &context, &track_id, &query, &headers, &principal)
        .await
        .map_err(|failure| match failure {
            StreamFailure::InvalidId(error) => ApiError::InvalidTrackId {
                context: context.clone(),
                error,
            },
            StreamFailure::Stream(error) => ApiError::PlaybackStream {
                context: context.clone(),
                error,
            },
        })
}
