use sqlx::PgPool;
use std::{
    collections::HashMap,
    sync::{
        Arc,
        atomic::{AtomicUsize, Ordering},
    },
};

use parking_lot::Mutex;

use crate::support;
use async_trait::async_trait;

use axum::{
    Router,
    body::{Body, to_bytes},
    http::{Request, StatusCode, header},
};
use bytes::Bytes;
use chrono::{DateTime, Utc};
use serde_json::{Value, json};
use support::{NATIVE_AUTH_QUERY, StorePorts, router};
use tower::ServiceExt;
use uuid::Uuid;
use whio::library::{
    catalogue::{
        CatalogueCandidate, CatalogueProvider, CatalogueSearch,
        ProviderError as CatalogueProviderError,
    },
    domain::{ProviderId, ProviderKind, SourceIdentity, SourceScope, TrackId, TrackMetadata},
};
use whio::platform::request::RequestContext;
use whio::playback::{
    ClientFormats, MediaMetadata, PlayableMedia, PlaybackProvider, PlaybackSource, PlaybackUrl,
    ResolvedPlayback, StreamingService,
    delivery::{DEFAULT_MAX_SESSIONS, StreamDelivery},
    media::{FfmpegConverter, MediaBody, MediaFetchError, MediaFetcher, MediaInfo},
    providers::ProviderError,
};

struct StubProvider {
    candidate: CatalogueCandidate,
    playback: Mutex<Option<PlayableMedia>>,
    reusable: bool,
    resolved_source: Mutex<Option<PlaybackSource>>,
    resolve_calls: AtomicUsize,
}

#[async_trait]
impl CatalogueProvider for StubProvider {
    async fn search_tracks(
        &self,
        _search: &CatalogueSearch,
        _context: &RequestContext,
    ) -> Result<Vec<CatalogueCandidate>, CatalogueProviderError> {
        Ok(vec![self.candidate.clone()])
    }
}

#[async_trait]
impl PlaybackProvider for StubProvider {
    fn kind(&self) -> ProviderKind {
        ProviderKind::YoutubeMusic
    }

    async fn resolve(
        &self,
        source: &PlaybackSource,
        _user: Option<&Uuid>,
        _context: &RequestContext,
    ) -> Result<Option<ResolvedPlayback>, ProviderError> {
        self.resolve_calls.fetch_add(1, Ordering::SeqCst);
        *self.resolved_source.lock() = Some(source.clone());
        let mut guard = self.playback.lock();
        let media = if self.reusable {
            guard.clone()
        } else {
            guard.take()
        };
        Ok(media.map(ResolvedPlayback::Remote))
    }
}

struct StubMediaFetcher {
    bytes: Vec<u8>,
    content_type: &'static str,
}

#[async_trait]
impl MediaFetcher for StubMediaFetcher {
    async fn probe(&self, _media: &PlayableMedia) -> Result<MediaInfo, MediaFetchError> {
        Ok(MediaInfo {
            content_length: self.bytes.len() as u64,
            supports_ranges: true,
            content_type: Some(self.content_type.to_owned()),
        })
    }

    async fn open_continuous(&self, _media: &PlayableMedia) -> Result<MediaBody, MediaFetchError> {
        let chunks = self
            .bytes
            .chunks(64 * 1024)
            .map(|chunk| Ok::<_, MediaFetchError>(Bytes::copy_from_slice(chunk)))
            .collect::<Vec<_>>();

        Ok(MediaBody {
            content_length: Some(self.bytes.len() as u64),
            chunks: Box::pin(tokio_stream::iter(chunks)),
        })
    }
}

fn source() -> SourceIdentity {
    SourceIdentity::new(
        ProviderId::new("youtube_music".to_owned()).unwrap(),
        SourceScope::Global,
        "source-123".to_owned(),
    )
    .unwrap()
}

fn candidate(source: SourceIdentity) -> CatalogueCandidate {
    CatalogueCandidate::new(
        source,
        TrackMetadata::from_names(
            "Instant Crush".to_owned(),
            vec!["Daft Punk".to_owned()],
            Some(337_000),
        )
        .unwrap(),
    )
}

fn playable_media() -> PlayableMedia {
    PlayableMedia::new(
        PlaybackUrl::new("https://media.example.test/audio".to_owned()).unwrap(),
        HashMap::from([("User-Agent".to_owned(), "whio-test".to_owned())]),
        Some("2026-08-08T00:00:00Z".parse::<DateTime<Utc>>().unwrap()),
        MediaMetadata::new(
            Some("audio/webm".to_owned()),
            Some(1_024),
            Some("opus".to_owned()),
            Some(128.5),
            Some(337_250),
        )
        .unwrap(),
    )
}

async fn app(pool: PgPool) -> (Router, Arc<StubProvider>) {
    app_with_media_bytes(pool, b"0123456789".to_vec()).await
}

fn conversion_media() -> PlayableMedia {
    PlayableMedia::new(
        PlaybackUrl::new("https://media.example.test/audio".to_owned()).unwrap(),
        HashMap::from([("User-Agent".to_owned(), "whio-test".to_owned())]),
        None,
        MediaMetadata::new(
            Some("audio/flac".to_owned()),
            Some(23_710),
            Some("flac".to_owned()),
            Some(900.0),
            Some(1_000),
        )
        .unwrap(),
    )
}

