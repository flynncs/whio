use axum::{
    Extension, Json,
    body::Bytes,
    extract::{Path, State},
    http::{
        HeaderMap, HeaderValue, StatusCode,
        header::{CACHE_CONTROL, CONTENT_TYPE, RANGE},
    },
    response::{IntoResponse, Response},
};
use serde::Deserialize;
use whio_subsonic_api::models;

use crate::{
    features::music_library::domain::TrackId,
    features::playback::{
        ClientCapabilities, CodecLimitation, CodecProfileRule, DeliveryProtocol,
        DirectPlayProfileRule, LimitationComparison, LimitationName, StreamInfo,
        TranscodingProfileRule,
        delivery::{
            DEFAULT_HLS_SEGMENT_SECONDS, HLS_PLAYLIST_CONTENT_TYPE, HLS_SEGMENT_CONTENT_TYPE,
            build_vod_playlist, into_response,
        },
        evaluate_decision,
    },
    platform::raw_query::RawQuery,
    platform::request::RequestContext,
};

use super::{
    SubsonicAuth, SubsonicError,
    envelope::{failed_response, transcode_decision_envelope},
    state::SubsonicState,
};

#[derive(Debug, Default, Deserialize)]
#[serde(default, rename_all = "camelCase")]
struct ClientInfoInput {
    name: String,
    platform: String,
    max_audio_bitrate: Option<i64>,
    max_transcoding_audio_bitrate: Option<i64>,
    direct_play_profiles: Vec<DirectPlayProfileInput>,
    transcoding_profiles: Vec<TranscodingProfileInput>,
    codec_profiles: Vec<CodecProfileInput>,
}

#[derive(Debug, Default, Deserialize)]
#[serde(default, rename_all = "camelCase")]
struct DirectPlayProfileInput {
    containers: Vec<String>,
    audio_codecs: Vec<String>,
    protocols: Vec<String>,
    max_audio_channels: Option<i32>,
}

#[derive(Debug, Default, Deserialize)]
#[serde(default, rename_all = "camelCase")]
struct TranscodingProfileInput {
    container: String,
    audio_codec: String,
    protocol: String,
    max_audio_channels: Option<i32>,
}

#[derive(Debug, Default, Deserialize)]
#[serde(default, rename_all = "camelCase")]
struct CodecProfileInput {
    r#type: String,
    name: String,
    limitations: Vec<LimitationInput>,
}

#[derive(Debug, Default, Deserialize)]
#[serde(default, rename_all = "camelCase")]
struct LimitationInput {
    name: String,
    comparison: String,
    values: Vec<String>,
    required: bool,
}

pub(super) async fn get_transcode_decision(
    State(state): State<SubsonicState>,
    Extension(context): Extension<RequestContext>,
    auth: SubsonicAuth,
    query: RawQuery,
    body: Bytes,
) -> Response {
    let principal = match super::authenticate(&state, &context, auth).await {
        Ok(principal) => principal,
        Err(response) => return response,
    };
    let Some(media_id) = query.get("mediaId") else {
        return SubsonicError::MissingParameter.into_response();
    };
    let Some(media_type) = query.get("mediaType") else {
        return SubsonicError::MissingParameter.into_response();
    };
    if let Some(response) = media_type_rejection(media_type) {
        return response;
    }
    let Ok(track_id) = media_id.parse::<TrackId>() else {
        return error_response(
            StatusCode::BAD_REQUEST,
            models::error::Code::Variant0,
            "Invalid track ID.",
        );
    };
    let Ok(client_info) = serde_json::from_slice::<ClientInfoInput>(&body) else {
        return error_response(
            StatusCode::BAD_REQUEST,
            models::error::Code::Variant10,
            "Invalid client info payload.",
        );
    };

    let user_uuid = principal.user_id.as_uuid();
    let (source_key, source_audio) = match state
        .streaming()
        .inspect_source(&track_id, Some(&user_uuid), &context)
        .await
    {
        Ok(found) => found,
        Err(error) => return super::stream_failure_response(&context, error),
    };

    let capabilities = client_capabilities_from_wire(client_info);
    let outcome = evaluate_decision(
        &capabilities,
        &source_audio,
        state.streaming().can_transcode(),
        state.streaming().can_hls(),
    );

    let transcode_params = outcome.target.map(|(spec, protocol)| {
        state
            .transcode_signer()
            .issue(user_uuid, &track_id, &source_key.tag(), spec, protocol)
    });

    let decision = models::TranscodeDecision {
        can_direct_play: outcome.can_direct_play,
        can_transcode: outcome.can_transcode,
        transcode_reason: (!outcome.transcode_reasons.is_empty()).then(|| {
            outcome
                .transcode_reasons
                .into_iter()
                .map(str::to_owned)
                .collect()
        }),
        error_reason: outcome.error_reason.map(str::to_owned),
        transcode_params,
        source_stream: Some(Box::new(map_stream_details(outcome.source_stream))),
        transcode_stream: outcome
            .transcode_stream
            .map(|stream| Box::new(map_stream_details(stream))),
    };

    Json(transcode_decision_envelope(decision)).into_response()
}

