use sqlx::PgPool;
use std::path::PathBuf;
use std::sync::Arc;
use whio::library::test_support::PostgresTrackRepository;

use crate::support;

use axum::{
    body::Body,
    http::{Request, StatusCode, header},
};
use base64::Engine;
use base64::engine::general_purpose::STANDARD_NO_PAD;
use tower::ServiceExt;
use uuid::Uuid;

use support::credentials::{MemoryCredentialStore, TEST_PASSWORD};
use support::{NATIVE_AUTH_QUERY, StorePorts, router_with_artwork};
use whio::auth::users::{
    domain::{User, UserId, UserRole},
    secrets::CredentialKey,
};
use whio::library::{
    artwork::ArtworkService,
    domain::{ArtworkRef, ProviderId, SourceIdentity, SourceScope, TrackMetadata},
};

fn credential_key() -> CredentialKey {
    CredentialKey::from_base64(&STANDARD_NO_PAD.encode([11u8; 32])).expect("valid test key")
}

fn credentials() -> (whio::auth::Access, Uuid, CredentialKey) {
    let key = credential_key();
    let store = Arc::new(MemoryCredentialStore::new());
    let user_id = UserId::from_uuid(Uuid::now_v7());
    let user_uuid = user_id.as_uuid();
    store.insert_user(User {
        id: user_id,
        username: "test-user".to_owned(),
        display_name: "Integration Test".to_owned(),
        role: UserRole::Member,
    });
    store.insert_app_password(&key, TEST_PASSWORD, user_id);

    (
        support::credentials::memory_access(
            store,
            key.clone(),
            whio::auth::users::LoginThrottleConfig::default(),
        ),
        user_uuid,
        key,
    )
}

fn metadata() -> TrackMetadata {
    TrackMetadata::from_names("Song".to_owned(), vec!["Artist".to_owned()], Some(1_000)).unwrap()
}

async fn image_server(bytes: &'static [u8]) -> String {
    use axum::{Router, routing::get};

    let app = Router::new().route(
        "/cover.jpg",
        get(move || async move { ([(header::CONTENT_TYPE, "image/jpeg")], bytes) }),
    );
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let address = listener.local_addr().unwrap();
    tokio::spawn(async move { axum::serve(listener, app).await });
    format!("http://{address}")
}

async fn public_app(pool: PgPool, url: &str) -> (axum::Router, String) {
    use whio::library::test_support::{CatalogueWrite, SourceLookup};

    let (credential, _user, _key) = credentials();
    let repository = Arc::new(PostgresTrackRepository::new(pool.clone()));

    let source = SourceIdentity::new(
        ProviderId::new("youtube_music".to_owned()).unwrap(),
        SourceScope::Global,
        "vid-1".to_owned(),
    )
    .unwrap();
    let track = repository
        .get_or_create(source.clone(), metadata())
        .await
        .unwrap();
    repository
        .set_source_artwork(&source, &ArtworkRef::url(url.to_owned()).unwrap())
        .await
        .unwrap();

    let ports = StorePorts { store: repository };
    let (search, library) = ports.bare_catalogue();
    let artwork = Arc::new(ArtworkService::new(
        ports.library(),
        ports.sources(),
        whio::library::artwork::default_host_suffixes(),
    ));
    let playback = ports.streaming(Vec::new());

    (
        router_with_artwork(credential, search, library, playback, artwork),
        track.id().to_string(),
    )
}

fn artwork_request(track_id: &str) -> Request<Body> {
    Request::builder()
        .method("GET")
        .uri(format!(
            "/playback/tracks/{track_id}/artwork{NATIVE_AUTH_QUERY}"
        ))
        .header("x-request-id", support::TEST_REQUEST_ID)
        .body(Body::empty())
        .unwrap()
}

#[sqlx::test(migrator = "whio::db::MIGRATOR")]
async fn unknown_and_malformed_track_ids_do_not_serve_artwork(pool: PgPool) {
    let base = image_server(b"cover-bytes").await;
    let (app, _track_id) = public_app(pool.clone(), &format!("{base}/cover.jpg")).await;

    let response = app
        .clone()
        .oneshot(artwork_request(&Uuid::now_v7().to_string()))
        .await
        .unwrap();
    assert_eq!(response.status(), StatusCode::NOT_FOUND);

    let response = app
        .oneshot(artwork_request("not-a-track-id"))
        .await
        .unwrap();
    assert_eq!(response.status(), StatusCode::BAD_REQUEST);
}

