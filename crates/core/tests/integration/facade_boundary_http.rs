//! Facade accounts are bound to one facade and never carry admin rights.

use std::sync::Arc;

use axum::{
    body::{Body, to_bytes},
    http::{Request, StatusCode},
};
use base64::Engine;
use base64::engine::general_purpose::STANDARD_NO_PAD;
use serde_json::{Value, json};
use sqlx::PgPool;
use tower::ServiceExt;
use whio_core::{
    features::{
        auth::{
            Access,
            app_logins::{self, Facade},
            users::{self, LoginThrottleConfig, secrets::CredentialKey},
        },
        playback::PlaybackProvider,
    },
    integrations::ytm::playback::YtmPlayback,
};

use crate::support::{self, StorePorts, router};

fn key() -> CredentialKey {
    CredentialKey::from_base64(&STANDARD_NO_PAD.encode([7u8; 32])).expect("valid key")
}

struct Fixture {
    app: axum::Router,
    subsonic_secret: String,
    navidrome_secret: String,
}

/// An admin native user `flynn` with a Subsonic account `flynn-sub` and a
/// Navidrome account `flynn-nd`, each with its own password.
async fn fixture(pool: PgPool) -> Fixture {
    let users = users::provision(pool.clone());
    users.create_user("flynn", "Flynn").await.unwrap();
    users.assign_admin("flynn").await.unwrap();

    let facades = app_logins::provision(pool.clone());
    let subsonic = facades
        .create_account(&key(), "flynn", Facade::Subsonic, "flynn-sub", "test")
        .await
        .unwrap();
    let navidrome = facades
        .create_account(&key(), "flynn", Facade::Navidrome, "flynn-nd", "test")
        .await
        .unwrap();

    let access: Access = app_logins::test_support::database_access(
        pool.clone(),
        key(),
        LoginThrottleConfig::default(),
    );
    let ports = StorePorts::new(pool.clone());
    let (search, library) = ports.bare_catalogue();
    let playback = ports.streaming(vec![
        Arc::new(YtmPlayback::disabled()) as Arc<dyn PlaybackProvider>
    ]);

    Fixture {
        app: router(access, search, library, playback),
        subsonic_secret: subsonic.secret,
        navidrome_secret: navidrome.secret,
    }
}

async fn send(app: &axum::Router, request: Request<Body>) -> (StatusCode, Value) {
    let response = app.clone().oneshot(request).await.unwrap();
    let status = response.status();
    let body = to_bytes(response.into_body(), 16384).await.unwrap();
    (status, serde_json::from_slice(&body).unwrap_or(Value::Null))
}

async fn get(app: &axum::Router, uri: &str) -> Value {
    let request = Request::builder()
        .uri(uri)
        .header("x-request-id", support::TEST_REQUEST_ID)
        .body(Body::empty())
        .unwrap();
    send(app, request).await.1
}

async fn login(app: &axum::Router, username: &str, password: &str) -> (StatusCode, Value) {
    let request = Request::builder()
        .method("POST")
        .uri("/compat/navidrome/auth/login")
        .header("content-type", "application/json")
        .header("x-request-id", support::TEST_REQUEST_ID)
        .body(Body::from(
            json!({"username": username, "password": password}).to_string(),
        ))
        .unwrap();
    send(app, request).await
}

fn status(body: &Value) -> &Value {
    &body["subsonic-response"]["status"]
}

fn error_code(body: &Value) -> &Value {
    &body["subsonic-response"]["error"]["code"]
}

#[sqlx::test(migrator = "whio_db::MIGRATOR")]
async fn a_subsonic_account_only_opens_the_subsonic_facade(pool: PgPool) {
    let f = fixture(pool).await;
    let auth = format!("u=flynn-sub&v=1.16.1&c=test&p={}", f.subsonic_secret);

    for root in ["/rest", "/compat/subsonic/rest"] {
        let body = get(&f.app, &format!("{root}/ping.view?{auth}")).await;
        assert_eq!(status(&body), &json!("ok"), "root: {root}");
    }

    let body = get(&f.app, &format!("/compat/navidrome/rest/ping.view?{auth}")).await;
    assert_eq!(error_code(&body), &json!(40));

    let (code, _) = login(&f.app, "flynn-sub", &f.subsonic_secret).await;
    assert_eq!(code, StatusCode::UNAUTHORIZED);
}

#[sqlx::test(migrator = "whio_db::MIGRATOR")]
async fn a_navidrome_account_only_opens_the_navidrome_facade(pool: PgPool) {
    let f = fixture(pool).await;
    let auth = format!("u=flynn-nd&v=1.16.1&c=test&p={}", f.navidrome_secret);

    let body = get(&f.app, &format!("/compat/navidrome/rest/ping.view?{auth}")).await;
    assert_eq!(status(&body), &json!("ok"));

    for root in ["/rest", "/compat/subsonic/rest"] {
        let body = get(&f.app, &format!("{root}/ping.view?{auth}")).await;
        assert_eq!(error_code(&body), &json!(40), "root: {root}");
    }

    let (code, body) = login(&f.app, "flynn-nd", &f.navidrome_secret).await;
    assert_eq!(code, StatusCode::OK);
    assert_eq!(body["username"], json!("flynn-nd"));
    assert_eq!(body["isAdmin"], json!(false));
}

#[sqlx::test(migrator = "whio_db::MIGRATOR")]
async fn the_native_username_is_not_a_facade_login(pool: PgPool) {
    let f = fixture(pool).await;
    let body = get(
        &f.app,
        &format!(
            "/rest/ping.view?u=flynn&v=1.16.1&c=test&p={}",
            f.subsonic_secret
        ),
    )
    .await;
    assert_eq!(error_code(&body), &json!(40));

    let (code, _) = login(&f.app, "flynn", &f.navidrome_secret).await;
    assert_eq!(code, StatusCode::UNAUTHORIZED);
}

#[sqlx::test(migrator = "whio_db::MIGRATOR")]
async fn get_user_reports_the_facade_account_without_admin(pool: PgPool) {
    let f = fixture(pool).await;
    let auth = format!("u=flynn-sub&v=1.16.1&c=test&p={}", f.subsonic_secret);

    let body = get(
        &f.app,
        &format!("/rest/getUser.view?{auth}&username=FLYNN-SUB"),
    )
    .await;
    let user = &body["subsonic-response"]["user"];
    assert_eq!(user["username"], json!("flynn-sub"));
    assert_eq!(user["adminRole"], json!(false));

    let body = get(&f.app, &format!("/rest/getUser.view?{auth}&username=flynn")).await;
    assert_eq!(status(&body), &json!("failed"));
}