struct VerifiedStream {
    user_uuid: uuid::Uuid,
    track_id: TrackId,
    claims: crate::features::playback::TranscodeTokenClaims,
}

async fn verify_stream_request(
    state: &SubsonicState,
    context: &RequestContext,
    auth: SubsonicAuth,
    query: &RawQuery,
) -> Result<VerifiedStream, Box<Response>> {
    let principal = super::authenticate(state, context, auth)
        .await
        .map_err(Box::new)?;
    let Some(media_id) = query.get("mediaId") else {
        return Err(Box::new(SubsonicError::MissingParameter.into_response()));
    };
    let Some(media_type) = query.get("mediaType") else {
        return Err(Box::new(SubsonicError::MissingParameter.into_response()));
    };
    let Some(raw_params) = query.get("transcodeParams") else {
        return Err(Box::new(SubsonicError::MissingParameter.into_response()));
    };
    if let Some(response) = media_type_rejection(media_type) {
        return Err(Box::new(response));
    }
    let Ok(track_id) = media_id.parse::<TrackId>() else {
        return Err(Box::new(error_response(
            StatusCode::BAD_REQUEST,
            models::error::Code::Variant0,
            "Invalid track ID.",
        )));
    };
    let user_uuid = principal.user_id.as_uuid();
    let Ok(claims) = state
        .transcode_signer()
        .verify(raw_params, user_uuid, &track_id)
    else {
        return Err(Box::new(error_response(
            StatusCode::BAD_REQUEST,
            models::error::Code::Variant10,
            "Invalid or expired transcodeParams.",
        )));
    };
    Ok(VerifiedStream {
        user_uuid,
        track_id,
        claims,
    })
}

pub(super) async fn get_transcode_stream(
    State(state): State<SubsonicState>,
    Extension(context): Extension<RequestContext>,
    auth: SubsonicAuth,
    query: RawQuery,
    headers: HeaderMap,
) -> Response {
    let verified = match verify_stream_request(&state, &context, auth, &query).await {
        Ok(verified) => verified,
        Err(response) => return *response,
    };
    let offset = match query.get("offset") {
        None => None,
        Some(raw) => match raw.trim().parse::<u32>() {
            Ok(seconds) => (seconds > 0).then_some(seconds),
            Err(_) => {
                return error_response(
                    StatusCode::BAD_REQUEST,
                    models::error::Code::Variant10,
                    "Invalid offset parameter.",
                );
            }
        },
    };

    let client_range = headers
        .get(RANGE)
        .and_then(|value| value.to_str().ok())
        .map(str::to_owned);

    match verified.claims.protocol {
        DeliveryProtocol::Http => {
            match state
                .streaming()
                .stream_transcoded(
                    &verified.track_id,
                    &verified.claims.source_tag,
                    verified.claims.spec,
                    offset,
                    false,
                    Some(&verified.user_uuid),
                    &context,
                    client_range,
                )
                .await
            {
                Ok(delivery) => into_response(delivery),
                Err(error) => super::stream_failure_response(&context, error),
            }
        }
        DeliveryProtocol::Hls => {
            serve_hls_subsonic(
                &state,
                &context,
                &query,
                &verified.track_id,
                &verified.claims,
                verified.user_uuid,
            )
            .await
        }
    }
}