async fn app_with_conversion(pool: PgPool, bytes: Vec<u8>, formats: &str) -> Router {
    let source = source();
    let provider = Arc::new(StubProvider {
        candidate: candidate(source),
        playback: Mutex::new(Some(conversion_media())),
        reusable: true,
        resolved_source: Mutex::new(None),
        resolve_calls: AtomicUsize::new(0),
    });
    let ports = StorePorts::new(pool.clone());
    let (search, library) =
        ports.catalogue_service(vec![provider.clone() as Arc<dyn CatalogueProvider>]);
    let converter = Arc::new(FfmpegConverter::probe(std::path::PathBuf::from("ffmpeg"), 2).await);
    let hls_segmenter = converter.hls_segmenter();
    let delivery = StreamDelivery::new(
        Arc::new(StubMediaFetcher {
            bytes,
            content_type: "audio/flac",
        }),
        std::env::temp_dir(),
        DEFAULT_MAX_SESSIONS,
    )
    .with_hls_segmenter(hls_segmenter)
    .with_converter(converter)
    .with_client_formats(ClientFormats::parse(formats).unwrap());
    let playback = Arc::new(StreamingService::new(
        ports.source_queries(),
        vec![provider as Arc<dyn PlaybackProvider>],
        Arc::new(delivery),
    ));

    router(
        support::credentials::seeded_access(pool.clone()).await.0,
        search,
        library,
        playback,
    )
}

async fn app_with_media_bytes(pool: PgPool, bytes: Vec<u8>) -> (Router, Arc<StubProvider>) {
    app_with_upstream_media(pool, bytes, "audio/mpeg").await
}

async fn app_with_upstream_media(
    pool: PgPool,
    bytes: Vec<u8>,
    content_type: &'static str,
) -> (Router, Arc<StubProvider>) {
    let source = source();
    let provider = Arc::new(StubProvider {
        candidate: candidate(source),
        playback: Mutex::new(Some(playable_media())),
        reusable: false,
        resolved_source: Mutex::new(None),
        resolve_calls: AtomicUsize::new(0),
    });
    let ports = StorePorts::new(pool.clone());
    let (search, library) =
        ports.catalogue_service(vec![provider.clone() as Arc<dyn CatalogueProvider>]);
    let playback = Arc::new(StreamingService::new(
        ports.source_queries(),
        vec![provider.clone() as Arc<dyn PlaybackProvider>],
        Arc::new(StreamDelivery::new(
            Arc::new(StubMediaFetcher {
                bytes,
                content_type,
            }),
            std::env::temp_dir(),
            whio::playback::delivery::DEFAULT_MAX_SESSIONS,
        )),
    ));

    (
        router(
            support::credentials::seeded_access(pool.clone()).await.0,
            search,
            library,
            playback,
        ),
        provider,
    )
}

fn request(uri: &str, body: String) -> Request<Body> {
    Request::builder()
        .method("POST")
        .uri(format!("{uri}{NATIVE_AUTH_QUERY}"))
        .header("content-type", "application/json")
        .header("x-request-id", support::TEST_REQUEST_ID)
        .body(Body::from(body))
        .unwrap()
}

fn stream_request(uri: &str, range: Option<&str>) -> Request<Body> {
    let mut request = Request::builder()
        .method("GET")
        .uri(format!("{uri}{NATIVE_AUTH_QUERY}"))
        .header("x-request-id", support::TEST_REQUEST_ID);

    if let Some(range) = range {
        request = request.header(header::RANGE, range);
    }

    request.body(Body::empty()).unwrap()
}

fn unauthenticated_stream_request(uri: &str) -> Request<Body> {
    Request::builder()
        .method("GET")
        .uri(uri)
        .header("x-request-id", support::TEST_REQUEST_ID)
        .body(Body::empty())
        .unwrap()
}

async fn response_body(response: axum::response::Response) -> Value {
    let body = to_bytes(response.into_body(), 8192).await.unwrap();
    serde_json::from_slice(&body).unwrap()
}

#[sqlx::test(migrator = "whio::db::MIGRATOR")]
async fn unknown_track_id_returns_not_found(pool: PgPool) {
    let (app, resolver) = app(pool.clone()).await;
    let response = app
        .oneshot(stream_request(
            &format!("/playback/tracks/{}/stream", TrackId::new()),
            None,
        ))
        .await
        .unwrap();

    assert_eq!(response.status(), StatusCode::NOT_FOUND);
    assert_eq!(
        response_body(response).await,
        json!({
            "code": "track_not_found",
            "message": "The track was not found",
            "request_id": support::TEST_REQUEST_ID
        })
    );
    assert!(resolver.resolved_source.lock().is_none());
}

#[sqlx::test(migrator = "whio::db::MIGRATOR")]
async fn stream_requires_authentication(pool: PgPool) {
    let (app, _) = app(pool.clone()).await;
    let response = app
        .oneshot(unauthenticated_stream_request(
            "/playback/tracks/not-a-track-id/stream",
        ))
        .await
        .unwrap();

    assert_eq!(response.status(), StatusCode::UNAUTHORIZED);
}

