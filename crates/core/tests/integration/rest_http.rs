use sqlx::PgPool;
use std::{collections::HashSet, path::PathBuf, sync::Arc};

use crate::support;

use support::{
    StorePorts, credential_service_with_known_api_key, credential_service_with_known_app_password,
    router,
};

use axum::{
    body::{Body, to_bytes},
    http::{Request, StatusCode},
};
use md5::{Digest, Md5};
use serde_json::{Value, json};
use tower::ServiceExt;
use whio_core::{
    app::AppState,
    features::{
        auth::users::secrets::generate_app_secret,
        music_library::{
            domain::{
                AlbumId, AlbumMetadata, AlbumTrack, ArtistCredit, ProviderId, SourceIdentity,
                SourceScope, TrackId, TrackMetadata,
            },
            library::{Library, LibraryId, LibraryRegistration, LibraryRegistry},
            test_support::{
                CatalogueWrite, LibraryStore, PostgresLibraryStore, PostgresTrackRepository,
                TrackRepositoryError,
            },
        },
        playback::PlaybackProvider,
    },
    integrations::ytm::playback::YtmPlayback,
};

fn app(pool: PgPool, credential: whio_core::features::auth::Access) -> axum::Router {
    let ports = StorePorts::new(pool.clone());
    let (search, library) = ports.bare_catalogue();
    let playback = ports.streaming(vec![
        Arc::new(YtmPlayback::disabled()) as Arc<dyn PlaybackProvider>
    ]);

    router(credential, search, library, playback)
}

async fn get(app: axum::Router, uri: &str) -> Value {
    let request = Request::builder()
        .method("GET")
        .uri(uri)
        .header("x-request-id", support::TEST_REQUEST_ID)
        .body(Body::empty())
        .unwrap();

    let response = app.oneshot(request).await.unwrap();
    assert_eq!(response.status(), StatusCode::OK);

    let body = to_bytes(response.into_body(), 8192).await.unwrap();
    serde_json::from_slice(&body).unwrap()
}

fn failure(code: u16) -> Value {
    json!({
        "subsonic-response": {
            "status": "failed",
            "version": "1.16.1",
            "type": "whio",
            "serverVersion": "0.1.0",
            "openSubsonic": true,
            "error": {
                "code": code,
                "message": match code {
                    0 => "Unsupported operation.",
                    10 => "Required parameter is missing.",
                    40 => "Wrong username or password.",
                    43 => "Multiple conflicting authentication mechanisms provided.",
                    _ => unreachable!("no fixture message for this code"),
                }
            }
        }
    })
}

#[sqlx::test(migrator = "whio_db::MIGRATOR")]
async fn ping_without_auth_params_reports_missing_parameter(pool: PgPool) {
    let response = get(
        app(pool.clone(), support::credential_service()),
        "/rest/ping.view?v=1.16.1&c=test-client",
    )
    .await;

    assert_eq!(response, failure(10));
}

#[sqlx::test(migrator = "whio_db::MIGRATOR")]
async fn ping_without_any_mechanism_reports_missing_parameter(pool: PgPool) {
    let response = get(
        app(pool.clone(), support::credential_service()),
        "/rest/ping.view?u=flynn&v=1.16.1&c=test-client",
    )
    .await;

    assert_eq!(response, failure(10));
}

#[sqlx::test(migrator = "whio_db::MIGRATOR")]
async fn ping_with_half_a_token_pair_reports_missing_parameter(pool: PgPool) {
    let response = get(
        app(pool.clone(), support::credential_service()),
        "/rest/ping.view?u=flynn&v=1.16.1&c=test-client&t=abc123",
    )
    .await;

    assert_eq!(response, failure(10));
}

#[sqlx::test(migrator = "whio_db::MIGRATOR")]
async fn ping_with_conflicting_mechanisms_reports_code_43(pool: PgPool) {
    let response = get(
        app(pool.clone(), support::credential_service()),
        "/rest/ping.view?u=flynn&v=1.16.1&c=test-client&p=whio_one&apiKey=whio_two",
    )
    .await;

    assert_eq!(response, failure(43));
}

#[sqlx::test(migrator = "whio_db::MIGRATOR")]
async fn ping_with_unknown_api_key_is_indistinguishable_from_wrong_password(pool: PgPool) {
    let (service, _known) = credential_service_with_known_api_key();
    let unknown = generate_app_secret();
    let response = get(
        app(pool.clone(), service),
        &format!("/rest/ping.view?u=flynn&v=1.16.1&c=test-client&apiKey={unknown}"),
    )
    .await;

    assert_eq!(response, failure(40));
}

#[sqlx::test(migrator = "whio_db::MIGRATOR")]
async fn ping_with_known_api_key_succeeds(pool: PgPool) {
    let (service, secret) = credential_service_with_known_api_key();
    let response = get(
        app(pool.clone(), service),
        &format!("/rest/ping.view?u=flynn&v=1.16.1&c=test-client&apiKey={secret}"),
    )
    .await;

    assert_eq!(
        response,
        json!({
            "subsonic-response": {
                "status": "ok",
                "version": "1.16.1",
                "type": "whio",
                "serverVersion": "0.1.0",
                "openSubsonic": true
            }
        })
    );
}

#[sqlx::test(migrator = "whio_db::MIGRATOR")]
async fn ping_accepts_salted_token_of_a_stored_app_password(pool: PgPool) {
    let (service, secret) = credential_service_with_known_app_password();
    let salt = "abcdef123456";

    let mut hasher = Md5::new();
    hasher.update(secret.as_bytes());
    hasher.update(salt.as_bytes());
    let token: String = hasher
        .finalize()
        .iter()
        .map(|byte| format!("{byte:02x}"))
        .collect();

    let response = get(
        app(pool.clone(), service),
        &format!("/rest/ping.view?u=flynn&v=1.16.1&c=test-client&t={token}&s={salt}"),
    )
    .await;

    assert_eq!(
        response["subsonic-response"]["status"],
        json!("ok"),
        "full response: {response}"
    );
}