#[sqlx::test(migrator = "whio::db::MIGRATOR")]
async fn public_artwork_outside_the_allowed_hosts_is_not_fetched(pool: PgPool) {
    let base = image_server(b"cover-bytes").await;
    let (app, track_id) = public_app(pool.clone(), &format!("{base}/cover.jpg")).await;

    let response = app.oneshot(artwork_request(&track_id)).await.unwrap();

    // the local http host is not an allowed https suffix, and the request never
    // reaches the image server
    assert_eq!(response.status(), StatusCode::NOT_FOUND);
}

async fn pictured_app(pool: PgPool) -> (axum::Router, String, String, String) {
    use whio::library::domain::{AlbumMetadata, AlbumTrack, ArtistCredit};
    use whio::library::test_support::{CatalogueWrite, SourceFileFacts};

    let (credential, _user, _key) = credentials();
    let root = std::env::temp_dir().join(format!("whio-http-art-{}", Uuid::now_v7()));
    std::fs::create_dir_all(&root).unwrap();
    let file = support::pictured_flac(&root);

    let repository = Arc::new(PostgresTrackRepository::new(pool.clone()));
    let source = SourceIdentity::new(
        ProviderId::new("local".to_owned()).unwrap(),
        SourceScope::Named(root.display().to_string()),
        "recording-1".to_owned(),
    )
    .unwrap();
    let track = repository
        .get_or_create(source.clone(), metadata())
        .await
        .unwrap();
    repository
        .set_source_file_facts(
            &source,
            &SourceFileFacts {
                path: Some("a.flac".to_owned()),
                size_bytes: std::fs::metadata(&file).unwrap().len(),
                modified_at: None,
                missing_at: None,
                content_type: None,
                suffix: Some("flac".to_owned()),
                container: None,
                codec: None,
                bitrate_kbps: None,
                sample_rate_hz: None,
                bit_depth: None,
                channels: None,
                facts_version: 0,
                acoustid_fingerprint: None,
            },
        )
        .await
        .unwrap();
    let artist = repository
        .resolve_or_create_artist(&ArtistCredit::new("Artist".to_owned(), None).unwrap())
        .await
        .unwrap();
    let album = repository
        .resolve_or_create_album(
            &AlbumMetadata::new("Album".to_owned())
                .unwrap()
                .with_album_artist(ArtistCredit::new("Artist".to_owned(), None).unwrap()),
        )
        .await
        .unwrap();
    repository
        .set_album_track(
            album.id(),
            track.id(),
            &AlbumTrack::new(Some(1), Some(1), 0).unwrap(),
        )
        .await
        .unwrap();

    let ports = StorePorts { store: repository };
    let (search, library) = ports.bare_catalogue();
    let artwork = Arc::new(ArtworkService::new(
        ports.library(),
        ports.sources(),
        whio::library::artwork::default_host_suffixes(),
    ));
    let playback = ports.streaming(Vec::new());

    (
        router_with_artwork(credential, search, library, playback, artwork),
        format!("al-{}", album.id()),
        format!("ar-{}", artist.id()),
        track.id().to_string(),
    )
}

async fn album_borrowing_app(
    pool: PgPool,
    with_picture: bool,
) -> (axum::Router, String, String, PathBuf) {
    use whio::library::domain::{AlbumId, AlbumTrack, TrackId};
    use whio::library::test_support::{CatalogueWrite, SourceLookup};

    let (app, album_id, _, pictured_id) = pictured_app(pool.clone()).await;
    let repository = PostgresTrackRepository::new(pool);
    let sources = repository
        .find_sources(&pictured_id.parse::<TrackId>().unwrap())
        .await
        .unwrap();
    let SourceScope::Named(root) = sources[0].source_scope() else {
        panic!("expected a local album member");
    };
    let root = PathBuf::from(root);
    if !with_picture {
        std::fs::copy(
            PathBuf::from(env!("CARGO_MANIFEST_DIR"))
                .join("../../crates/library/tests/fixtures/tagged.flac"),
            root.join("a.flac"),
        )
        .unwrap();
    }
    let source = SourceIdentity::new(
        ProviderId::new("youtube_music".to_owned()).unwrap(),
        SourceScope::Global,
        "bare-track".to_owned(),
    )
    .unwrap();
    let track = repository.get_or_create(source, metadata()).await.unwrap();
    repository
        .set_album_track(
            &album_id
                .strip_prefix("al-")
                .unwrap()
                .parse::<AlbumId>()
                .unwrap(),
            track.id(),
            &AlbumTrack::unplaced(),
        )
        .await
        .unwrap();

    (app, track.id().to_string(), album_id, root)
}