#[sqlx::test(migrator = "whio::db::MIGRATOR")]
async fn invalid_track_id_returns_bad_request(pool: PgPool) {
    let (app, resolver) = app(pool.clone()).await;
    let response = app
        .oneshot(stream_request(
            "/playback/tracks/not-a-track-id/stream",
            None,
        ))
        .await
        .unwrap();

    assert_eq!(response.status(), StatusCode::BAD_REQUEST);
    assert_eq!(
        response_body(response).await,
        json!({
            "code": "invalid_request",
            "message": "The request is invalid",
            "request_id": support::TEST_REQUEST_ID
        })
    );
    assert!(resolver.resolved_source.lock().is_none());
}

async fn searched_track_id(app: &Router) -> String {
    let response = app
        .clone()
        .oneshot(request(
            "/catalogue/search",
            json!({"query": "Instant Crush", "limit": 5}).to_string(),
        ))
        .await
        .unwrap();

    response_body(response).await["results"][0]["id"]
        .as_str()
        .unwrap()
        .to_owned()
}

#[sqlx::test(migrator = "whio::db::MIGRATOR")]
async fn stream_returns_full_media_without_a_range(pool: PgPool) {
    let (app, _) = app(pool.clone()).await;
    let track_id = searched_track_id(&app).await;

    let response = app
        .oneshot(stream_request(
            &format!("/playback/tracks/{track_id}/stream"),
            None,
        ))
        .await
        .unwrap();

    assert_eq!(response.status(), StatusCode::OK);
    assert_eq!(response.headers()[header::ACCEPT_RANGES], "bytes");
    assert_eq!(response.headers()[header::CONTENT_LENGTH], "10");
    assert_eq!(
        to_bytes(response.into_body(), 1024).await.unwrap(),
        "0123456789"
    );
}

#[sqlx::test(migrator = "whio::db::MIGRATOR")]
async fn stream_returns_requested_partial_media(pool: PgPool) {
    let (app, _) = app(pool.clone()).await;
    let track_id = searched_track_id(&app).await;

    let response = app
        .oneshot(stream_request(
            &format!("/playback/tracks/{track_id}/stream"),
            Some("bytes=2-5"),
        ))
        .await
        .unwrap();

    assert_eq!(response.status(), StatusCode::PARTIAL_CONTENT);
    assert_eq!(response.headers()[header::CONTENT_LENGTH], "4");
    assert_eq!(response.headers()[header::CONTENT_RANGE], "bytes 2-5/10");
    assert_eq!(to_bytes(response.into_body(), 1024).await.unwrap(), "2345");
}

#[sqlx::test(migrator = "whio::db::MIGRATOR")]
async fn stream_returns_exact_bytes_for_large_media(pool: PgPool) {
    const TEST_CHUNK_SIZE: usize = 1024 * 1024;

    let bytes = (0..TEST_CHUNK_SIZE + 17)
        .map(|index| (index % 251) as u8)
        .collect::<Vec<_>>();
    let expected = bytes.clone();
    let (app, _) = app_with_media_bytes(pool.clone(), bytes).await;
    let track_id = searched_track_id(&app).await;

    let response = app
        .oneshot(stream_request(
            &format!("/playback/tracks/{track_id}/stream"),
            None,
        ))
        .await
        .unwrap();

    assert_eq!(response.status(), StatusCode::OK);
    assert_eq!(
        response.headers()[header::CONTENT_LENGTH],
        expected.len().to_string()
    );
    assert_eq!(
        to_bytes(response.into_body(), expected.len())
            .await
            .unwrap(),
        expected
    );
}

#[sqlx::test(migrator = "whio::db::MIGRATOR")]
async fn stream_returns_partial_bytes_for_large_media(pool: PgPool) {
    const TEST_CHUNK_SIZE: u64 = 1024 * 1024;

    let bytes = (0..TEST_CHUNK_SIZE * 2 + 17)
        .map(|index| (index % 251) as u8)
        .collect::<Vec<_>>();
    let start = TEST_CHUNK_SIZE - 5;
    let end = TEST_CHUNK_SIZE + 10;
    let expected = bytes[start as usize..=end as usize].to_vec();
    let (app, _) = app_with_media_bytes(pool.clone(), bytes.clone()).await;
    let track_id = searched_track_id(&app).await;

    let response = app
        .oneshot(stream_request(
            &format!("/playback/tracks/{track_id}/stream"),
            Some(&format!("bytes={start}-{end}")),
        ))
        .await
        .unwrap();

    assert_eq!(response.status(), StatusCode::PARTIAL_CONTENT);
    assert_eq!(
        response.headers()[header::CONTENT_LENGTH],
        expected.len().to_string()
    );
    assert_eq!(
        response.headers()[header::CONTENT_RANGE],
        format!("bytes {start}-{end}/{}", bytes.len())
    );
    assert_eq!(
        to_bytes(response.into_body(), expected.len())
            .await
            .unwrap(),
        expected
    );
}