#[sqlx::test(migrator = "whio_db::MIGRATOR")]
async fn ping_accepts_enc_prefixed_password(pool: PgPool) {
    let (service, secret) = credential_service_with_known_app_password();
    let hex_encoded: String = secret.bytes().map(|byte| format!("{byte:02x}")).collect();

    let response = get(
        app(pool.clone(), service),
        &format!("/rest/ping.view?u=flynn&v=1.16.1&c=test-client&p=enc:{hex_encoded}"),
    )
    .await;

    assert_eq!(response["subsonic-response"]["status"], json!("ok"));
}

#[sqlx::test(migrator = "whio_db::MIGRATOR")]
async fn open_subsonic_extensions_requires_authentication(pool: PgPool) {
    let response = get(
        app(pool.clone(), support::credential_service()),
        "/rest/getOpenSubsonicExtensions.view",
    )
    .await;

    assert_eq!(response, failure(10));
}

#[sqlx::test(migrator = "whio_db::MIGRATOR")]
async fn open_subsonic_extensions_lists_the_advertised_extensions(pool: PgPool) {
    let (service, secret) = credential_service_with_known_api_key();
    let response = get(
        app(pool.clone(), service),
        &format!(
            "/rest/getOpenSubsonicExtensions.view?u=flynn&v=1.16.1&c=test-client&apiKey={secret}"
        ),
    )
    .await;

    assert_eq!(
        response,
        json!({
            "subsonic-response": {
                "status": "ok",
                "version": "1.16.1",
                "type": "whio",
                "serverVersion": "0.1.0",
                "openSubsonic": true,
                "openSubsonicExtensions": [
                    {
                        "name": "indexBasedQueue",
                        "versions": [1]
                    },
                    {
                        "name": "playbackReport",
                        "versions": [1]
                    },
                    {
                        "name": "songLyrics",
                        "versions": [1]
                    }
                ]
            }
        })
    );
}

#[sqlx::test(migrator = "whio_db::MIGRATOR")]
async fn unknown_rest_endpoints_answer_with_a_subsonic_envelope_not_product_json(pool: PgPool) {
    // clients probe unimplemented endpoints during discovery; the compat plane
    // must speak subsonic even there
    let response = get(
        app(pool.clone(), support::credential_service()),
        "/rest/getChatMessages.view?u=flynn&v=1.16.1&c=test-client&apiKey=whio_whatever",
    )
    .await;

    assert_eq!(response, failure(0));
}

#[sqlx::test(migrator = "whio_db::MIGRATOR")]
async fn revoked_credentials_still_fail_authentication(pool: PgPool) {
    use base64::Engine;
    use base64::engine::general_purpose::STANDARD_NO_PAD;

    let key = whio_core::features::auth::users::secrets::CredentialKey::from_base64(
        &STANDARD_NO_PAD.encode([11u8; 32]),
    )
    .expect("valid key");
    let provisioning = whio_core::features::auth::users::provision(pool.clone());
    provisioning.create_user("flynn", "Flynn").await.unwrap();
    let (credential_id, secret) =
        whio_core::features::auth::app_logins::test_support::mint_app_password(
            &pool,
            &key,
            "flynn",
            "integration",
        )
        .await
        .unwrap();
    let service = whio_core::features::auth::app_logins::test_support::database_access(
        pool.clone(),
        key,
        whio_core::features::auth::users::LoginThrottleConfig::default(),
    );
    let app = app(pool.clone(), service);
    let auth = format!("u=flynn&v=1.16.1&c=test-client&p={secret}");

    let response = get(app.clone(), &format!("/rest/ping.view?{auth}")).await;
    assert_eq!(response["subsonic-response"]["status"], json!("ok"));

    assert!(
        whio_core::features::auth::app_logins::provision(pool.clone())
            .revoke(credential_id)
            .await
            .unwrap()
    );

    let response = get(app, &format!("/rest/ping.view?{auth}")).await;
    assert_eq!(response, failure(40));
}

const MUSIC_ROOT: &str = "/music";
const ELSEWHERE_ROOT: &str = "/elsewhere";

struct FolderFixture {
    app: axum::Router,
    auth: String,
    music: i32,
    elsewhere: i32,
    album: AlbumId,
    track: TrackId,
}

struct FailingLibraryStore;

#[async_trait::async_trait]
impl LibraryStore for FailingLibraryStore {
    async fn find_by_label(&self, _label: &str) -> Result<Option<Library>, TrackRepositoryError> {
        Err(TrackRepositoryError::Unavailable)
    }

    async fn insert_library(
        &self,
        _label: &str,
        _roots: &[PathBuf],
    ) -> Result<Library, TrackRepositoryError> {
        Err(TrackRepositoryError::Unavailable)
    }

    async fn replace_roots(
        &self,
        _library_id: &LibraryId,
        _roots: &[PathBuf],
    ) -> Result<(), TrackRepositoryError> {
        Err(TrackRepositoryError::Unavailable)
    }

    async fn list_libraries(&self) -> Result<Vec<Library>, TrackRepositoryError> {
        Err(TrackRepositoryError::Unavailable)
    }

    async fn scopes_for_ids(
        &self,
        _ids: &[LibraryId],
    ) -> Result<Vec<String>, TrackRepositoryError> {
        Err(TrackRepositoryError::Unavailable)
    }
}

fn folder_source(root: &str, external_id: &str) -> SourceIdentity {
    SourceIdentity::new(
        ProviderId::new("local".to_owned()).expect("valid provider"),
        SourceScope::Named(root.to_owned()),
        external_id.to_owned(),
    )
    .expect("valid source")
}

async fn folder_album(
    store: &PostgresTrackRepository,
    title: &str,
    year: i32,
    root: &str,
    external_id: &str,
) -> AlbumId {
    let album = store
        .resolve_or_create_album(
            &AlbumMetadata::new(title.to_owned())
                .expect("valid album")
                .with_album_artist(
                    ArtistCredit::new("Album Artist".to_owned(), None).expect("valid credit"),
                )
                .with_year(Some(year))
                .expect("valid year"),
        )
        .await
        .expect("a stored album");
    store
        .set_album_source(album.id(), &folder_source(root, external_id))
        .await
        .expect("an album source");

    album.id().clone()
}