pub(super) async fn get_transcode_hls_init(
    State(state): State<SubsonicState>,
    Extension(context): Extension<RequestContext>,
    auth: SubsonicAuth,
    query: RawQuery,
) -> Response {
    let verified = match verify_stream_request(&state, &context, auth, &query).await {
        Ok(verified) => verified,
        Err(response) => return *response,
    };
    if verified.claims.protocol != DeliveryProtocol::Hls {
        return error_response(
            StatusCode::BAD_REQUEST,
            models::error::Code::Variant10,
            "Expected an HLS transcodeParams token.",
        );
    }
    serve_hls_init(
        &state,
        &context,
        &verified.track_id,
        &verified.claims,
        verified.user_uuid,
    )
    .await
}

pub(super) async fn get_transcode_hls_segment(
    State(state): State<SubsonicState>,
    Extension(context): Extension<RequestContext>,
    auth: SubsonicAuth,
    Path(raw_segment): Path<String>,
    query: RawQuery,
) -> Response {
    let verified = match verify_stream_request(&state, &context, auth, &query).await {
        Ok(verified) => verified,
        Err(response) => return *response,
    };
    if verified.claims.protocol != DeliveryProtocol::Hls {
        return error_response(
            StatusCode::BAD_REQUEST,
            models::error::Code::Variant10,
            "Expected an HLS transcodeParams token.",
        );
    }
    serve_hls_segment_by_name(
        &state,
        &context,
        &verified.track_id,
        &verified.claims,
        verified.user_uuid,
        &raw_segment,
    )
    .await
}

async fn serve_hls_subsonic(
    state: &SubsonicState,
    context: &RequestContext,
    query: &RawQuery,
    track_id: &TrackId,
    claims: &crate::features::playback::TranscodeTokenClaims,
    user_uuid: uuid::Uuid,
) -> Response {
    match query.get("segment") {
        None => {
            let duration_ms = match state
                .streaming()
                .hls_duration_ms(
                    track_id,
                    Some(&claims.source_tag),
                    Some(&user_uuid),
                    context,
                )
                .await
            {
                Ok(duration) => duration,
                Err(error) => return super::stream_failure_response(context, error),
            };
            let mut serializer = form_urlencoded::Serializer::new(String::new());
            for (name, val) in query.pairs() {
                if name != "segment" {
                    serializer.append_pair(name, val);
                }
            }
            let qs = serializer.finish();
            let init_uri = format!("getTranscodeStream/init.mp4?{qs}");
            let playlist = build_vod_playlist(
                duration_ms,
                DEFAULT_HLS_SEGMENT_SECONDS,
                &init_uri,
                |index| format!("getTranscodeStream/{index}.m4s?{qs}"),
            );
            binary_response(
                HLS_PLAYLIST_CONTENT_TYPE,
                "private, no-store",
                playlist.into_bytes(),
            )
        }
        Some("init" | "init.mp4") => {
            serve_hls_init(state, context, track_id, claims, user_uuid).await
        }
        Some(raw) => {
            serve_hls_segment_by_name(state, context, track_id, claims, user_uuid, raw).await
        }
    }
}

async fn serve_hls_init(
    state: &SubsonicState,
    context: &RequestContext,
    track_id: &TrackId,
    claims: &crate::features::playback::TranscodeTokenClaims,
    user_uuid: uuid::Uuid,
) -> Response {
    match state
        .streaming()
        .hls_init(
            track_id,
            Some(&claims.source_tag),
            claims.spec,
            Some(&user_uuid),
            context,
        )
        .await
    {
        Ok(bytes) => binary_response(HLS_SEGMENT_CONTENT_TYPE, "private, max-age=3600", bytes),
        Err(error) => super::stream_failure_response(context, error),
    }
}

