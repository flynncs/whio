//! A signed-in user manages their own app logins and sessions, and nothing
//! else gets at those routes.

use std::sync::Arc;

use axum::{
    Router,
    body::{Body, to_bytes},
    http::{Request, StatusCode, header},
};
use base64::Engine;
use base64::engine::general_purpose::STANDARD_NO_PAD;
use serde_json::{Value, json};
use sqlx::PgPool;
use tower::ServiceExt;
use whio_core::{
    app::AppState,
    features::{
        auth::{
            app_logins::{self, Facade, test_support::database_access},
            sessions,
            users::{self, LoginThrottleConfig, domain::UserId, secrets::CredentialKey},
        },
        playback::PlaybackProvider,
    },
    integrations::ytm::playback::YtmPlayback,
};

use crate::support::{self, StorePorts};

fn key() -> CredentialKey {
    CredentialKey::from_base64(&STANDARD_NO_PAD.encode([9u8; 32])).unwrap()
}

struct Fixture {
    app: Router,
    pool: PgPool,
    flynn: UserId,
    guest: UserId,
}

impl Fixture {
    async fn session(&self, user: UserId) -> String {
        sessions::service(self.pool.clone())
            .start_session(user, None)
            .await
            .unwrap()
            .expose()
            .to_owned()
    }
}

async fn fixture(pool: PgPool) -> Fixture {
    let users = users::provision(pool.clone());
    let flynn = UserId::from_uuid(users.create_user("flynn", "Flynn").await.unwrap());
    users.assign_admin("flynn").await.unwrap();
    let guest = UserId::from_uuid(users.create_user("guest", "Guest").await.unwrap());

    let access = database_access(pool.clone(), key(), LoginThrottleConfig::default());
    let ports = StorePorts::new(pool.clone());
    let (search, library) = ports.bare_catalogue();
    let playback = ports.streaming(vec![
        Arc::new(YtmPlayback::disabled()) as Arc<dyn PlaybackProvider>
    ]);
    let state = AppState::new(access, search, library, playback)
        .with_facade_accounts(app_logins::provision(pool.clone()));
    Fixture {
        app: whio_core::app::router(state),
        pool,
        flynn,
        guest,
    }
}

struct Reply {
    status: StatusCode,
    set_cookie: Option<String>,
    body: Value,
}

async fn call(
    app: &Router,
    method: &str,
    uri: &str,
    session: Option<&str>,
    body: Option<Value>,
) -> Reply {
    let mut builder = Request::builder()
        .method(method)
        .uri(uri)
        .header("host", "whio.test")
        .header("x-request-id", support::TEST_REQUEST_ID);
    if let Some(session) = session {
        builder = builder.header(header::COOKIE, format!("whio_session={session}"));
    }
    let request = match body {
        Some(body) => builder
            .header(header::CONTENT_TYPE, "application/json")
            .body(Body::from(body.to_string())),
        None => builder.body(Body::empty()),
    }
    .unwrap();
    let response = app.clone().oneshot(request).await.unwrap();
    let status = response.status();
    let set_cookie = response
        .headers()
        .get(header::SET_COOKIE)
        .map(|value| value.to_str().unwrap().to_owned());
    let bytes = to_bytes(response.into_body(), 65536).await.unwrap();
    Reply {
        status,
        set_cookie,
        body: serde_json::from_slice(&bytes).unwrap_or(Value::Null),
    }
}

/// Whether `username`/`password` opens a facade's ping.
async fn opens(app: &Router, root: &str, username: &str, password: &str) -> bool {
    let reply = call(
        app,
        "GET",
        &format!("{root}/ping.view?u={username}&p={password}&v=1.16.1&c=test&f=json"),
        None,
        None,
    )
    .await;
    reply.body["subsonic-response"]["status"] == json!("ok")
}