async fn folder_track(
    store: &PostgresTrackRepository,
    title: &str,
    root: &str,
    external_id: &str,
    genres: &[&str],
) -> TrackId {
    store
        .get_or_create(
            folder_source(root, external_id),
            TrackMetadata::from_names(title.to_owned(), vec!["Artist".to_owned()], Some(1_000))
                .expect("valid metadata")
                .with_genres(genres.iter().map(|genre| (*genre).to_owned()).collect()),
        )
        .await
        .expect("a stored track")
        .id()
        .clone()
}

async fn folder_fixture(pool: PgPool) -> FolderFixture {
    let ports = StorePorts::new(pool.clone());
    let (search, library) = ports.bare_catalogue();
    let playback = ports.streaming(vec![
        Arc::new(YtmPlayback::disabled()) as Arc<dyn PlaybackProvider>
    ]);
    let registry = Arc::new(LibraryRegistry::new(Arc::new(PostgresLibraryStore::new(
        pool.clone(),
    ))));
    let registered = registry
        .register(&[
            LibraryRegistration::new("music".to_owned(), vec![PathBuf::from(MUSIC_ROOT)]),
            LibraryRegistration::new("elsewhere".to_owned(), vec![PathBuf::from(ELSEWHERE_ROOT)]),
        ])
        .await
        .expect("registered libraries");
    let (credential, secret) = credential_service_with_known_app_password();
    let app = whio_core::app::router(
        AppState::new(credential, search, library, playback).with_library_registry(registry),
    );
    let store = Arc::new(PostgresTrackRepository::new(pool));
    let alpha_album = folder_album(&store, "Alpha Album", 1994, MUSIC_ROOT, "alpha.flac").await;
    let zeta_album = folder_album(&store, "Zeta Album", 1995, MUSIC_ROOT, "zeta.flac").await;
    let middle_album =
        folder_album(&store, "Middle Album", 2001, ELSEWHERE_ROOT, "middle.flac").await;
    let alpha = folder_track(
        &store,
        "Alpha",
        MUSIC_ROOT,
        "alpha.flac",
        &["shared", "rock"],
    )
    .await;
    let zeta = folder_track(&store, "Zeta", MUSIC_ROOT, "zeta.flac", &["shared"]).await;
    let middle = folder_track(
        &store,
        "Middle",
        ELSEWHERE_ROOT,
        "middle.flac",
        &["shared", "jazz"],
    )
    .await;

    for (album, track) in [
        (&alpha_album, &alpha),
        (&zeta_album, &zeta),
        (&middle_album, &middle),
    ] {
        store
            .set_album_track(album, track, &AlbumTrack::unplaced())
            .await
            .expect("membership stored");
    }

    let numeric = |label: &str| {
        registered
            .iter()
            .find(|library| library.label() == label)
            .expect("a registered library")
            .numeric_id()
    };

    FolderFixture {
        app,
        auth: format!("u=flynn&v=1.16.1&c=test-client&p={secret}"),
        music: numeric("music"),
        elsewhere: numeric("elsewhere"),
        album: alpha_album.clone(),
        track: alpha.clone(),
    }
}

async fn rest(app: &axum::Router, uri: &str) -> (StatusCode, Value) {
    let request = Request::builder()
        .method("GET")
        .uri(uri)
        .header("x-request-id", support::TEST_REQUEST_ID)
        .body(Body::empty())
        .unwrap();
    let response = app.clone().oneshot(request).await.unwrap();
    let status = response.status();
    let body = to_bytes(response.into_body(), 8 * 1024 * 1024)
        .await
        .unwrap();

    (status, serde_json::from_slice(&body).unwrap())
}

async fn rest_ok(app: &axum::Router, auth: &str, path: &str, query: &str) -> Value {
    let (status, body) = rest(app, &format!("/rest{path}?{auth}&{query}")).await;

    assert_eq!(status, StatusCode::OK, "{path}?{query}: {body}");
    body
}

fn section<'a>(body: &'a Value, name: &str) -> &'a Value {
    &body["subsonic-response"][name]
}

fn set(values: &[&str]) -> HashSet<String> {
    values.iter().map(|value| (*value).to_owned()).collect()
}

fn albums(body: &Value) -> HashSet<String> {
    section(body, "albumList2")["album"]
        .as_array()
        .map(|items| {
            items
                .iter()
                .map(|item| item["name"].as_str().expect("an album name").to_owned())
                .collect()
        })
        .unwrap_or_default()
}

fn titles(songs: &Value) -> HashSet<String> {
    songs["song"]
        .as_array()
        .map(|items| {
            items
                .iter()
                .map(|item| item["title"].as_str().expect("a song title").to_owned())
                .collect()
        })
        .unwrap_or_default()
}

#[sqlx::test(migrator = "whio_db::MIGRATOR")]
async fn subsonic_music_folder_scopes_the_browse(pool: PgPool) {
    let fixture = folder_fixture(pool).await;
    let music = fixture.music;
    let elsewhere = fixture.elsewhere;

    let unscoped = rest_ok(
        &fixture.app,
        &fixture.auth,
        "/getAlbumList2.view",
        "type=alphabeticalByName",
    )
    .await;
    assert_eq!(
        albums(&unscoped),
        set(&["Alpha Album", "Middle Album", "Zeta Album"]),
        "an unscoped request is unchanged"
    );

    let scoped_music = rest_ok(
        &fixture.app,
        &fixture.auth,
        "/getAlbumList2.view",
        &format!("type=alphabeticalByName&musicFolderId={music}"),
    )
    .await;
    assert_eq!(albums(&scoped_music), set(&["Alpha Album", "Zeta Album"]));

    let scoped_elsewhere = rest_ok(
        &fixture.app,
        &fixture.auth,
        "/getAlbumList2.view",
        &format!("type=alphabeticalByName&musicFolderId={elsewhere}"),
    )
    .await;
    assert_eq!(albums(&scoped_elsewhere), set(&["Middle Album"]));

    let combined = rest_ok(
        &fixture.app,
        &fixture.auth,
        "/getAlbumList2.view",
        &format!("type=alphabeticalByName&musicFolderId={music}&musicFolderId={elsewhere}"),
    )
    .await;
    assert_eq!(
        albums(&combined),
        set(&["Alpha Album", "Middle Album", "Zeta Album"]),
        "the documented form is repeatable and selects the union"
    );

    let genre_scoped = rest_ok(
        &fixture.app,
        &fixture.auth,
        "/getSongsByGenre.view",
        &format!("genre=shared&musicFolderId={music}"),
    )
    .await;
    assert_eq!(
        titles(section(&genre_scoped, "songsByGenre")),
        set(&["Alpha", "Zeta"])
    );

    let random_scoped = rest_ok(
        &fixture.app,
        &fixture.auth,
        "/getRandomSongs.view",
        &format!("genre=shared&size=10&musicFolderId={elsewhere}"),
    )
    .await;
    assert_eq!(
        titles(section(&random_scoped, "randomSongs")),
        set(&["Middle"])
    );
}

