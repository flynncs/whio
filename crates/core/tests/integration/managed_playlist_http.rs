//! How curated (managed) playlists look to Subsonic and Navidrome clients:
//! `readonly` / `validUntil`, flat vs. grouped names, `?q=` search, and the
//! read-only guard on every mutating route.

use crate::support;

use std::sync::Arc;

use axum::{
    Router,
    body::{Body, to_bytes},
    http::{Request, StatusCode},
    response::Response,
};
use base64::Engine;
use base64::engine::general_purpose::STANDARD_NO_PAD;
use serde_json::{Value, json};
use sqlx::PgPool;
use tower::ServiceExt;
use uuid::Uuid;
use whio_core::features::playlists::PlaylistStore;
use whio_core::{
    app::AppState,
    facades::PlaylistNaming,
    features::{
        auth::users::secrets::CredentialKey,
        music_library::{
            catalogue::{LibraryService, SearchService},
            domain::{ProviderId, SourceIdentity, SourceScope, TrackId, TrackMetadata},
        },
        playlists::{
            PlaylistService,
            managed::{
                ManagedPlaylistKind, ManagedPlaylistProvision, ManagedPlaylistService,
                ManagedPlaylistStore, PostgresManagedPlaylistStore,
            },
        },
    },
};

use support::StorePorts;

const API: &str = "/compat/navidrome/api/playlist";
const SUBSONIC: &str = "/compat/subsonic/rest";

struct Fixture {
    app: Router,
    pool: PgPool,
    ports: StorePorts,
    owner_id: Uuid,
    token: String,
    subsonic_auth: String,
}

async fn fixture(pool: PgPool, naming: PlaylistNaming) -> Fixture {
    let key = CredentialKey::from_base64(&STANDARD_NO_PAD.encode([13u8; 32])).unwrap();
    let provisioning = whio_core::features::auth::users::provision(pool.clone());
    let owner_id = provisioning.create_user("flynn", "Flynn").await.unwrap();
    let (_, secret) = whio_core::features::auth::app_logins::test_support::mint_app_password(
        &pool,
        &key,
        "flynn",
        "integration",
    )
    .await
    .unwrap();
    let credential = whio_core::features::auth::app_logins::test_support::database_access(
        pool.clone(),
        key,
        whio_core::features::auth::users::LoginThrottleConfig::default(),
    );
    let ports = StorePorts::new(pool.clone());
    let library = Arc::new(LibraryService::new(
        ports.library(),
        ports.sources(),
        ports.state(),
    ));
    let search = Arc::new(SearchService::new(
        ports.library(),
        ports.catalogue(),
        ports.sources(),
        ports.state(),
    ));
    let playlists = Arc::new(PlaylistService::new(
        Arc::new(whio_core::features::playlists::PostgresPlaylistStore::new(
            ports.store.pool().clone(),
        )) as Arc<dyn PlaylistStore>,
        Arc::clone(&library),
    ));
    let playback = ports.streaming(vec![]);
    let app = whio_core::app::router(
        AppState::new(credential, search, library, playback)
            .with_playlists(playlists)
            .with_playlist_naming(naming),
    );
    let token = login(&app, "flynn", &secret).await;

    Fixture {
        app,
        pool,
        ports,
        owner_id,
        token,
        subsonic_auth: format!("u=flynn&v=1.16.1&c=integration-test&p={secret}"),
    }
}