#[sqlx::test(migrator = "whio_db::MIGRATOR")]
async fn an_account_is_created_rotated_and_revoked_from_settings(pool: PgPool) {
    let f = fixture(pool).await;
    let session = f.session(f.flynn).await;
    let accounts = "/api/v1/me/facade-accounts";

    let created = call(
        &f.app,
        "POST",
        accounts,
        Some(&session),
        Some(json!({"facade": "navidrome", "username": "flynn.phone", "label": "  navibeat  "})),
    )
    .await;
    assert_eq!(created.status, StatusCode::CREATED, "{}", created.body);
    let account = &created.body["account"];
    assert_eq!(account["facade"], json!("navidrome"));
    assert_eq!(account["username"], json!("flynn.phone"));
    assert_eq!(account["label"], json!("navibeat"));
    assert_eq!(account["migrated"], json!(false));
    let id = account["id"].as_str().unwrap().to_owned();
    let first = created.body["password"].as_str().unwrap().to_owned();

    let root = "/compat/navidrome/rest";
    assert!(opens(&f.app, root, "flynn.phone", &first).await);
    assert!(!opens(&f.app, "/rest", "flynn.phone", &first).await);

    let listed = call(&f.app, "GET", accounts, Some(&session), None).await;
    assert_eq!(listed.body.as_array().unwrap().len(), 1);
    assert_eq!(listed.body.as_array().unwrap().len(), 1);
    assert_eq!(listed.body[0]["id"], json!(id));
    assert!(listed.body[0].get("password").is_none());

    let rotated = call(
        &f.app,
        "POST",
        &format!("{accounts}/{id}/password"),
        Some(&session),
        None,
    )
    .await;
    assert_eq!(rotated.status, StatusCode::OK, "{}", rotated.body);
    let second = rotated.body["password"].as_str().unwrap().to_owned();
    assert_ne!(first, second);
    assert!(!opens(&f.app, root, "flynn.phone", &first).await);
    assert!(opens(&f.app, root, "flynn.phone", &second).await);

    let revoked = call(
        &f.app,
        "DELETE",
        &format!("{accounts}/{id}"),
        Some(&session),
        None,
    )
    .await;
    assert_eq!(revoked.status, StatusCode::NO_CONTENT);
    assert!(!opens(&f.app, root, "flynn.phone", &second).await);
    let listed = call(&f.app, "GET", accounts, Some(&session), None).await;
    assert_eq!(listed.body, json!([]));

    let again = call(
        &f.app,
        "DELETE",
        &format!("{accounts}/{id}"),
        Some(&session),
        None,
    )
    .await;
    assert_eq!(again.status, StatusCode::NOT_FOUND);
}

#[sqlx::test(migrator = "whio_db::MIGRATOR")]
async fn bad_requests_are_named(pool: PgPool) {
    let f = fixture(pool).await;
    let session = f.session(f.flynn).await;
    let create = |body: Value| {
        call(
            &f.app,
            "POST",
            "/api/v1/me/facade-accounts",
            Some(&session),
            Some(body),
        )
    };

    let reply = create(json!({"facade": "subsonic", "username": "has space"})).await;
    assert_eq!(reply.status, StatusCode::BAD_REQUEST);
    assert_eq!(reply.body["code"], json!("invalid_username"));

    let reply = create(json!({"facade": "subsonic", "username": "ok", "label": " "})).await;
    assert_eq!(reply.body["code"], json!("invalid_label"));

    let reply = create(json!({"facade": "jellyfin", "username": "ok"})).await;
    assert_eq!(reply.body["code"], json!("invalid_request"));

    let reply = create(json!({"facade": "subsonic", "username": "taken"})).await;
    assert_eq!(reply.status, StatusCode::CREATED);
    assert_eq!(
        reply.body["account"]["label"],
        json!("taken"),
        "label defaults to the username"
    );
    let reply = create(json!({"facade": "subsonic", "username": "TAKEN"})).await;
    assert_eq!(reply.status, StatusCode::CONFLICT);
    assert_eq!(reply.body["code"], json!("username_taken"));
    let reply = create(json!({"facade": "navidrome", "username": "taken"})).await;
    assert_eq!(
        reply.status,
        StatusCode::CREATED,
        "names are unique per facade only"
    );
}

#[sqlx::test(migrator = "whio_db::MIGRATOR")]
async fn nobody_else_can_touch_your_accounts(pool: PgPool) {
    let f = fixture(pool).await;
    let issued = app_logins::provision(f.pool.clone())
        .create_account(&key(), "flynn", Facade::Subsonic, "flynn-sub", "mine")
        .await
        .unwrap();
    let id = issued.account_id;
    let guest = f.session(f.guest).await;

    let listed = call(
        &f.app,
        "GET",
        "/api/v1/me/facade-accounts",
        Some(&guest),
        None,
    )
    .await;
    assert_eq!(listed.body, json!([]));
    for (method, uri) in [
        ("POST", format!("/api/v1/me/facade-accounts/{id}/password")),
        ("DELETE", format!("/api/v1/me/facade-accounts/{id}")),
    ] {
        let reply = call(&f.app, method, &uri, Some(&guest), None).await;
        assert_eq!(reply.status, StatusCode::NOT_FOUND, "{method} {uri}");
    }
    assert!(opens(&f.app, "/rest", "flynn-sub", &issued.secret).await);

    // a facade login is not a way in, not even through the query bridge
    // that older native routes still accept
    let bridged = format!(
        "/api/v1/me/facade-accounts?u=flynn-sub&p={}&v=1.16.1&c=test",
        issued.secret
    );
    let reply = call(&f.app, "GET", &bridged, None, None).await;
    assert_eq!(reply.status, StatusCode::UNAUTHORIZED);
    let reply = call(&f.app, "GET", "/api/v1/me/sessions", None, None).await;
    assert_eq!(reply.status, StatusCode::UNAUTHORIZED);
}