#[sqlx::test(migrator = "whio_db::MIGRATOR")]
async fn subsonic_music_folder_rejects_an_unknown_id(pool: PgPool) {
    let fixture = folder_fixture(pool).await;

    for (path, query) in [
        (
            "/getAlbumList2.view",
            "type=alphabeticalByName&musicFolderId=999",
        ),
        ("/getSongsByGenre.view", "genre=shared&musicFolderId=999"),
        ("/getRandomSongs.view", "musicFolderId=999"),
        (
            "/getAlbumList2.view",
            "type=alphabeticalByName&musicFolderId=abc",
        ),
    ] {
        let (status, body) = rest(
            &fixture.app,
            &format!("/rest{path}?{}&{query}", fixture.auth),
        )
        .await;

        assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY, "{path}: {body}");
        assert_eq!(
            body["subsonic-response"]["error"]["message"],
            json!("Invalid browse parameters."),
            "{path}"
        );
    }
}

#[sqlx::test(migrator = "whio_db::MIGRATOR")]
async fn subsonic_music_folder_store_failure_is_not_a_client_error(pool: PgPool) {
    let ports = StorePorts::new(pool);
    let (search, library) = ports.bare_catalogue();
    let playback = ports.streaming(vec![
        Arc::new(YtmPlayback::disabled()) as Arc<dyn PlaybackProvider>
    ]);
    let (credential, secret) = credential_service_with_known_app_password();
    let failing = Arc::new(LibraryRegistry::new(Arc::new(FailingLibraryStore)));
    let app = whio_core::app::router(
        AppState::new(credential, search, library, playback).with_library_registry(failing),
    );
    let auth = format!("u=flynn&v=1.16.1&c=test-client&p={secret}");

    for (path, query) in [
        (
            "/getAlbumList2.view",
            "type=alphabeticalByName&musicFolderId=1",
        ),
        ("/getSongsByGenre.view", "genre=shared&musicFolderId=1"),
        ("/getRandomSongs.view", "musicFolderId=1"),
    ] {
        let (status, body) = rest(&app, &format!("/rest{path}?{auth}&{query}")).await;

        assert_eq!(
            status,
            StatusCode::INTERNAL_SERVER_ERROR,
            "a store failure is not a client error: {path}: {body}"
        );
        assert_eq!(
            body["subsonic-response"]["error"]["message"],
            json!("Internal error."),
            "{path}"
        );
    }

    let (status, _) = rest(
        &app,
        &format!("/rest/getAlbumList2.view?{auth}&type=alphabeticalByName"),
    )
    .await;
    assert_eq!(
        status,
        StatusCode::OK,
        "a list without musicFolderId needs no registry"
    );
}

#[sqlx::test(migrator = "whio_db::MIGRATOR")]
async fn subsonic_music_folder_leaves_other_parameters_alone(pool: PgPool) {
    let fixture = folder_fixture(pool).await;
    let music = fixture.music;

    let genre = rest_ok(
        &fixture.app,
        &fixture.auth,
        "/getSongsByGenre.view",
        "genre=shared",
    )
    .await;
    let genre_scoped = rest_ok(
        &fixture.app,
        &fixture.auth,
        "/getSongsByGenre.view",
        &format!("genre=shared&musicFolderId={music}"),
    )
    .await;
    assert_eq!(
        titles(section(&genre, "songsByGenre")),
        set(&["Alpha", "Middle", "Zeta"]),
        "genre alone is unchanged"
    );
    assert_eq!(
        titles(section(&genre_scoped, "songsByGenre")),
        set(&["Alpha", "Zeta"]),
        "the genre and the folder both apply"
    );

    let window = rest_ok(
        &fixture.app,
        &fixture.auth,
        "/getAlbumList2.view",
        "type=alphabeticalByName&size=1&offset=1",
    )
    .await;
    let window_scoped = rest_ok(
        &fixture.app,
        &fixture.auth,
        "/getAlbumList2.view",
        &format!("type=alphabeticalByName&size=1&offset=1&musicFolderId={music}"),
    )
    .await;
    assert_eq!(
        albums(&window),
        set(&["Middle Album"]),
        "the window alone is unchanged"
    );
    assert_eq!(
        albums(&window_scoped),
        set(&["Zeta Album"]),
        "the window and the folder both apply"
    );

    let years = rest_ok(
        &fixture.app,
        &fixture.auth,
        "/getRandomSongs.view",
        "size=10&fromYear=2000&toYear=2010",
    )
    .await;
    let years_scoped = rest_ok(
        &fixture.app,
        &fixture.auth,
        "/getRandomSongs.view",
        &format!("size=10&fromYear=2000&toYear=2010&musicFolderId={music}"),
    )
    .await;
    assert_eq!(
        titles(section(&years, "randomSongs")),
        set(&["Middle"]),
        "the year range alone is unchanged"
    );
    assert_eq!(
        titles(section(&years_scoped, "randomSongs")),
        set(&[]),
        "the year range and the folder both apply"
    );
}