#[sqlx::test(migrator = "whio::db::MIGRATOR")]
async fn stream_rejects_unsatisfiable_ranges(pool: PgPool) {
    let (app, _) = app(pool.clone()).await;
    let track_id = searched_track_id(&app).await;

    let response = app
        .oneshot(stream_request(
            &format!("/playback/tracks/{track_id}/stream"),
            Some("bytes=10-"),
        ))
        .await
        .unwrap();

    assert_eq!(response.status(), StatusCode::RANGE_NOT_SATISFIABLE);
    assert_eq!(response.headers()[header::CONTENT_RANGE], "bytes */10");
    assert_eq!(
        response_body(response).await,
        json!({
            "code": "range_not_satisfiable",
            "message": "The requested range is not satisfiable",
            "request_id": support::TEST_REQUEST_ID
        })
    );
}

#[sqlx::test(migrator = "whio::db::MIGRATOR")]
async fn provider_song_sentinel_does_not_replace_delivered_media_type(pool: PgPool) {
    for content_type in ["audio/webm", "audio/mp4"] {
        let (app, resolver) =
            app_with_upstream_media(pool.clone(), b"controlled media".to_vec(), content_type).await;
        let track_id = searched_track_id(&app).await;
        let detail_uri =
            format!("/compat/subsonic/rest/getSong.view{NATIVE_AUTH_QUERY}&id={track_id}");
        let response = app
            .clone()
            .oneshot(
                Request::builder()
                    .uri(&detail_uri)
                    .body(Body::empty())
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(response.status(), StatusCode::OK);
        assert_eq!(
            response.headers()[header::ACCESS_CONTROL_EXPOSE_HEADERS],
            "x-total-count"
        );
        let detail = response_body(response).await;
        let song = &detail["subsonic-response"]["song"];
        // youtube music is always served as faststart aac m4a, so an unplayed
        // track reports that format rather than the provider's own sentinel.
        assert_eq!(song["contentType"], "audio/mp4");
        assert_eq!(song["suffix"], "m4a");
        assert_eq!(song["bitRate"], 128);
        for field in ["size", "samplingRate", "bitDepth", "channelCount"] {
            assert!(song.get(field).is_none(), "unexpected {field}");
        }
        assert!(resolver.resolved_source.lock().is_none());
        let response = app
            .clone()
            .oneshot(
                Request::builder()
                    .uri(format!(
                        "/compat/subsonic/rest/stream.view{NATIVE_AUTH_QUERY}&id={track_id}"
                    ))
                    .body(Body::empty())
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(response.status(), StatusCode::OK);
        assert_eq!(response.headers()[header::CONTENT_TYPE], content_type);
        assert_eq!(
            to_bytes(response.into_body(), 1024).await.unwrap(),
            "controlled media"
        );
        assert!(resolver.resolved_source.lock().is_some());
        let response = app
            .oneshot(
                Request::builder()
                    .uri(&detail_uri)
                    .body(Body::empty())
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(
            response_body(response).await["subsonic-response"]["song"]["contentType"],
            "audio/mp4"
        );
    }
}

fn subsonic_stream_request(track_id: &str, client: &str, parameters: &str) -> Request<Body> {
    Request::builder()
            .uri(format!(
                "/compat/subsonic/rest/stream.view?u=test-user&v=1.16.1&c={client}&p={}&id={track_id}{parameters}",
                support::credentials::TEST_PASSWORD
            ))
            .header("x-request-id", support::TEST_REQUEST_ID)
            .body(Body::empty())
            .unwrap()
}

#[sqlx::test(migrator = "whio::db::MIGRATOR")]
async fn client_format_rules_decide_the_streamed_representation(pool: PgPool) {
    let bytes = std::fs::read(
        std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../../crates/whio/tests/fixtures/library/lossless.flac"),
    )
    .unwrap();
    let app = app_with_conversion(pool.clone(), bytes.clone(), "Arpeggi=aac").await;
    let track_id = searched_track_id(&app).await;

    let converted = app
        .clone()
        .oneshot(subsonic_stream_request(&track_id, "Arpeggi", ""))
        .await
        .unwrap();
    assert_eq!(converted.status(), StatusCode::OK);
    assert_eq!(converted.headers()[header::CONTENT_TYPE], "audio/aac");
    let converted = to_bytes(converted.into_body(), 1024 * 1024).await.unwrap();
    assert_eq!(converted[0], 0xFF);
    assert_eq!(converted[1] & 0xF0, 0xF0);

    let original = app
        .clone()
        .oneshot(subsonic_stream_request(&track_id, "Feishin", ""))
        .await
        .unwrap();
    assert_eq!(original.status(), StatusCode::OK);
    assert_eq!(original.headers()[header::CONTENT_TYPE], "audio/flac");
    assert_eq!(
        to_bytes(original.into_body(), 1024 * 1024)
            .await
            .unwrap()
            .len(),
        bytes.len()
    );

    let raw = app
        .oneshot(subsonic_stream_request(&track_id, "Arpeggi", "&format=raw"))
        .await
        .unwrap();
    assert_eq!(raw.status(), StatusCode::OK);
    assert_eq!(raw.headers()[header::CONTENT_TYPE], "audio/flac");
}

#[sqlx::test(migrator = "whio::db::MIGRATOR")]
async fn open_subsonic_transcode_decision_and_stream_negotiate_fmp4_aac(pool: PgPool) {
    let bytes = std::fs::read(
        std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../../crates/whio/tests/fixtures/library/lossless.flac"),
    )
    .unwrap();
    let app = app_with_conversion(pool, bytes, "").await;
    let track_id = searched_track_id(&app).await;

    let extensions_resp = app
        .clone()
        .oneshot(
            Request::builder()
                .uri(format!(
                    "/compat/subsonic/rest/getOpenSubsonicExtensions.view{NATIVE_AUTH_QUERY}"
                ))
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(extensions_resp.status(), StatusCode::OK);
    let extensions_json = response_body(extensions_resp).await;
    let ext_names: Vec<&str> = extensions_json["subsonic-response"]["openSubsonicExtensions"]
        .as_array()
        .unwrap()
        .iter()
        .filter_map(|e| e["name"].as_str())
        .collect();
    assert!(ext_names.contains(&"transcodeOffset"));
    assert!(ext_names.contains(&"transcoding"));

    let client_info = json!({
        "name": "Arpeggi",
        "platform": "iOS",
        "maxTranscodingAudioBitrate": 256000,
        "directPlayProfiles": [
            {
                "containers": ["mp4", "m4a", "mp3"],
                "audioCodecs": ["aac", "mp3"],
                "protocols": ["http"]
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

    let decision_resp = app
        .clone()
        .oneshot(
            Request::builder()
                .method("POST")
                .uri(format!(
                    "/compat/subsonic/rest/getTranscodeDecision.view{NATIVE_AUTH_QUERY}&mediaId={track_id}&mediaType=song"
                ))
                .header(header::CONTENT_TYPE, "application/json")
                .header("x-request-id", support::TEST_REQUEST_ID)
                .body(Body::from(client_info.to_string()))
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(decision_resp.status(), StatusCode::OK);
    let decision_json = response_body(decision_resp).await;
    let decision = &decision_json["subsonic-response"]["transcodeDecision"];
    assert_eq!(decision["canDirectPlay"], false);
    assert_eq!(decision["canTranscode"], true);
    assert_eq!(decision["transcodeStream"]["container"], "mp4");
    assert_eq!(decision["transcodeStream"]["codec"], "aac");
    assert_eq!(decision["transcodeStream"]["audioBitrate"], 256000);
    let transcode_params = decision["transcodeParams"].as_str().unwrap().to_owned();

    let stream_resp = app
        .clone()
        .oneshot(
            Request::builder()
                .method("GET")
                .uri(format!(
                    "/compat/subsonic/rest/getTranscodeStream.view{NATIVE_AUTH_QUERY}&mediaId={track_id}&mediaType=song&transcodeParams={transcode_params}"
                ))
                .header("x-request-id", support::TEST_REQUEST_ID)
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(stream_resp.status(), StatusCode::OK);
    assert_eq!(stream_resp.headers()[header::CONTENT_TYPE], "audio/mp4");
    let streamed_bytes = to_bytes(stream_resp.into_body(), 1024 * 1024)
        .await
        .unwrap();
    assert!(!streamed_bytes.is_empty());

    let tampered_resp = app
        .oneshot(
            Request::builder()
                .method("GET")
                .uri(format!(
                    "/compat/subsonic/rest/getTranscodeStream.view{NATIVE_AUTH_QUERY}&mediaId={track_id}&mediaType=song&transcodeParams=tampered.token"
                ))
                .header("x-request-id", support::TEST_REQUEST_ID)
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(tampered_resp.status(), StatusCode::BAD_REQUEST);
    let tampered_json = response_body(tampered_resp).await;
    assert_eq!(tampered_json["subsonic-response"]["status"], "failed");
}

#[sqlx::test(migrator = "whio::db::MIGRATOR")]
async fn open_subsonic_hls_decision_serves_vod_playlist_and_fmp4_segments(pool: PgPool) {
    let bytes = std::fs::read(
        std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../../crates/whio/tests/fixtures/library/lossless.flac"),
    )
    .unwrap();
    let app = app_with_conversion(pool, bytes, "").await;
    let track_id = searched_track_id(&app).await;

    let client_info = json!({
        "name": "Arpeggi",
        "platform": "iOS",
        "maxTranscodingAudioBitrate": 256000,
        "directPlayProfiles": [
            {
                "containers": ["mp4", "m4a", "mp3"],
                "audioCodecs": ["aac", "mp3"],
                "protocols": ["http"]
            }
        ],
        "transcodingProfiles": [
            {
                "container": "mp4",
                "audioCodec": "aac",
                "protocol": "hls",
                "maxAudioChannels": 2
            }
        ]
    });

    let decision_resp = app
        .clone()
        .oneshot(
            Request::builder()
                .method("POST")
                .uri(format!(
                    "/compat/subsonic/rest/getTranscodeDecision.view{NATIVE_AUTH_QUERY}&mediaId={track_id}&mediaType=song"
                ))
                .header(header::CONTENT_TYPE, "application/json")
                .header("x-request-id", support::TEST_REQUEST_ID)
                .body(Body::from(client_info.to_string()))
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(decision_resp.status(), StatusCode::OK);
    let decision_json = response_body(decision_resp).await;
    let decision = &decision_json["subsonic-response"]["transcodeDecision"];
    assert_eq!(decision["canTranscode"], true);
    assert_eq!(decision["transcodeStream"]["protocol"], "hls");
    let transcode_params = decision["transcodeParams"].as_str().unwrap().to_owned();

    let base_uri = format!(
        "/compat/subsonic/rest/getTranscodeStream.view{NATIVE_AUTH_QUERY}&mediaId={track_id}&mediaType=song&transcodeParams={transcode_params}"
    );
    let playlist_resp = app
        .clone()
        .oneshot(
            Request::builder()
                .method("GET")
                .uri(&base_uri)
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(playlist_resp.status(), StatusCode::OK);
    assert_eq!(
        playlist_resp.headers()[header::CONTENT_TYPE],
        "application/vnd.apple.mpegurl"
    );
    let playlist = String::from_utf8(
        to_bytes(playlist_resp.into_body(), 1024 * 1024)
            .await
            .unwrap()
            .to_vec(),
    )
    .unwrap();
    assert!(playlist.contains("#EXT-X-PLAYLIST-TYPE:VOD"));
    assert!(playlist.contains("getTranscodeStream/init.mp4"));
    assert!(playlist.contains("getTranscodeStream/0.m4s"));
    assert!(playlist.contains("#EXTINF:"));

    let init_uri = format!(
        "/compat/subsonic/rest/getTranscodeStream/init.mp4{NATIVE_AUTH_QUERY}&mediaId={track_id}&mediaType=song&transcodeParams={transcode_params}"
    );
    let init_resp = app
        .clone()
        .oneshot(
            Request::builder()
                .method("GET")
                .uri(&init_uri)
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(init_resp.status(), StatusCode::OK);
    assert_eq!(init_resp.headers()[header::CONTENT_TYPE], "audio/mp4");
    let init_bytes = to_bytes(init_resp.into_body(), 1024 * 1024).await.unwrap();
    assert!(init_bytes.windows(4).any(|w| w == b"moov"));

    let seg_uri = format!(
        "/compat/subsonic/rest/getTranscodeStream/0.m4s{NATIVE_AUTH_QUERY}&mediaId={track_id}&mediaType=song&transcodeParams={transcode_params}"
    );
    let seg_resp = app
        .oneshot(
            Request::builder()
                .method("GET")
                .uri(&seg_uri)
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(seg_resp.status(), StatusCode::OK);
    assert_eq!(seg_resp.headers()[header::CONTENT_TYPE], "audio/mp4");
    let seg_bytes = to_bytes(seg_resp.into_body(), 1024 * 1024).await.unwrap();
    assert!(seg_bytes.windows(4).any(|w| w == b"mdat"));
}

fn assert_faststart_non_fragmented_mp4(bytes: &[u8]) {
    let mut offset = 0usize;
    let mut boxes = Vec::new();
    while offset + 8 <= bytes.len() {
        let size32 = u32::from_be_bytes(bytes[offset..offset + 4].try_into().unwrap()) as u64;
        let fourcc = std::str::from_utf8(&bytes[offset + 4..offset + 8])
            .unwrap_or("????")
            .to_owned();
        let size = if size32 == 1 && offset + 16 <= bytes.len() {
            u64::from_be_bytes(bytes[offset + 8..offset + 16].try_into().unwrap()) as usize
        } else if size32 == 0 {
            bytes.len() - offset
        } else {
            size32 as usize
        };
        assert!(size >= 8, "invalid mp4 box size {size} at {offset}");
        boxes.push(fourcc);
        offset = offset.saturating_add(size);
    }
    assert_eq!(offset, bytes.len(), "truncated mp4 boxes: {boxes:?}");
    let moov = boxes.iter().position(|b| b == "moov");
    let mdat = boxes.iter().position(|b| b == "mdat");
    assert!(moov.is_some(), "missing moov box: {boxes:?}");
    assert!(mdat.is_some(), "missing mdat box: {boxes:?}");
    assert!(
        moov.unwrap() < mdat.unwrap(),
        "moov must precede mdat: {boxes:?}"
    );
    assert!(
        !boxes.iter().any(|b| b == "moof"),
        "unexpected moof fragment: {boxes:?}"
    );
}

#[sqlx::test(migrator = "whio::db::MIGRATOR")]
async fn youtube_dash_mp4_aac_remuxes_to_faststart_mp4_and_reuses_cache_across_ranges(
    pool: PgPool,
) {
    let bytes = std::fs::read(
        std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../../crates/whio/tests/fixtures/library/aac.m4a"),
    )
    .unwrap();
    let media = PlayableMedia::new(
        PlaybackUrl::new("https://media.example.test/dash-aac".to_owned()).unwrap(),
        HashMap::from([("User-Agent".to_owned(), "whio-test".to_owned())]),
        None,
        MediaMetadata::new(
            Some("audio/mp4".to_owned()),
            Some(bytes.len() as u64),
            Some("mp4a.40.2".to_owned()),
            Some(129.5),
            Some(1_000),
        )
        .unwrap(),
    );
    let source = source();
    let provider = Arc::new(StubProvider {
        candidate: candidate(source),
        playback: Mutex::new(Some(media)),
        reusable: true,
        resolved_source: Mutex::new(None),
        resolve_calls: AtomicUsize::new(0),
    });
    let ports = StorePorts::new(pool.clone());
    let (search, library) =
        ports.catalogue_service(vec![provider.clone() as Arc<dyn CatalogueProvider>]);
    let converter = Arc::new(FfmpegConverter::probe(std::path::PathBuf::from("ffmpeg"), 2).await);
    let delivery = StreamDelivery::new(
        Arc::new(StubMediaFetcher {
            bytes: bytes.clone(),
            content_type: "audio/mp4",
        }),
        std::env::temp_dir(),
        DEFAULT_MAX_SESSIONS,
    )
    .with_converter(converter)
    .with_client_formats(ClientFormats::parse("Arpeggi=aac").unwrap());
    let playback = Arc::new(StreamingService::new(
        ports.source_queries(),
        vec![provider.clone() as Arc<dyn PlaybackProvider>],
        Arc::new(delivery),
    ));
    let app = router(
        support::credentials::seeded_access(pool.clone()).await.0,
        search,
        library,
        playback,
    );
    let track_id = searched_track_id(&app).await;

    let mut probe_req = subsonic_stream_request(&track_id, "NaviBeat", "");
    probe_req
        .headers_mut()
        .insert(header::RANGE, "bytes=0-1".parse().unwrap());
    let probe_resp = app.clone().oneshot(probe_req).await.unwrap();
    assert_eq!(probe_resp.status(), StatusCode::PARTIAL_CONTENT);
    assert_eq!(probe_resp.headers()[header::CONTENT_TYPE], "audio/mp4");
    let content_range = probe_resp.headers()[header::CONTENT_RANGE]
        .to_str()
        .unwrap()
        .to_owned();
    let total_len: usize = content_range.split('/').nth(1).unwrap().parse().unwrap();
    let probe_bytes = to_bytes(probe_resp.into_body(), 1024 * 1024).await.unwrap();
    assert_eq!(probe_bytes.len(), 2);
    assert_eq!(provider.resolve_calls.load(Ordering::SeqCst), 1);

    let mut range_req = subsonic_stream_request(&track_id, "NaviBeat", "");
    range_req.headers_mut().insert(
        header::RANGE,
        format!("bytes=0-{}", total_len - 1).parse().unwrap(),
    );
    let range_resp = app.clone().oneshot(range_req).await.unwrap();
    assert_eq!(range_resp.status(), StatusCode::PARTIAL_CONTENT);
    assert_eq!(range_resp.headers()[header::CONTENT_TYPE], "audio/mp4");
    assert_eq!(
        range_resp.headers()[header::CONTENT_RANGE],
        format!("bytes 0-{}/{total_len}", total_len - 1)
    );
    let ranged_mp4 = to_bytes(range_resp.into_body(), 1024 * 1024).await.unwrap();
    assert_eq!(ranged_mp4.len(), total_len);
    assert_eq!(&ranged_mp4[..2], probe_bytes.as_ref());
    assert_faststart_non_fragmented_mp4(&ranged_mp4);
    assert_eq!(provider.resolve_calls.load(Ordering::SeqCst), 1);

    let full_resp = app
        .clone()
        .oneshot(subsonic_stream_request(&track_id, "NaviBeat", ""))
        .await
        .unwrap();
    assert_eq!(full_resp.status(), StatusCode::OK);
    assert_eq!(full_resp.headers()[header::CONTENT_TYPE], "audio/mp4");
    assert_eq!(
        full_resp.headers()[header::CONTENT_LENGTH],
        total_len.to_string()
    );
    let full_mp4 = to_bytes(full_resp.into_body(), 1024 * 1024).await.unwrap();
    assert_eq!(full_mp4.as_ref(), ranged_mp4.as_ref());
    assert_eq!(provider.resolve_calls.load(Ordering::SeqCst), 1);

    let raw_resp = app
        .clone()
        .oneshot(subsonic_stream_request(
            &track_id,
            "NaviBeat",
            "&format=raw",
        ))
        .await
        .unwrap();
    assert_eq!(raw_resp.status(), StatusCode::OK);
    assert_eq!(raw_resp.headers()[header::CONTENT_TYPE], "audio/mp4");
    let raw_mp4 = to_bytes(raw_resp.into_body(), 1024 * 1024).await.unwrap();
    assert_eq!(raw_mp4.as_ref(), ranged_mp4.as_ref());
    assert_eq!(provider.resolve_calls.load(Ordering::SeqCst), 1);

    let arpeggi_resp = app
        .oneshot(subsonic_stream_request(&track_id, "Arpeggi", ""))
        .await
        .unwrap();
    assert_eq!(arpeggi_resp.status(), StatusCode::OK);
    assert_eq!(arpeggi_resp.headers()[header::CONTENT_TYPE], "audio/aac");
    let adts = to_bytes(arpeggi_resp.into_body(), 1024 * 1024)
        .await
        .unwrap();
    assert_eq!(adts[0], 0xFF);
    assert_eq!(adts[1] & 0xF0, 0xF0);
    assert_eq!(provider.resolve_calls.load(Ordering::SeqCst), 1);
}

#[sqlx::test(migrator = "whio::db::MIGRATOR")]
async fn a_remuxed_youtube_track_is_replayed_from_the_disk_cache_without_resolving(pool: PgPool) {
    use whio::playback::cache::{MediaCache, PgPlaybackCacheStore};

    let bytes = std::fs::read(
        std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../../crates/whio/tests/fixtures/library/aac.m4a"),
    )
    .unwrap();
    let media = PlayableMedia::new(
        PlaybackUrl::new("https://media.example.test/dash-aac".to_owned()).unwrap(),
        HashMap::from([("User-Agent".to_owned(), "whio-test".to_owned())]),
        None,
        MediaMetadata::new(
            Some("audio/mp4".to_owned()),
            Some(bytes.len() as u64),
            Some("mp4a.40.2".to_owned()),
            Some(129.5),
            Some(1_000),
        )
        .unwrap(),
    );
    let cache_root = std::env::temp_dir().join(format!("whio-cache-it-{}", Uuid::now_v7()));
    std::fs::create_dir_all(&cache_root).unwrap();
    let cache = Arc::new(MediaCache::new(
        cache_root.clone(),
        Arc::new(PgPlaybackCacheStore::new(pool.clone())),
    ));
    let converter = Arc::new(FfmpegConverter::probe(std::path::PathBuf::from("ffmpeg"), 2).await);
    let ports = StorePorts::new(pool.clone());

    // each "process" gets its own provider, spool and delivery, as after a
    // restart; only the database and the cache directory are shared.
    let access = support::credentials::seeded_access(pool.clone()).await.0;
    let build = |provider: Arc<StubProvider>| {
        let (search, library) =
            ports.catalogue_service(vec![provider.clone() as Arc<dyn CatalogueProvider>]);
        let spool = std::env::temp_dir().join(format!("whio-spool-it-{}", Uuid::now_v7()));
        std::fs::create_dir_all(&spool).unwrap();
        let delivery = StreamDelivery::new(
            Arc::new(StubMediaFetcher {
                bytes: bytes.clone(),
                content_type: "audio/mp4",
            }),
            spool,
            DEFAULT_MAX_SESSIONS,
        )
        .with_converter(converter.clone())
        .with_media_cache(Arc::clone(&cache));
        let playback = Arc::new(
            StreamingService::new(
                ports.source_queries(),
                vec![provider as Arc<dyn PlaybackProvider>],
                Arc::new(delivery),
            )
            .with_media_cache(Arc::clone(&cache)),
        );
        router(access.clone(), search, library, playback)
    };
    let stub = |media: Option<PlayableMedia>| {
        Arc::new(StubProvider {
            candidate: candidate(source()),
            playback: Mutex::new(media),
            reusable: true,
            resolved_source: Mutex::new(None),
            resolve_calls: AtomicUsize::new(0),
        })
    };

    let first_provider = stub(Some(media));
    let first = build(first_provider.clone());
    let track_id = searched_track_id(&first).await;
    let first_resp = first
        .oneshot(subsonic_stream_request(&track_id, "NaviBeat", ""))
        .await
        .unwrap();
    assert_eq!(first_resp.status(), StatusCode::OK);
    let first_mp4 = to_bytes(first_resp.into_body(), 1024 * 1024).await.unwrap();
    assert_faststart_non_fragmented_mp4(&first_mp4);
    assert_eq!(first_provider.resolve_calls.load(Ordering::SeqCst), 1);

    let mut stored = false;
    for _ in 0..100 {
        let count: i64 = sqlx::query_scalar(
            "SELECT COUNT(*) FROM playback_cache_entries WHERE external_id = 'source-123'",
        )
        .fetch_one(&pool)
        .await
        .unwrap();
        if count == 1 {
            stored = true;
            break;
        }
        tokio::time::sleep(std::time::Duration::from_millis(50)).await;
    }
    assert!(stored, "the remux was never promoted into the cache");

    // the second provider has nothing to resolve: only the cache can answer.
    let second_provider = stub(None);
    let second = build(second_provider.clone());

    let full = second
        .clone()
        .oneshot(subsonic_stream_request(&track_id, "NaviBeat", ""))
        .await
        .unwrap();
    assert_eq!(full.status(), StatusCode::OK);
    assert_eq!(full.headers()[header::CONTENT_TYPE], "audio/mp4");
    let replayed = to_bytes(full.into_body(), 1024 * 1024).await.unwrap();
    assert_eq!(replayed.as_ref(), first_mp4.as_ref());

    let mut range_req = subsonic_stream_request(&track_id, "NaviBeat", "");
    range_req
        .headers_mut()
        .insert(header::RANGE, "bytes=10-19".parse().unwrap());
    let ranged = second.oneshot(range_req).await.unwrap();
    assert_eq!(ranged.status(), StatusCode::PARTIAL_CONTENT);
    assert_eq!(
        ranged.headers()[header::CONTENT_RANGE],
        format!("bytes 10-19/{}", first_mp4.len())
    );
    let slice = to_bytes(ranged.into_body(), 1024).await.unwrap();
    assert_eq!(slice.as_ref(), &first_mp4[10..20]);

    assert_eq!(second_provider.resolve_calls.load(Ordering::SeqCst), 0);
    let _ = std::fs::remove_dir_all(cache_root);
}