#[sqlx::test(migrator = "whio_db::MIGRATOR")]
async fn sessions_are_listed_and_ended(pool: PgPool) {
    let f = fixture(pool).await;
    let laptop = f.session(f.flynn).await;
    let phone = f.session(f.flynn).await;
    let guest = f.session(f.guest).await;

    let listed = call(&f.app, "GET", "/api/v1/me/sessions", Some(&laptop), None).await;
    assert_eq!(listed.status, StatusCode::OK);
    let sessions = listed.body.as_array().unwrap();
    assert_eq!(sessions.len(), 2, "only your own");
    assert_eq!(
        sessions
            .iter()
            .filter(|s| s["current"] == json!(true))
            .count(),
        1
    );
    let phone_id = sessions
        .iter()
        .find(|s| s["current"] == json!(false))
        .unwrap()["id"]
        .as_str()
        .unwrap()
        .to_owned();

    // someone else's session is not yours to end
    let reply = call(
        &f.app,
        "DELETE",
        &format!("/api/v1/me/sessions/{phone_id}"),
        Some(&guest),
        None,
    )
    .await;
    assert_eq!(reply.status, StatusCode::NOT_FOUND);

    let reply = call(
        &f.app,
        "DELETE",
        &format!("/api/v1/me/sessions/{phone_id}"),
        Some(&laptop),
        None,
    )
    .await;
    assert_eq!(reply.status, StatusCode::NO_CONTENT);
    assert!(
        reply.set_cookie.is_none(),
        "ending another session keeps yours"
    );
    let reply = call(&f.app, "GET", "/api/v1/me", Some(&phone), None).await;
    assert_eq!(reply.status, StatusCode::UNAUTHORIZED);

    let tablet = f.session(f.flynn).await;
    let reply = call(&f.app, "DELETE", "/api/v1/me/sessions", Some(&laptop), None).await;
    assert_eq!(reply.status, StatusCode::OK);
    assert_eq!(reply.body, json!({"ended": 1}));
    let reply = call(&f.app, "GET", "/api/v1/me", Some(&tablet), None).await;
    assert_eq!(reply.status, StatusCode::UNAUTHORIZED);
    let reply = call(&f.app, "GET", "/api/v1/me", Some(&guest), None).await;
    assert_eq!(reply.status, StatusCode::OK, "other users keep theirs");

    let current = call(&f.app, "GET", "/api/v1/me/sessions", Some(&laptop), None)
        .await
        .body[0]["id"]
        .as_str()
        .unwrap()
        .to_owned();
    let reply = call(
        &f.app,
        "DELETE",
        &format!("/api/v1/me/sessions/{current}"),
        Some(&laptop),
        None,
    )
    .await;
    assert_eq!(reply.status, StatusCode::NO_CONTENT);
    assert!(reply.set_cookie.unwrap().starts_with("whio_session=;"));
    let reply = call(&f.app, "GET", "/api/v1/me", Some(&laptop), None).await;
    assert_eq!(reply.status, StatusCode::UNAUTHORIZED);
}

#[sqlx::test(migrator = "whio_db::MIGRATOR")]
async fn cross_origin_writes_are_refused(pool: PgPool) {
    let f = fixture(pool).await;
    let session = f.session(f.flynn).await;
    let request = Request::builder()
        .method("POST")
        .uri("/api/v1/me/facade-accounts")
        .header("host", "whio.test")
        .header("origin", "https://evil.test")
        .header(header::COOKIE, format!("whio_session={session}"))
        .header(header::CONTENT_TYPE, "application/json")
        .body(Body::from(
            json!({"facade": "subsonic", "username": "x"}).to_string(),
        ))
        .unwrap();
    let response = f.app.clone().oneshot(request).await.unwrap();
    assert_eq!(response.status(), StatusCode::FORBIDDEN);
    let count: (i64,) = sqlx::query_as("SELECT count(*) FROM facade_accounts")
        .fetch_one(&f.pool)
        .await
        .unwrap();
    assert_eq!(count.0, 0);
}

#[sqlx::test(migrator = "whio_db::MIGRATOR")]
async fn the_contract_is_served(pool: PgPool) {
    let f = fixture(pool).await;
    let reply = call(&f.app, "GET", "/api/v1/openapi.json", None, None).await;
    assert_eq!(reply.status, StatusCode::OK);
    assert_eq!(
        reply.body,
        serde_json::from_str::<Value>(include_str!(
            "../../../../contracts/whio-api-v1.openapi.json"
        ))
        .unwrap()
    );
}