#[sqlx::test(migrator = "whio_db::MIGRATOR")]
async fn subsonic_music_folders_lists_the_registered_libraries(pool: PgPool) {
    let fixture = folder_fixture(pool).await;

    let body = rest_ok(&fixture.app, &fixture.auth, "/getMusicFolders.view", "").await;
    assert_eq!(body["subsonic-response"]["status"], json!("ok"));
    let mut listed: Vec<(i64, String)> = section(&body, "musicFolders")["musicFolder"]
        .as_array()
        .expect("a musicFolder list")
        .iter()
        .map(|folder| {
            (
                folder["id"].as_i64().expect("a numeric folder id"),
                folder["name"].as_str().expect("a folder name").to_owned(),
            )
        })
        .collect();
    listed.sort();
    let mut expected = vec![
        (i64::from(fixture.music), "music".to_owned()),
        (i64::from(fixture.elsewhere), "elsewhere".to_owned()),
    ];
    expected.sort();

    assert_eq!(listed, expected);
}

#[sqlx::test(migrator = "whio_db::MIGRATOR")]
async fn subsonic_every_listed_music_folder_id_is_accepted(pool: PgPool) {
    let fixture = folder_fixture(pool).await;

    let body = rest_ok(&fixture.app, &fixture.auth, "/getMusicFolders.view", "").await;
    let ids: Vec<i64> = section(&body, "musicFolders")["musicFolder"]
        .as_array()
        .expect("a musicFolder list")
        .iter()
        .map(|folder| folder["id"].as_i64().expect("a numeric folder id"))
        .collect();
    assert_eq!(ids.len(), 2, "both registered libraries are listed");

    for id in ids {
        for (path, query) in [
            (
                "/getAlbumList2.view",
                format!("type=alphabeticalByName&musicFolderId={id}"),
            ),
            (
                "/getRandomSongs.view",
                format!("size=10&musicFolderId={id}"),
            ),
        ] {
            let body = rest_ok(&fixture.app, &fixture.auth, path, &query).await;
            assert_eq!(
                body["subsonic-response"]["status"],
                json!("ok"),
                "{path}?{query} accepts a listed folder id"
            );
        }
    }
}

#[sqlx::test(migrator = "whio_db::MIGRATOR")]
async fn subsonic_reads_for_absent_features_answer_empty(pool: PgPool) {
    let fixture = folder_fixture(pool).await;

    for (path, query, wrapper, entries) in [
        ("/getBookmarks.view", "", "bookmarks", "bookmark"),
        ("/getShares.view", "", "shares", "share"),
        (
            "/getInternetRadioStations.view",
            "",
            "internetRadioStations",
            "internetRadioStation",
        ),
        ("/getPodcasts.view", "", "podcasts", "channel"),
        (
            "/getPodcasts.view",
            "id=1&includeEpisodes=false",
            "podcasts",
            "channel",
        ),
        ("/getNewestPodcasts.view", "", "newestPodcasts", "episode"),
    ] {
        let body = rest_ok(&fixture.app, &fixture.auth, path, query).await;
        assert_eq!(
            body["subsonic-response"]["status"],
            json!("ok"),
            "{path}?{query}: {body}"
        );
        let wrapper = section(&body, wrapper);
        assert!(
            wrapper.is_object(),
            "{path} keeps its wrapper element: {body}"
        );
        assert!(
            wrapper.get(entries).is_none(),
            "{path} has no entries: {body}"
        );
    }

    let body = rest_ok(&fixture.app, &fixture.auth, "/getLicense.view", "").await;
    assert_eq!(body["subsonic-response"]["status"], json!("ok"));
    assert_eq!(section(&body, "license")["valid"], json!(true));
}

#[sqlx::test(migrator = "whio_db::MIGRATOR")]
async fn subsonic_lyrics_for_a_song_without_lyrics_is_an_empty_list(pool: PgPool) {
    let fixture = folder_fixture(pool).await;

    let body = rest_ok(
        &fixture.app,
        &fixture.auth,
        "/getLyricsBySongId.view",
        &format!("id={}", fixture.track),
    )
    .await;
    assert_eq!(body["subsonic-response"]["status"], json!("ok"));
    assert_eq!(section(&body, "lyricsList")["structuredLyrics"], json!([]));

    let (status, body) = rest(
        &fixture.app,
        &format!(
            "/rest/getLyricsBySongId.view?{}&id=00000000-0000-0000-0000-000000000000",
            fixture.auth
        ),
    )
    .await;
    assert_eq!(status, StatusCode::NOT_FOUND);
    assert_eq!(body["subsonic-response"]["error"]["code"], json!(70));
    assert_eq!(
        body["subsonic-response"]["error"]["message"],
        json!("Not found.")
    );
}

#[sqlx::test(migrator = "whio_db::MIGRATOR")]
async fn subsonic_absent_feature_mutations_stay_unsupported(pool: PgPool) {
    let fixture = folder_fixture(pool).await;

    for path in [
        "/createBookmark.view",
        "/deleteBookmark.view",
        "/createShare.view",
        "/updateShare.view",
        "/deleteShare.view",
        "/createInternetRadioStation.view",
        "/updateInternetRadioStation.view",
        "/deleteInternetRadioStation.view",
        "/createPodcastChannel.view",
        "/deletePodcastChannel.view",
        "/deletePodcastEpisode.view",
        "/refreshPodcasts.view",
    ] {
        let (status, body) = rest(&fixture.app, &format!("/rest{path}?{}", fixture.auth)).await;

        assert_eq!(status, StatusCode::OK, "{path}: {body}");
        assert_eq!(
            body["subsonic-response"]["status"],
            json!("failed"),
            "{path}: {body}"
        );
        assert_eq!(
            body["subsonic-response"]["error"]["code"],
            json!(0),
            "{path}"
        );
        assert_eq!(
            body["subsonic-response"]["error"]["message"],
            json!("Unsupported operation."),
            "{path}"
        );
    }
}