#[sqlx::test(migrator = "whio::db::MIGRATOR")]
async fn a_track_borrows_album_art_through_native_and_subsonic(pool: PgPool) {
    let (app, track_id, album_id, root) = album_borrowing_app(pool, true).await;
    let album = app
        .clone()
        .oneshot(subsonic_cover_art_request(&album_id))
        .await
        .unwrap();
    assert_eq!(album.status(), StatusCode::OK);
    let expected_type = album.headers()[header::CONTENT_TYPE].clone();
    let expected_etag = album.headers()[header::ETAG].clone();
    let expected_bytes = axum::body::to_bytes(album.into_body(), usize::MAX)
        .await
        .unwrap();

    for request in [
        artwork_request(&track_id),
        subsonic_cover_art_request(&track_id),
    ] {
        let response = app.clone().oneshot(request).await.unwrap();
        assert_eq!(response.status(), StatusCode::OK);
        assert_eq!(response.headers()[header::CONTENT_TYPE], expected_type);
        assert_eq!(response.headers()[header::ETAG], expected_etag);
        let bytes = axum::body::to_bytes(response.into_body(), usize::MAX)
            .await
            .unwrap();
        assert_eq!(bytes, expected_bytes);
    }

    std::fs::remove_dir_all(root).unwrap();
}

#[sqlx::test(migrator = "whio::db::MIGRATOR")]
async fn a_track_without_own_or_album_art_is_404_through_native_and_subsonic(pool: PgPool) {
    let (app, track_id, _, root) = album_borrowing_app(pool, false).await;

    for request in [
        artwork_request(&track_id),
        subsonic_cover_art_request(&track_id),
    ] {
        let response = app.clone().oneshot(request).await.unwrap();
        assert_eq!(response.status(), StatusCode::NOT_FOUND);
    }

    std::fs::remove_dir_all(root).unwrap();
}

fn subsonic_cover_art_request(id: &str) -> Request<Body> {
    Request::builder()
        .method("GET")
        .uri(format!(
            "/rest/getCoverArt.view?u=test-user&v=1.16.1&c=test&p={TEST_PASSWORD}&id={id}"
        ))
        .header("x-request-id", support::TEST_REQUEST_ID)
        .body(Body::empty())
        .unwrap()
}