async fn serve_hls_segment_by_name(
    state: &SubsonicState,
    context: &RequestContext,
    track_id: &TrackId,
    claims: &crate::features::playback::TranscodeTokenClaims,
    user_uuid: uuid::Uuid,
    raw: &str,
) -> Response {
    let trimmed = raw.trim();
    let digits = trimmed.strip_suffix(".m4s").unwrap_or(trimmed);
    let Ok(index) = digits.parse::<u32>() else {
        return error_response(
            StatusCode::BAD_REQUEST,
            models::error::Code::Variant10,
            "Invalid segment parameter.",
        );
    };
    match state
        .streaming()
        .hls_segment(
            track_id,
            Some(&claims.source_tag),
            claims.spec,
            index,
            Some(&user_uuid),
            context,
        )
        .await
    {
        Ok(bytes) => binary_response(HLS_SEGMENT_CONTENT_TYPE, "private, max-age=3600", bytes),
        Err(error) => super::stream_failure_response(context, error),
    }
}

fn binary_response(
    content_type: &'static str,
    cache_control: &'static str,
    bytes: Vec<u8>,
) -> Response {
    let mut response = Response::new(axum::body::Body::from(bytes));
    *response.status_mut() = StatusCode::OK;
    response
        .headers_mut()
        .insert(CONTENT_TYPE, HeaderValue::from_static(content_type));
    response
        .headers_mut()
        .insert(CACHE_CONTROL, HeaderValue::from_static(cache_control));
    response
}

fn media_type_rejection(media_type: &str) -> Option<Response> {
    match media_type.trim().to_ascii_lowercase().as_str() {
        "song" => None,
        "podcast" => Some(error_response(
            StatusCode::NOT_FOUND,
            models::error::Code::Variant70,
            "Podcasts are not supported.",
        )),
        _ => Some(error_response(
            StatusCode::BAD_REQUEST,
            models::error::Code::Variant10,
            "Invalid mediaType parameter.",
        )),
    }
}

fn error_response(status: StatusCode, code: models::error::Code, message: &str) -> Response {
    let mut response = failed_response(code, message).into_response();
    *response.status_mut() = status;
    response
}

fn normalize_bitrate_kbps(raw: Option<i64>) -> Option<u32> {
    let raw = raw?;
    if raw <= 0 {
        None
    } else if raw > 20_000 {
        u32::try_from(raw / 1000).ok().filter(|v| *v > 0)
    } else {
        u32::try_from(raw).ok()
    }
}

fn parse_protocol(raw: &str) -> Option<DeliveryProtocol> {
    match raw.trim().to_ascii_lowercase().as_str() {
        "http" => Some(DeliveryProtocol::Http),
        "hls" => Some(DeliveryProtocol::Hls),
        _ => None,
    }
}

fn parse_channels(raw: Option<i32>) -> Option<u8> {
    raw.and_then(|v| u8::try_from(v).ok()).filter(|v| *v > 0)
}

fn parse_limitation(input: LimitationInput) -> Option<CodecLimitation> {
    let name = match input.name.trim().to_ascii_lowercase().as_str() {
        "audiochannels" => LimitationName::AudioChannels,
        "audiobitrate" => LimitationName::AudioBitrate,
        "audioprofile" => LimitationName::AudioProfile,
        "audiosamplerate" => LimitationName::AudioSamplerate,
        "audiobitdepth" => LimitationName::AudioBitdepth,
        _ => return None,
    };
    let comparison = match input.comparison.trim().to_ascii_lowercase().as_str() {
        "equals" => LimitationComparison::Equals,
        "notequals" => LimitationComparison::NotEquals,
        "lessthanequal" => LimitationComparison::LessThanEqual,
        "greaterthanequal" => LimitationComparison::GreaterThanEqual,
        _ => return None,
    };
    Some(CodecLimitation {
        name,
        comparison,
        values: input.values,
        required: input.required,
    })
}