#[sqlx::test(migrator = "whio_db::MIGRATOR")]
async fn subsonic_unknown_endpoints_log_a_validated_name(pool: PgPool) {
    use tracing::instrument::WithSubscriber;
    use tracing_subscriber::layer::SubscriberExt;

    let fixture = folder_fixture(pool).await;
    support::keep_callsites_interested();
    let capture = support::Capture::default();
    let subscriber = tracing_subscriber::registry()
        .with(
            tracing_subscriber::fmt::layer()
                .with_writer(capture.clone())
                .with_ansi(false),
        )
        .with(tracing_subscriber::EnvFilter::new("info"));
    let dispatch = tracing::Dispatch::new(subscriber);
    let over_long = format!("/rest/{}.view", "a".repeat(65));

    async {
        rest(&fixture.app, &format!("/rest/getFoo.view?{}", fixture.auth)).await;
        rest(
            &fixture.app,
            &format!("/rest/nested/getBar.view?{}", fixture.auth),
        )
        .await;
        rest(&fixture.app, "/rest/../x").await;
        rest(&fixture.app, &over_long).await;
    }
    .with_subscriber(dispatch)
    .await;

    let logs = String::from_utf8_lossy(&capture.0.lock().unwrap()).into_owned();
    assert!(logs.contains("endpoint=\"getFoo\""), "{logs}");
    assert!(logs.contains("endpoint=\"getBar\""), "{logs}");
    assert!(!logs.contains("nested"), "{logs}");
    assert_eq!(
        logs.matches("endpoint=\"invalid\"").count(),
        2,
        "traversal and over-long names are not echoed: {logs}"
    );
    assert!(!logs.contains("/rest/../x"), "{logs}");
    assert!(!logs.contains(&"a".repeat(65)), "{logs}");
}

#[sqlx::test(migrator = "whio_db::MIGRATOR")]
async fn subsonic_arpeggi_initial_sync_sequence_is_served(pool: PgPool) {
    let fixture = folder_fixture(pool).await;
    let music = fixture.music;

    for (path, query) in [
        ("/ping.view".to_owned(), String::new()),
        ("/getUser.view".to_owned(), "username=flynn".to_owned()),
        ("/getOpenSubsonicExtensions.view".to_owned(), String::new()),
        ("/getMusicFolders.view".to_owned(), String::new()),
        (
            "/getRandomSongs.view".to_owned(),
            format!("size=100&musicFolderId={music}"),
        ),
        (
            "/getAlbumList2.view".to_owned(),
            format!("type=newest&size=100&musicFolderId={music}"),
        ),
        ("/getStarred2.view".to_owned(), String::new()),
        ("/getAlbum.view".to_owned(), format!("id={}", fixture.album)),
        ("/getScanStatus.view".to_owned(), String::new()),
    ] {
        let body = rest_ok(&fixture.app, &fixture.auth, &path, &query).await;
        assert_eq!(
            body["subsonic-response"]["status"],
            json!("ok"),
            "{path}?{query}: {body}"
        );
    }
}

fn ytm_album_source(external_id: &str) -> SourceIdentity {
    SourceIdentity::new(
        ProviderId::new("youtube_music".to_owned()).expect("valid provider"),
        SourceScope::Global,
        external_id.to_owned(),
    )
    .expect("valid source")
}

#[sqlx::test(migrator = "whio_db::MIGRATOR")]
async fn subsonic_newest_excludes_ytm_singles_sharing_owned_tracks(pool: PgPool) {
    let ports = StorePorts::new(pool.clone());
    let (search, library) = ports.bare_catalogue();
    let playback = ports.streaming(vec![
        Arc::new(YtmPlayback::disabled()) as Arc<dyn PlaybackProvider>
    ]);
    let (credential, secret) =
        support::credentials::database_credential_service(pool.clone()).await;
    let app = whio_core::app::router(AppState::new(credential, search, library, playback));
    let auth = format!("u=flynn&v=1.16.1&c=NaviBeat&p={secret}");
    let store = PostgresTrackRepository::new(pool.clone());

    let artist = ArtistCredit::new("The Backseat Lovers".to_owned(), None).unwrap();
    let owned_album = store
        .resolve_or_create_album(
            &AlbumMetadata::new("When We Were Friends".to_owned())
                .unwrap()
                .with_album_artist(artist.clone())
                .with_year(Some(2019))
                .unwrap()
                .with_release_type(Some("album".to_owned()))
                .unwrap(),
        )
        .await
        .unwrap();
    store
        .set_album_source(owned_album.id(), &folder_source(MUSIC_ROOT, "wwwf.flac"))
        .await
        .unwrap();

    let owned_track = store
        .get_or_create(
            folder_source(MUSIC_ROOT, "pool-house.flac"),
            TrackMetadata::from_names(
                "Pool House".to_owned(),
                vec!["The Backseat Lovers".to_owned()],
                Some(240_000),
            )
            .unwrap(),
        )
        .await
        .unwrap();
    store
        .set_album_track(
            owned_album.id(),
            owned_track.id(),
            &AlbumTrack::new(Some(1), Some(4), 3).unwrap(),
        )
        .await
        .unwrap();

    let ytm_single = store
        .resolve_or_create_album(
            &AlbumMetadata::new("Pool House".to_owned())
                .unwrap()
                .with_album_artist(artist)
                .with_year(Some(2018))
                .unwrap()
                .with_release_type(Some("single".to_owned()))
                .unwrap()
                .with_provider(Some(ytm_album_source("MPREb_pool_house"))),
        )
        .await
        .unwrap();
    store
        .add_album_track(ytm_single.id(), owned_track.id(), &AlbumTrack::unplaced())
        .await
        .unwrap();

    let newest = rest_ok(&app, &auth, "/getAlbumList2.view", "type=newest&size=20").await;
    assert_eq!(albums(&newest), set(&["When We Were Friends"]));
}