#[sqlx::test(migrator = "whio::db::MIGRATOR")]
async fn album_and_artist_ids_serve_embedded_art_with_validators(pool: PgPool) {
    let (app, album_id, artist_id, track_id) = pictured_app(pool.clone()).await;

    for id in [&album_id, &artist_id, &track_id] {
        let response = app
            .clone()
            .oneshot(subsonic_cover_art_request(id))
            .await
            .unwrap();
        assert_eq!(response.status(), StatusCode::OK, "id: {id}");
        assert_eq!(
            response.headers().get(header::CONTENT_TYPE).unwrap(),
            "image/jpeg"
        );
        let etag = response
            .headers()
            .get(header::ETAG)
            .expect("etag")
            .to_str()
            .unwrap()
            .to_owned();
        assert_eq!(
            response.headers().get(header::CACHE_CONTROL).unwrap(),
            "public, max-age=86400"
        );

        let response = app
            .clone()
            .oneshot(
                Request::builder()
                    .method("GET")
                    .uri(format!(
                        "/rest/getCoverArt.view?u=test-user&v=1.16.1&c=test&p={TEST_PASSWORD}&id={id}"
                    ))
                    .header("x-request-id", support::TEST_REQUEST_ID)
                    .header(header::IF_NONE_MATCH, etag)
                    .body(Body::empty())
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(response.status(), StatusCode::NOT_MODIFIED, "id: {id}");
    }
}

#[sqlx::test(migrator = "whio::db::MIGRATOR")]
async fn unknown_albums_and_malformed_ids_do_not_serve_artwork(pool: PgPool) {
    let (app, _, _, _) = pictured_app(pool.clone()).await;

    let response = app
        .clone()
        .oneshot(subsonic_cover_art_request(&format!(
            "al-{}",
            Uuid::now_v7()
        )))
        .await
        .unwrap();
    assert_eq!(response.status(), StatusCode::NOT_FOUND);

    let response = app
        .oneshot(subsonic_cover_art_request("al-not-a-uuid"))
        .await
        .unwrap();
    assert_eq!(response.status(), StatusCode::BAD_REQUEST);
}

#[sqlx::test(migrator = "whio::db::MIGRATOR")]
async fn provider_only_album_prefers_its_own_stored_cover_and_ytm_artist_falls_back_to_album_cover(
    pool: PgPool,
) {
    use whio::library::domain::{AlbumMetadata, AlbumTrack, ArtistCredit};
    use whio::library::test_support::{CatalogueWrite, SourceLookup};

    let (app, owned_album_id, _artist_art_id, track_id) = pictured_app(pool.clone()).await;
    let repository = Arc::new(PostgresTrackRepository::new(pool));
    let track = track_id.parse().unwrap();

    // A YTM-only single sharing the local pictured track must prefer its own stored_for_album
    // artwork over the local track's embedded cover art.
    let ytm_single_source = SourceIdentity::new(
        ProviderId::new("youtube_music".to_owned()).unwrap(),
        SourceScope::Global,
        "MPREb_single_with_art".to_owned(),
    )
    .unwrap();
    let ytm_single = repository
        .resolve_or_create_album(
            &AlbumMetadata::new("Pool House".to_owned())
                .unwrap()
                .with_album_artist(ArtistCredit::new("Artist".to_owned(), None).unwrap())
                .with_provider(Some(ytm_single_source.clone())),
        )
        .await
        .unwrap();
    repository
        .add_album_track(ytm_single.id(), &track, &AlbumTrack::unplaced())
        .await
        .unwrap();
    repository
        .set_album_source_artwork(
            &ytm_single_source,
            &ArtworkRef::url("https://blocked.example/single-art.jpg".to_owned()).unwrap(),
        )
        .await
        .unwrap();

    // Owned local album still serves embedded cover art (200 OK).
    let owned_res = app
        .clone()
        .oneshot(subsonic_cover_art_request(&owned_album_id))
        .await
        .unwrap();
    assert_eq!(owned_res.status(), StatusCode::OK);

    // Provider-only album resolved stored_for_album first (unallowed host -> 404, NOT embedded FLAC).
    let provider_res = app
        .clone()
        .oneshot(subsonic_cover_art_request(&format!(
            "al-{}",
            ytm_single.id()
        )))
        .await
        .unwrap();
    assert_eq!(provider_res.status(), StatusCode::NOT_FOUND);

    // An unexpanded YTM-only artist whose album has stored_for_album resolves through album fallback
    // (attempting to fetch the album's stored HTTPS URL on an allowed loopback host -> 500 fetch error
    // on closed port rather than 404 Missing from empty track entries).
    let closed_listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let closed_port = closed_listener.local_addr().unwrap().port();
    drop(closed_listener);

    let ytm_artist_credit = ArtistCredit::new("YTM Only Artist".to_owned(), None).unwrap();
    let ytm_artist = repository
        .resolve_or_create_artist(&ytm_artist_credit)
        .await
        .unwrap();
    let ytm_album_src = SourceIdentity::new(
        ProviderId::new("youtube_music".to_owned()).unwrap(),
        SourceScope::Global,
        "MPREb_artist_fallback".to_owned(),
    )
    .unwrap();
    let _ytm_album = repository
        .resolve_or_create_album(
            &AlbumMetadata::new("Unexpanded Album".to_owned())
                .unwrap()
                .with_album_artist(ytm_artist_credit)
                .with_provider(Some(ytm_album_src.clone())),
        )
        .await
        .unwrap();
    repository
        .set_album_source_artwork(
            &ytm_album_src,
            &ArtworkRef::url(format!("https://localhost:{closed_port}/artist-album.jpg")).unwrap(),
        )
        .await
        .unwrap();

    let (credential_2, _, _) = credentials();
    let ports = StorePorts { store: repository };
    let (search_2, library_2) = ports.bare_catalogue();
    let artwork_2 = Arc::new(ArtworkService::new(
        ports.library(),
        ports.sources(),
        vec!["localhost".to_owned()],
    ));
    let app_2 = router_with_artwork(
        credential_2,
        search_2,
        library_2,
        ports.streaming(Vec::new()),
        artwork_2,
    );

    let artist_res = app_2
        .oneshot(subsonic_cover_art_request(&format!(
            "ar-{}",
            ytm_artist.id()
        )))
        .await
        .unwrap();
    assert_eq!(artist_res.status(), StatusCode::INTERNAL_SERVER_ERROR);
}