fn client_capabilities_from_wire(input: ClientInfoInput) -> ClientCapabilities {
    let _ = (&input.name, &input.platform);
    ClientCapabilities {
        max_audio_bitrate_kbps: normalize_bitrate_kbps(input.max_audio_bitrate),
        max_transcoding_audio_bitrate_kbps: normalize_bitrate_kbps(
            input.max_transcoding_audio_bitrate,
        ),
        direct_play_profiles: input
            .direct_play_profiles
            .into_iter()
            .map(|p| DirectPlayProfileRule {
                containers: p.containers,
                audio_codecs: p.audio_codecs,
                protocols: p
                    .protocols
                    .iter()
                    .filter_map(|raw| parse_protocol(raw))
                    .collect(),
                max_audio_channels: parse_channels(p.max_audio_channels),
            })
            .collect(),
        transcoding_profiles: input
            .transcoding_profiles
            .into_iter()
            .filter_map(|p| {
                let protocol = parse_protocol(&p.protocol)?;
                Some(TranscodingProfileRule {
                    container: p.container,
                    audio_codec: p.audio_codec,
                    protocol,
                    max_audio_channels: parse_channels(p.max_audio_channels),
                })
            })
            .collect(),
        codec_profiles: input
            .codec_profiles
            .into_iter()
            .filter(|c| c.r#type.is_empty() || c.r#type.eq_ignore_ascii_case("AudioCodec"))
            .map(|c| CodecProfileRule {
                name: c.name,
                limitations: c
                    .limitations
                    .into_iter()
                    .filter_map(parse_limitation)
                    .collect(),
            })
            .collect(),
    }
}

fn map_stream_details(info: StreamInfo) -> models::StreamDetails {
    models::StreamDetails {
        protocol: match info.protocol {
            DeliveryProtocol::Http => models::stream_details::Protocol::Http,
            DeliveryProtocol::Hls => models::stream_details::Protocol::Hls,
        },
        container: info.container,
        codec: info.codec,
        audio_channels: info.audio_channels.map(i32::from),
        audio_bitrate: info
            .audio_bitrate_kbps
            .and_then(|kbps| i32::try_from(kbps.saturating_mul(1000)).ok()),
        audio_profile: None,
        audio_samplerate: info
            .audio_samplerate_hz
            .and_then(|hz| i32::try_from(hz).ok()),
        audio_bitdepth: info.audio_bitdepth.map(i32::from),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::features::playback::{AudioCodec, Container, SourceAudio, TranscodeSpec};

    #[test]
    fn normalizes_bps_and_kbps_limits() {
        assert_eq!(normalize_bitrate_kbps(None), None);
        assert_eq!(normalize_bitrate_kbps(Some(0)), None);
        assert_eq!(normalize_bitrate_kbps(Some(-1)), None);
        assert_eq!(normalize_bitrate_kbps(Some(320_000)), Some(320));
        assert_eq!(normalize_bitrate_kbps(Some(256_000)), Some(256));
        assert_eq!(normalize_bitrate_kbps(Some(192)), Some(192));
    }

    #[test]
    fn arpeggi_client_info_json_decodes_and_evaluates_to_mp4_aac_bps() {
        let payload = serde_json::json!({
            "name": "Arpeggi",
            "platform": "iOS",
            "maxTranscodingAudioBitrate": 256000,
            "directPlayProfiles": [
                {
                    "containers": ["mp4", "m4a", "mp3"],
                    "audioCodecs": ["aac", "mp3"]
                }
            ],
            "transcodingProfiles": [
                {
                    "container": "mp4",
                    "audioCodec": "aac",
                    "protocol": "http",
                    "maxAudioChannels": 2
                }
            ]
        });

        let input: ClientInfoInput = serde_json::from_value(payload).unwrap();
        let caps = client_capabilities_from_wire(input);
        let source = SourceAudio {
            container: Some("flac".to_owned()),
            codec: Some("flac".to_owned()),
            bitrate_kbps: Some(900.0),
            sample_rate_hz: Some(44_100),
            bit_depth: Some(16),
            channels: Some(2),
            lossless: true,
            ..SourceAudio::default()
        };

        let outcome = evaluate_decision(&caps, &source, true, false);
        assert!(!outcome.can_direct_play);
        assert!(outcome.can_transcode);
        assert_eq!(
            outcome.target,
            Some((
                TranscodeSpec::new(Container::Mp4, AudioCodec::Aac, Some(256)),
                DeliveryProtocol::Http
            ))
        );
        let stream = map_stream_details(outcome.transcode_stream.unwrap());
        assert_eq!(stream.audio_bitrate, Some(256_000));
        assert_eq!(stream.container, "mp4");
        assert_eq!(stream.codec, "aac");
    }

    #[test]
    fn feishin_client_info_json_direct_plays_flac() {
        let payload = serde_json::json!({
            "name": "Feishin",
            "platform": "Desktop",
            "directPlayProfiles": [
                {
                    "containers": ["flac", "mp3", "ogg"],
                    "audioCodecs": ["flac", "mp3", "opus"],
                    "protocols": ["http"]
                }
            ]
        });

        let input: ClientInfoInput = serde_json::from_value(payload).unwrap();
        let caps = client_capabilities_from_wire(input);
        let source = SourceAudio {
            container: Some("flac".to_owned()),
            codec: Some("flac".to_owned()),
            bitrate_kbps: Some(900.0),
            sample_rate_hz: Some(44_100),
            bit_depth: Some(16),
            channels: Some(2),
            lossless: true,
            ..SourceAudio::default()
        };

        let outcome = evaluate_decision(&caps, &source, true, false);
        assert!(outcome.can_direct_play);
        assert!(outcome.target.is_none());
    }

    #[test]
    fn transcode_decision_envelope_wraps_subsonic_response() {
        let decision = models::TranscodeDecision::new(true, true);
        let json = serde_json::to_value(transcode_decision_envelope(decision)).unwrap();
        assert_eq!(json["subsonic-response"]["status"], "ok");
        assert_eq!(json["subsonic-response"]["openSubsonic"], true);
        assert_eq!(
            json["subsonic-response"]["transcodeDecision"]["canDirectPlay"],
            true
        );
    }

    #[test]
    fn ios_client_selects_hls_when_advertised_and_enabled() {
        let payload = serde_json::json!({
            "name": "Arpeggi",
            "platform": "iOS",
            "maxTranscodingAudioBitrate": 256000,
            "directPlayProfiles": [
                {
                    "containers": ["mp4", "m4a", "mp3"],
                    "audioCodecs": ["aac", "mp3"]
                }
            ],
            "transcodingProfiles": [
                {
                    "container": "mp4",
                    "audioCodec": "aac",
                    "protocol": "http"
                },
                {
                    "container": "mp4",
                    "audioCodec": "aac",
                    "protocol": "hls"
                }
            ]
        });

        let input: ClientInfoInput = serde_json::from_value(payload).unwrap();
        let caps = client_capabilities_from_wire(input);
        let source = SourceAudio {
            container: Some("flac".to_owned()),
            codec: Some("flac".to_owned()),
            bitrate_kbps: Some(900.0),
            lossless: true,
            ..SourceAudio::default()
        };

        let outcome = evaluate_decision(&caps, &source, true, true);
        assert!(outcome.can_transcode);
        assert_eq!(
            outcome.target,
            Some((
                TranscodeSpec::new(Container::Mp4, AudioCodec::Aac, Some(256)),
                DeliveryProtocol::Hls
            ))
        );
        let stream = map_stream_details(outcome.transcode_stream.unwrap());
        assert_eq!(stream.protocol, models::stream_details::Protocol::Hls);
    }
}