#[sqlx::test(migrator = "whio_db::MIGRATOR")]
async fn subsonic_recent_and_frequent_attribute_shared_track_plays_only_to_primary_album(
    pool: PgPool,
) {
    let ports = StorePorts::new(pool.clone());
    let (search, library) = ports.bare_catalogue();
    let playback = ports.streaming(vec![
        Arc::new(YtmPlayback::disabled()) as Arc<dyn PlaybackProvider>
    ]);
    let (credential, secret) =
        support::credentials::database_credential_service(pool.clone()).await;
    let app = whio_core::app::router(AppState::new(credential, search, library, playback));
    let auth = format!("u=flynn&v=1.16.1&c=NaviBeat&p={secret}");
    let store = PostgresTrackRepository::new(pool.clone());
    let user_id: uuid::Uuid = sqlx::query_scalar("SELECT id FROM users WHERE username = 'flynn'")
        .fetch_one(&pool)
        .await
        .unwrap();

    let artist = ArtistCredit::new("Kim Petras".to_owned(), None).unwrap();
    let owned_detour = store
        .resolve_or_create_album(
            &AlbumMetadata::new("Detour".to_owned())
                .unwrap()
                .with_album_artist(artist.clone())
                .with_year(Some(2026))
                .unwrap()
                .with_release_type(Some("album".to_owned()))
                .unwrap(),
        )
        .await
        .unwrap();
    store
        .set_album_source(owned_detour.id(), &folder_source(MUSIC_ROOT, "detour.flac"))
        .await
        .unwrap();

    let shared_track = store
        .get_or_create(
            folder_source(MUSIC_ROOT, "detour-title.flac"),
            TrackMetadata::from_names(
                "Detour".to_owned(),
                vec!["Kim Petras".to_owned()],
                Some(190_000),
            )
            .unwrap(),
        )
        .await
        .unwrap();
    store
        .set_album_track(
            owned_detour.id(),
            shared_track.id(),
            &AlbumTrack::new(Some(1), Some(1), 0).unwrap(),
        )
        .await
        .unwrap();

    let ytm_deluxe = store
        .resolve_or_create_album(
            &AlbumMetadata::new("Detour (Rare N' Deluxe)".to_owned())
                .unwrap()
                .with_album_artist(artist)
                .with_year(Some(2026))
                .unwrap()
                .with_release_type(Some("album".to_owned()))
                .unwrap()
                .with_provider(Some(ytm_album_source("MPREb_detour_deluxe"))),
        )
        .await
        .unwrap();
    store
        .add_album_track(ytm_deluxe.id(), shared_track.id(), &AlbumTrack::unplaced())
        .await
        .unwrap();

    let bonus_track = store
        .get_or_create(
            ytm_album_source("bonus-vid-1"),
            TrackMetadata::from_names(
                "Bonus Track".to_owned(),
                vec!["Kim Petras".to_owned()],
                Some(180_000),
            )
            .unwrap(),
        )
        .await
        .unwrap();
    store
        .add_album_track(ytm_deluxe.id(), bonus_track.id(), &AlbumTrack::unplaced())
        .await
        .unwrap();

    sqlx::query(
        "INSERT INTO track_play_stats (user_id, track_id, play_count, last_played_at) \
         VALUES ($1, $2, 3, NOW())",
    )
    .bind(user_id)
    .bind(shared_track.id().as_uuid())
    .execute(&pool)
    .await
    .unwrap();

    let recent = rest_ok(&app, &auth, "/getAlbumList2.view", "type=recent&size=20").await;
    assert_eq!(albums(&recent), set(&["Detour"]));
    let frequent = rest_ok(&app, &auth, "/getAlbumList2.view", "type=frequent&size=20").await;
    assert_eq!(albums(&frequent), set(&["Detour"]));

    sqlx::query(
        "INSERT INTO track_play_stats (user_id, track_id, play_count, last_played_at) \
         VALUES ($1, $2, 1, NOW())",
    )
    .bind(user_id)
    .bind(bonus_track.id().as_uuid())
    .execute(&pool)
    .await
    .unwrap();

    let recent_after_bonus =
        rest_ok(&app, &auth, "/getAlbumList2.view", "type=recent&size=20").await;
    assert_eq!(
        albums(&recent_after_bonus),
        set(&["Detour", "Detour (Rare N' Deluxe)"])
    );
}