async fn login(app: &Router, username: &str, password: &str) -> String {
    let response = app
        .clone()
        .oneshot(
            Request::builder()
                .method("POST")
                .uri("/compat/navidrome/auth/login")
                .header("x-request-id", support::TEST_REQUEST_ID)
                .header("content-type", "application/json")
                .body(Body::from(
                    json!({"username": username, "password": password}).to_string(),
                ))
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(response.status(), StatusCode::OK);

    body_of(response).await["token"]
        .as_str()
        .unwrap()
        .to_owned()
}

async fn send(fixture: &Fixture, method: &str, path: &str, body: Option<Value>) -> Response {
    let builder = Request::builder()
        .method(method)
        .uri(path)
        .header("x-request-id", support::TEST_REQUEST_ID)
        .header("x-nd-authorization", format!("Bearer {}", fixture.token));
    let request = match body {
        Some(body) => builder
            .header("content-type", "application/json")
            .body(Body::from(body.to_string()))
            .unwrap(),
        None => builder.body(Body::empty()).unwrap(),
    };

    fixture.app.clone().oneshot(request).await.unwrap()
}

async fn subsonic(fixture: &Fixture, route: &str, parameters: &str) -> Response {
    let request = Request::builder()
        .uri(format!(
            "{SUBSONIC}/{route}.view?{}{parameters}",
            fixture.subsonic_auth
        ))
        .header("x-request-id", support::TEST_REQUEST_ID)
        .body(Body::empty())
        .unwrap();

    fixture.app.clone().oneshot(request).await.unwrap()
}

async fn body_of(response: Response) -> Value {
    let bytes = to_bytes(response.into_body(), 1024 * 1024).await.unwrap();

    serde_json::from_slice(&bytes).unwrap()
}

async fn create(fixture: &Fixture, name: &str, comment: Option<&str>) -> String {
    let response = send(
        fixture,
        "POST",
        API,
        Some(json!({"name": name, "comment": comment, "public": false})),
    )
    .await;
    assert_eq!(response.status(), StatusCode::OK);

    body_of(response).await["id"].as_str().unwrap().to_owned()
}

/// Curates an existing playlist the way the managed-playlists feature does.
async fn curate(
    fixture: &Fixture,
    id: &str,
    folder: &str,
    tags: &[&str],
) -> chrono::DateTime<chrono::Utc> {
    let next_refresh_at = chrono::DateTime::from_timestamp(1_800_000_000, 0).unwrap();
    sqlx::query(
        "INSERT INTO managed_playlists \
         (playlist_id, owner_id, template_key, kind, naming_group, tags, \
          refresh_cadence_seconds, next_refresh_at) \
         VALUES ($1, $2, $3, 'algotorial', $4, $5, 86400, $6)",
    )
    .bind(id.parse::<Uuid>().unwrap())
    .bind(fixture.owner_id)
    .bind(format!("test:{id}"))
    .bind(folder)
    .bind(tags.iter().map(|tag| (*tag).to_owned()).collect::<Vec<_>>())
    .bind(next_refresh_at)
    .execute(&fixture.pool)
    .await
    .unwrap();

    next_refresh_at
}

async fn track(fixture: &Fixture, title: &str) -> TrackId {
    fixture
        .ports
        .catalogue()
        .get_or_create(
            SourceIdentity::new(
                ProviderId::new("local".to_owned()).unwrap(),
                SourceScope::Named("/music".to_owned()),
                format!("{title}.flac"),
            )
            .unwrap(),
            TrackMetadata::from_names(title.to_owned(), vec!["Artist".to_owned()], Some(1_000))
                .unwrap(),
        )
        .await
        .unwrap()
        .id()
        .clone()
}

fn names(body: &Value) -> Vec<&str> {
    body.as_array()
        .unwrap()
        .iter()
        .map(|playlist| playlist["name"].as_str().unwrap())
        .collect()
}

fn valid_until(value: &Value) -> chrono::DateTime<chrono::Utc> {
    chrono::DateTime::parse_from_rfc3339(value.as_str().unwrap())
        .unwrap()
        .to_utc()
}

#[sqlx::test(migrator = "whio_db::MIGRATOR")]
async fn opensubsonic_reports_readonly_and_valid_until_only_for_curated_playlists(pool: PgPool) {
    let fixture = fixture(pool, PlaylistNaming::Flat).await;
    create(&fixture, "Mine", None).await;
    let gym = create(&fixture, "Gym Music", None).await;
    let next_refresh_at = curate(&fixture, &gym, "Moods", &["gym"]).await;

    let body = body_of(subsonic(&fixture, "getPlaylists", "").await).await;
    let listed = body["subsonic-response"]["playlists"]["playlist"]
        .as_array()
        .unwrap();
    assert_eq!(
        names(&json!(listed)),
        vec!["Gym Music", "Mine"],
        "flat mode keeps stored names"
    );
    assert_eq!(listed[0]["readonly"], json!(true));
    assert!(
        listed[0]["coverArt"]
            .as_str()
            .unwrap()
            .starts_with(&format!("pl-{gym}-r")),
        "every playlist names its revisioned cover"
    );
    assert_eq!(valid_until(&listed[0]["validUntil"]), next_refresh_at);
    assert!(listed[1].get("readonly").is_none());
    assert!(listed[1].get("validUntil").is_none());

    let body = body_of(subsonic(&fixture, "getPlaylist", &format!("&id={gym}")).await).await;
    let detail = &body["subsonic-response"]["playlist"];
    assert_eq!(detail["name"], json!("Gym Music"));
    assert_eq!(detail["readonly"], json!(true));
    assert_eq!(valid_until(&detail["validUntil"]), next_refresh_at);
}

#[sqlx::test(migrator = "whio_db::MIGRATOR")]
async fn grouped_naming_prefixes_the_folder_on_both_facades(pool: PgPool) {
    let fixture = fixture(pool, PlaylistNaming::Grouped).await;
    create(&fixture, "Mine", None).await;
    let gym = create(&fixture, "Gym Music", None).await;
    curate(&fixture, &gym, "Moods", &["gym"]).await;

    let body = body_of(subsonic(&fixture, "getPlaylists", "").await).await;
    assert_eq!(
        names(&body["subsonic-response"]["playlists"]["playlist"]),
        vec!["Moods/Gym Music", "Mine"]
    );
    let body = body_of(subsonic(&fixture, "getPlaylist", &format!("&id={gym}")).await).await;
    assert_eq!(
        body["subsonic-response"]["playlist"]["name"],
        json!("Moods/Gym Music")
    );

    let body = body_of(send(&fixture, "GET", API, None).await).await;
    assert_eq!(names(&body), vec!["Moods/Gym Music", "Mine"]);
    let body = body_of(send(&fixture, "GET", &format!("{API}/{gym}"), None).await).await;
    assert_eq!(body["name"], json!("Moods/Gym Music"));
}

#[sqlx::test(migrator = "whio_db::MIGRATOR")]
async fn navidrome_playlist_search_matches_name_comment_and_tags(pool: PgPool) {
    let fixture = fixture(pool, PlaylistNaming::Flat).await;
    let gym = create(&fixture, "Gym Music", None).await;
    curate(&fixture, &gym, "Moods", &["gym", "workout"]).await;
    create(&fixture, "Cardio", Some("Morning workout warmup")).await;
    create(&fixture, "Sunday Drive", None).await;

    for (query, expected) in [
        ("q=workout", vec!["Cardio", "Gym Music"]),
        ("q=GYM", vec!["Gym Music"]),
        ("name=sunday", vec!["Sunday Drive"]),
        ("q=nothing-matches", vec![]),
        ("q=%20%20", vec!["Cardio", "Gym Music", "Sunday Drive"]),
    ] {
        let response = send(
            &fixture,
            "GET",
            &format!("{API}?_start=0&_end=50&_sort=name&_order=ASC&{query}"),
            None,
        )
        .await;
        assert_eq!(response.status(), StatusCode::OK, "query: {query}");
        assert_eq!(
            response.headers()["x-total-count"],
            expected.len().to_string().as_str(),
            "query: {query}"
        );
        assert_eq!(names(&body_of(response).await), expected, "query: {query}");
    }

    let response = send(&fixture, "GET", &format!("{API}?q=gym&name=drive"), None).await;
    assert_eq!(
        response.status(),
        StatusCode::UNPROCESSABLE_ENTITY,
        "conflicting filters are refused, not guessed"
    );
}

#[sqlx::test(migrator = "whio_db::MIGRATOR")]
async fn every_mutating_route_refuses_a_readonly_curated_playlist(pool: PgPool) {
    let fixture = fixture(pool, PlaylistNaming::Flat).await;
    let gym = create(&fixture, "Gym Music", None).await;
    let first = track(&fixture, "First").await;
    let second = track(&fixture, "Second").await;
    let response = send(
        &fixture,
        "POST",
        &format!("{API}/{gym}/tracks"),
        Some(json!({"ids": [first.to_string()]})),
    )
    .await;
    assert_eq!(response.status(), StatusCode::OK);
    curate(&fixture, &gym, "Moods", &["gym"]).await;

    for (method, path, body) in [
        (
            "PUT",
            format!("{API}/{gym}"),
            Some(json!({"name": "Mine now"})),
        ),
        (
            "POST",
            format!("{API}/{gym}/tracks"),
            Some(json!({"ids": [second.to_string()]})),
        ),
        ("DELETE", format!("{API}/{gym}/tracks?id=1"), None),
        ("DELETE", format!("{API}/{gym}"), None),
    ] {
        let response = send(&fixture, method, &path, body).await;
        assert_eq!(response.status(), StatusCode::FORBIDDEN, "{method} {path}");
    }

    for (route, parameters) in [
        (
            "updatePlaylist",
            format!("&playlistId={gym}&name=Mine%20now"),
        ),
        ("deletePlaylist", format!("&id={gym}")),
    ] {
        let response = subsonic(&fixture, route, &parameters).await;
        assert_eq!(response.status(), StatusCode::FORBIDDEN, "{route}");
        let body = body_of(response).await;
        assert_eq!(
            body["subsonic-response"]["error"]["code"],
            json!(50),
            "{route}"
        );
    }

    let body = body_of(subsonic(&fixture, "getPlaylist", &format!("&id={gym}")).await).await;
    let detail = &body["subsonic-response"]["playlist"];
    assert_eq!(detail["name"], json!("Gym Music"), "nothing changed");
    assert_eq!(detail["songCount"], json!(1), "nothing changed");
}

#[sqlx::test(migrator = "whio_db::MIGRATOR")]
async fn navidrome_radio_requires_auth_and_returns_empty_list(pool: PgPool) {
    let fixture = fixture(pool, PlaylistNaming::Flat).await;

    let unauth = fixture
        .app
        .clone()
        .oneshot(
            Request::builder()
                .uri("/compat/navidrome/api/radio")
                .header("x-request-id", support::TEST_REQUEST_ID)
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(unauth.status(), StatusCode::UNAUTHORIZED);

    let authed = send(&fixture, "GET", "/compat/navidrome/api/radio", None).await;
    assert_eq!(authed.status(), StatusCode::OK);
    assert_eq!(authed.headers()["x-total-count"], "0");
    assert_eq!(body_of(authed).await, json!([]));
}

#[sqlx::test(migrator = "whio_db::MIGRATOR")]
async fn disabled_managed_playlist_is_hidden_from_clients_and_search(pool: PgPool) {
    let fixture = fixture(pool, PlaylistNaming::Flat).await;
    let visible = create(&fixture, "Daily Mix 1", None).await;
    curate(&fixture, &visible, "Made for You", &["daily-mix"]).await;
    let orphan = create(&fixture, "Daily Mix 6", None).await;
    curate(&fixture, &orphan, "Made for You", &["daily-mix"]).await;

    sqlx::query("UPDATE managed_playlists SET enabled = FALSE WHERE playlist_id = $1")
        .bind(orphan.parse::<Uuid>().unwrap())
        .execute(&fixture.pool)
        .await
        .unwrap();

    let list_resp = send(&fixture, "GET", API, None).await;
    assert_eq!(list_resp.status(), StatusCode::OK);
    assert_eq!(names(&body_of(list_resp).await), vec!["Daily Mix 1"]);

    let search_resp = send(&fixture, "GET", &format!("{API}?q=daily"), None).await;
    assert_eq!(search_resp.status(), StatusCode::OK);
    assert_eq!(names(&body_of(search_resp).await), vec!["Daily Mix 1"]);

    let sub_resp = body_of(subsonic(&fixture, "getPlaylists", "").await).await;
    let sub_list = sub_resp["subsonic-response"]["playlists"]["playlist"]
        .as_array()
        .unwrap();
    assert_eq!(names(&json!(sub_list)), vec!["Daily Mix 1"]);
}

#[sqlx::test(migrator = "whio_db::MIGRATOR")]
async fn navidrome_song_search_boosts_tracks_from_matching_managed_playlist(pool: PgPool) {
    let fixture = fixture(pool, PlaylistNaming::Flat).await;
    let gym = create(&fixture, "Gym Music", None).await;
    let push_it = track(&fixture, "Push It").await;
    let _literal = track(&fixture, "Best Gym Music Mix").await;

    let add = send(
        &fixture,
        "POST",
        &format!("{API}/{gym}/tracks"),
        Some(json!({"ids": [push_it.to_string()]})),
    )
    .await;
    assert_eq!(add.status(), StatusCode::OK);
    curate(&fixture, &gym, "Moods", &["gym", "workout"]).await;

    let response = send(
        &fixture,
        "GET",
        "/compat/navidrome/api/song?_start=0&_end=20&title=gym%20music",
        None,
    )
    .await;
    assert_eq!(response.status(), StatusCode::OK);
    assert_eq!(response.headers()["x-total-count"], "2");
    let songs = body_of(response).await;
    let titles: Vec<&str> = songs
        .as_array()
        .unwrap()
        .iter()
        .map(|s| s["title"].as_str().unwrap())
        .collect();
    assert_eq!(titles, vec!["Push It", "Best Gym Music Mix"]);
}

#[sqlx::test(migrator = "whio_db::MIGRATOR")]
async fn daily_mix_reprovision_syncs_metadata_and_hides_excess_mixes(pool: PgPool) {
    let fixture = fixture(pool.clone(), PlaylistNaming::Flat).await;
    let store: Arc<dyn ManagedPlaylistStore> = Arc::new(PostgresManagedPlaylistStore::new(pool));
    let service = ManagedPlaylistService::new(store, whio_platform::clock::Clock::system());
    let now = chrono::DateTime::from_timestamp(1_700_000_000, 0).unwrap();

    let make_mix = |idx: usize, comment: &str, tags: &[&str], cluster: &str| {
        ManagedPlaylistProvision::new(
            fixture.owner_id,
            &format!("Daily Mix {idx}"),
            Some(comment),
            false,
            &format!("daily_mix_{idx}"),
            ManagedPlaylistKind::DailyMix,
            Some("Made for You"),
            &tags.iter().map(|s| (*s).to_owned()).collect::<Vec<_>>(),
            json!({ "cluster_id": cluster }),
            86_400,
            now,
            true,
        )
        .unwrap()
    };

    let mix1 = service
        .provision(&make_mix(1, "Old 1", &["old"], "c1"))
        .await
        .unwrap();
    let mix2 = service
        .provision(&make_mix(2, "Old 2", &["old"], "c2"))
        .await
        .unwrap();

    let pruned = service
        .disable_excess_daily_mixes(fixture.owner_id, 1)
        .await
        .unwrap();
    assert_eq!(pruned, 1);

    let updated1 = service
        .provision(&make_mix(1, "Fresh Pop: Artist A", &["pop"], "c1_v2"))
        .await
        .unwrap();
    assert_eq!(updated1.playlist_id, mix1.playlist_id);
    assert_eq!(updated1.comment.as_deref(), Some("Fresh Pop: Artist A"));
    assert_eq!(updated1.tags.as_slice(), &["pop".to_owned()]);
    assert_eq!(updated1.source_spec, json!({ "cluster_id": "c1_v2" }));
    assert!(
        !service
            .find(&mix2.playlist_id)
            .await
            .unwrap()
            .unwrap()
            .enabled
    );

    let list_resp = send(&fixture, "GET", API, None).await;
    assert_eq!(list_resp.status(), StatusCode::OK);
    let body = body_of(list_resp).await;
    assert_eq!(names(&body), vec!["Daily Mix 1"]);
    assert_eq!(body[0]["comment"], json!("Fresh Pop: Artist A"));
}