#[sqlx::test(migrator = "whio_db::MIGRATOR")]
async fn subsonic_artist_discography_suppresses_redundant_ytm_singles_and_deduplicates_titles(
    pool: PgPool,
) {
    use whio_core::features::music_library::domain::StateTarget;
    use whio_core::features::music_library::test_support::StateStore;

    let ports = StorePorts::new(pool.clone());
    let (search, library) = ports.bare_catalogue();
    let playback = ports.streaming(vec![
        Arc::new(YtmPlayback::disabled()) as Arc<dyn PlaybackProvider>
    ]);
    let (credential, secret) =
        support::credentials::database_credential_service(pool.clone()).await;
    let app = whio_core::app::router(AppState::new(credential, search, library, playback));
    let auth = format!("u=flynn&v=1.16.1&c=NaviBeat&p={secret}");
    let store = PostgresTrackRepository::new(pool.clone());

    let credit = ArtistCredit::new("Slayyyter".to_owned(), None).unwrap();
    let artist = store.resolve_or_create_artist(&credit).await.unwrap();

    // 1. Owned full album with owned track BEAT UP CHANEL$.
    let owned_album = store
        .resolve_or_create_album(
            &AlbumMetadata::new("WOR$T GIRL IN AMERICA".to_owned())
                .unwrap()
                .with_album_artist(credit.clone())
                .with_year(Some(2026))
                .unwrap()
                .with_release_type(Some("album".to_owned()))
                .unwrap(),
        )
        .await
        .unwrap();
    store
        .set_album_source(owned_album.id(), &folder_source(MUSIC_ROOT, "wgia.flac"))
        .await
        .unwrap();
    let beat_up = store
        .get_or_create(
            folder_source(MUSIC_ROOT, "beat-up.flac"),
            TrackMetadata::from_names(
                "BEAT UP CHANEL$".to_owned(),
                vec!["Slayyyter".to_owned()],
                Some(195_000),
            )
            .unwrap(),
        )
        .await
        .unwrap();
    store
        .set_album_track(
            owned_album.id(),
            beat_up.id(),
            &AlbumTrack::new(Some(1), Some(1), 0).unwrap(),
        )
        .await
        .unwrap();

    // Redundant YTM single sharing beat_up track ID.
    let ytm_beat_up_single = store
        .resolve_or_create_album(
            &AlbumMetadata::new("BEAT UP CHANEL$".to_owned())
                .unwrap()
                .with_album_artist(credit.clone())
                .with_release_type(Some("single".to_owned()))
                .unwrap()
                .with_provider(Some(ytm_album_source("MPREb_beat_up"))),
        )
        .await
        .unwrap();
    store
        .add_album_track(
            ytm_beat_up_single.id(),
            beat_up.id(),
            &AlbumTrack::unplaced(),
        )
        .await
        .unwrap();

    // 2. YTM album "Troubled Paradise" + redundant same-title single stub.
    let tp_album = store
        .resolve_or_create_album(
            &AlbumMetadata::new("Troubled Paradise".to_owned())
                .unwrap()
                .with_album_artist(credit.clone())
                .with_year(Some(2021))
                .unwrap()
                .with_release_type(Some("album".to_owned()))
                .unwrap()
                .with_provider(Some(ytm_album_source("MPREb_tp_album"))),
        )
        .await
        .unwrap();
    for (idx, vid) in ["tp-1", "tp-2"].into_iter().enumerate() {
        let trk = store
            .get_or_create(
                ytm_album_source(vid),
                TrackMetadata::from_names(
                    format!("TP Track {idx}"),
                    vec!["Slayyyter".to_owned()],
                    Some(180_000),
                )
                .unwrap(),
            )
            .await
            .unwrap();
        store
            .add_album_track(tp_album.id(), trk.id(), &AlbumTrack::unplaced())
            .await
            .unwrap();
    }
    let _tp_single = store
        .resolve_or_create_album(
            &AlbumMetadata::new("Troubled Paradise".to_owned())
                .unwrap()
                .with_album_artist(credit.clone())
                .with_year(Some(2021))
                .unwrap()
                .with_release_type(Some("single".to_owned()))
                .unwrap()
                .with_provider(Some(ytm_album_source("MPREb_tp_single"))),
        )
        .await
        .unwrap();

    // 3. YTM EP + genuine standalone single.
    let _ep = store
        .resolve_or_create_album(
            &AlbumMetadata::new("Inferno Euphoria".to_owned())
                .unwrap()
                .with_album_artist(credit.clone())
                .with_year(Some(2022))
                .unwrap()
                .with_release_type(Some("ep".to_owned()))
                .unwrap()
                .with_provider(Some(ytm_album_source("MPREb_ep"))),
        )
        .await
        .unwrap();
    let candy_single = store
        .resolve_or_create_album(
            &AlbumMetadata::new("Candy".to_owned())
                .unwrap()
                .with_album_artist(credit.clone())
                .with_year(Some(2018))
                .unwrap()
                .with_release_type(Some("single".to_owned()))
                .unwrap()
                .with_provider(Some(ytm_album_source("MPREb_candy"))),
        )
        .await
        .unwrap();
    let candy_track = store
        .get_or_create(
            ytm_album_source("candy-vid"),
            TrackMetadata::from_names(
                "Candy".to_owned(),
                vec!["Slayyyter".to_owned()],
                Some(180_000),
            )
            .unwrap(),
        )
        .await
        .unwrap();
    store
        .add_album_track(candy_single.id(), candy_track.id(), &AlbumTrack::unplaced())
        .await
        .unwrap();

    // 4. Two duplicate-title YTM albums: a populated 2023 album and an unexpanded stub.
    let sf_full = store
        .resolve_or_create_album(
            &AlbumMetadata::new("STARFUCKER".to_owned())
                .unwrap()
                .with_album_artist(credit.clone())
                .with_year(Some(2023))
                .unwrap()
                .with_release_type(Some("album".to_owned()))
                .unwrap()
                .with_provider(Some(ytm_album_source("MPREb_sf_full"))),
        )
        .await
        .unwrap();
    let sf_track = store
        .get_or_create(
            ytm_album_source("sf-vid"),
            TrackMetadata::from_names(
                "Out Of Time".to_owned(),
                vec!["Slayyyter".to_owned()],
                Some(200_000),
            )
            .unwrap(),
        )
        .await
        .unwrap();
    store
        .add_album_track(sf_full.id(), sf_track.id(), &AlbumTrack::unplaced())
        .await
        .unwrap();
    let _sf_stub = store
        .resolve_or_create_album(
            &AlbumMetadata::new("STARFUCKER".to_owned())
                .unwrap()
                .with_album_artist(credit)
                .with_release_type(Some("album".to_owned()))
                .unwrap()
                .with_provider(Some(ytm_album_source("MPREb_sf_stub"))),
        )
        .await
        .unwrap();

    let body = rest_ok(
        &app,
        &auth,
        "/getArtist.view",
        &format!("id={}", artist.id()),
    )
    .await;
    let artist_json = section(&body, "artist");
    assert_eq!(
        artist_json["coverArt"],
        json!(format!("ar-{}", artist.id()))
    );
    assert_eq!(artist_json["albumCount"], json!(5));
    let artist_albums: HashSet<String> = artist_json["album"]
        .as_array()
        .unwrap()
        .iter()
        .map(|item| item["name"].as_str().unwrap().to_owned())
        .collect();
    assert_eq!(
        artist_albums,
        set(&[
            "Candy",
            "Inferno Euphoria",
            "STARFUCKER",
            "Troubled Paradise",
            "WOR$T GIRL IN AMERICA",
        ])
    );

    // Explicitly starring the suppressed single brings it back into the user's artist view.
    let user_id: uuid::Uuid = sqlx::query_scalar("SELECT id FROM users WHERE username = 'flynn'")
        .fetch_one(&pool)
        .await
        .unwrap();
    store
        .set_starred(user_id, StateTarget::Album(ytm_beat_up_single.id()), true)
        .await
        .unwrap();
    let after_star = rest_ok(
        &app,
        &auth,
        "/getArtist.view",
        &format!("id={}", artist.id()),
    )
    .await;
    assert_eq!(section(&after_star, "artist")["albumCount"], json!(6));
}
