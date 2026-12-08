//! Native sign-in end to end, against a fake OpenID Connect provider.

use std::{
    collections::HashMap,
    sync::{Arc, Mutex},
};

use axum::{
    Form, Json, Router,
    body::{Body, to_bytes},
    extract::State,
    http::{HeaderMap, Request, StatusCode, header},
    routing::{get, post},
};
use base64::Engine;
use base64::engine::general_purpose::STANDARD_NO_PAD;
use chrono::{Duration, Utc};
use openidconnect::{
    Audience, EmptyAdditionalClaims, IssuerUrl, JsonWebKeyId, Nonce, PrivateSigningKey,
    StandardClaims, SubjectIdentifier,
    core::{CoreIdToken, CoreIdTokenClaims, CoreJwsSigningAlgorithm, CoreRsaPrivateSigningKey},
};
use reqwest::Url;
use serde_json::{Value, json};
use sqlx::PgPool;
use tower::ServiceExt;
use whio_core::{
    app::AppState,
    features::{
        auth::{
            app_logins::test_support::database_access,
            sessions::{self, OidcLogin},
            users::{self, LoginThrottleConfig, secrets::CredentialKey},
        },
        playback::PlaybackProvider,
    },
    integrations::ytm::playback::YtmPlayback,
};
use whio_oidc::{Config, OidcClient};
use whio_platform::clock::Clock;

use crate::support::{self, StorePorts};

const CLIENT_ID: &str = "whio-test";
const SIGNING_KEY: &str = include_str!("support/oidc_test_key.pem");
const ROTATED_SIGNING_KEY: &str = include_str!("support/oidc_test_key_rotated.pem");

/// What the fake provider will put in the ID token for an issued code.
#[derive(Clone)]
struct Grant {
    subject: String,
    nonce: String,
}

#[derive(Clone)]
struct Provider {
    issuer: String,
    grants: Arc<Mutex<HashMap<String, Grant>>>,
    rotated: Arc<std::sync::atomic::AtomicBool>,
}

impl Provider {
    fn signing_key(&self) -> CoreRsaPrivateSigningKey {
        let (pem, kid) = if self.rotated.load(std::sync::atomic::Ordering::SeqCst) {
            (ROTATED_SIGNING_KEY, "rotated")
        } else {
            (SIGNING_KEY, "test")
        };
        CoreRsaPrivateSigningKey::from_pem(pem, Some(JsonWebKeyId::new(kid.to_owned())))
            .expect("test signing key")
    }
}

async fn discovery(State(provider): State<Provider>) -> Json<Value> {
    let base = &provider.issuer;
    Json(json!({
        "issuer": base,
        "authorization_endpoint": format!("{base}/authorize"),
        "token_endpoint": format!("{base}/token"),
        "jwks_uri": format!("{base}/jwks"),
        "response_types_supported": ["code"],
        "subject_types_supported": ["public"],
        "id_token_signing_alg_values_supported": ["RS256"],
    }))
}

async fn jwks(State(provider): State<Provider>) -> Json<Value> {
    Json(json!({ "keys": [provider.signing_key().as_verification_key()] }))
}

async fn token(
    State(provider): State<Provider>,
    Form(form): Form<HashMap<String, String>>,
) -> Result<Json<Value>, StatusCode> {
    if form
        .get("code_verifier")
        .is_none_or(|verifier| verifier.is_empty())
    {
        return Err(StatusCode::BAD_REQUEST);
    }
    let grant = form
        .get("code")
        .and_then(|code| provider.grants.lock().unwrap().remove(code))
        .ok_or(StatusCode::BAD_REQUEST)?;
    let claims = CoreIdTokenClaims::new(
        IssuerUrl::new(provider.issuer.clone()).unwrap(),
        vec![Audience::new(CLIENT_ID.to_owned())],
        Utc::now() + Duration::minutes(5),
        Utc::now(),
        StandardClaims::new(SubjectIdentifier::new(grant.subject)),
        EmptyAdditionalClaims {},
    )
    .set_nonce(Some(Nonce::new(grant.nonce)));
    let id_token = CoreIdToken::new(
        claims,
        &provider.signing_key(),
        CoreJwsSigningAlgorithm::RsaSsaPkcs1V15Sha256,
        None,
        None,
    )
    .unwrap();
    Ok(Json(json!({
        "access_token": "unused",
        "token_type": "Bearer",
        "expires_in": 300,
        "id_token": id_token.to_string(),
    })))
}

async fn start_provider() -> Provider {
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let provider = Provider {
        issuer: format!("http://{}", listener.local_addr().unwrap()),
        grants: Arc::default(),
        rotated: Arc::default(),
    };
    let app = Router::new()
        .route("/.well-known/openid-configuration", get(discovery))
        .route("/jwks", get(jwks))
        .route("/token", post(token))
        .with_state(provider.clone());
    tokio::spawn(async move { axum::serve(listener, app).await.unwrap() });
    provider
}

struct Fixture {
    app: Router,
    provider: Provider,
    pool: PgPool,
}

async fn fixture(pool: PgPool) -> Fixture {
    let provider = start_provider().await;
    let key = CredentialKey::from_base64(&STANDARD_NO_PAD.encode([5u8; 32])).unwrap();
    let access = database_access(pool.clone(), key.clone(), LoginThrottleConfig::default());
    let login = OidcLogin::new(
        OidcClient::new(Config {
            issuer_url: provider.issuer.clone(),
            client_id: CLIENT_ID.to_owned(),
            client_secret: "client-secret".to_owned(),
            public_url: Url::parse("http://whio.test/").unwrap(),
        }),
        key,
        Arc::clone(&access.native),
        Clock::system(),
    );
    let ports = StorePorts::new(pool.clone());
    let (search, library) = ports.bare_catalogue();
    let playback = ports.streaming(vec![
        Arc::new(YtmPlayback::disabled()) as Arc<dyn PlaybackProvider>
    ]);
    let state = AppState::new(access, search, library, playback).with_oidc_login(Arc::new(login));

    let users = users::provision(pool.clone());
    users.create_user("flynn", "Flynn").await.unwrap();
    users.assign_admin("flynn").await.unwrap();
    users.create_user("guest", "Guest").await.unwrap();
    sessions::service(pool.clone())
        .link("flynn", &provider.issuer, "sub-flynn")
        .await
        .unwrap();

    Fixture {
        app: whio_core::app::router(state),
        provider,
        pool,
    }
}

struct Reply {
    status: StatusCode,
    headers: HeaderMap,
    body: String,
}

impl Reply {
    fn cookie(&self, name: &str) -> Option<String> {
        self.headers
            .get_all(header::SET_COOKIE)
            .iter()
            .filter_map(|value| value.to_str().ok())
            .find_map(|value| {
                let (pair, _) = value.split_once(';').unwrap_or((value, ""));
                let (key, val) = pair.split_once('=')?;
                (key == name).then(|| val.to_owned())
            })
    }

    /// The per-attempt sign-in state cookie, as (name, value).
    fn login_cookie(&self) -> Option<(String, String)> {
        self.headers
            .get_all(header::SET_COOKIE)
            .iter()
            .filter_map(|value| value.to_str().ok())
            .find_map(|value| {
                let (pair, _) = value.split_once(';').unwrap_or((value, ""));
                let (key, val) = pair.split_once('=')?;
                key.starts_with("whio_oidc_")
                    .then(|| (key.to_owned(), val.to_owned()))
            })
    }

    fn location(&self) -> &str {
        self.headers[header::LOCATION].to_str().unwrap()
    }

    fn json(&self) -> Value {
        serde_json::from_str(&self.body).unwrap()
    }
}

async fn send(app: &Router, request: Request<Body>) -> Reply {
    let response = app.clone().oneshot(request).await.unwrap();
    let status = response.status();
    let headers = response.headers().clone();
    let body = to_bytes(response.into_body(), 65536).await.unwrap();
    Reply {
        status,
        headers,
        body: String::from_utf8_lossy(&body).into_owned(),
    }
}

fn request(method: &str, uri: &str, cookies: &[(&str, &str)]) -> Request<Body> {
    let mut builder = Request::builder()
        .method(method)
        .uri(uri)
        .header("host", "whio.test")
        .header("x-request-id", support::TEST_REQUEST_ID);
    if !cookies.is_empty() {
        let cookie = cookies
            .iter()
            .map(|(name, value)| format!("{name}={value}"))
            .collect::<Vec<_>>()
            .join("; ");
        builder = builder.header(header::COOKIE, cookie);
    }
    builder.body(Body::empty()).unwrap()
}

/// Starts a sign-in and plays the provider's part for `subject`: returns the
/// callback query and the login cookie.
async fn authorize(f: &Fixture, subject: &str, return_to: &str) -> (String, (String, String)) {
    let reply = send(
        &f.app,
        request("GET", &format!("/auth/login?return_to={return_to}"), &[]),
    )
    .await;
    assert_eq!(reply.status, StatusCode::SEE_OTHER, "{}", reply.body);
    let location = Url::parse(reply.location()).unwrap();
    assert!(
        location
            .as_str()
            .starts_with(&format!("{}/authorize", f.provider.issuer))
    );
    let params: HashMap<_, _> = location.query_pairs().into_owned().collect();
    assert_eq!(params["client_id"], CLIENT_ID);
    assert_eq!(params["redirect_uri"], "http://whio.test/auth/callback");
    assert_eq!(params["code_challenge_method"], "S256");
    let code = format!("code-{subject}-{}", &params["state"][..8]);
    f.provider.grants.lock().unwrap().insert(
        code.clone(),
        Grant {
            subject: subject.to_owned(),
            nonce: params["nonce"].clone(),
        },
    );
    (
        format!("code={code}&state={}", params["state"]),
        reply.login_cookie().expect("login cookie"),
    )
}

async fn sign_in(f: &Fixture, subject: &str) -> Reply {
    let (query, login_cookie) = authorize(f, subject, "/library").await;
    send(
        &f.app,
        request(
            "GET",
            &format!("/auth/callback?{query}"),
            &[(login_cookie.0.as_str(), login_cookie.1.as_str())],
        ),
    )
    .await
}

#[sqlx::test(migrator = "whio_db::MIGRATOR")]
async fn a_linked_identity_signs_in_and_out(pool: PgPool) {
    let f = fixture(pool).await;

    let reply = sign_in(&f, "sub-flynn").await;
    assert_eq!(reply.status, StatusCode::SEE_OTHER, "{}", reply.body);
    assert_eq!(reply.location(), "/library");
    let session = reply.cookie("whio_session").expect("session cookie");
    assert_eq!(
        reply.login_cookie().map(|(_, value)| value).as_deref(),
        Some("")
    );
    let set_cookie = reply.headers.get_all(header::SET_COOKIE);
    assert!(
        set_cookie
            .iter()
            .any(|value| value.to_str().unwrap().contains("HttpOnly; SameSite=Lax"))
    );

    let me = send(
        &f.app,
        request("GET", "/api/v1/me", &[("whio_session", &session)]),
    )
    .await;
    assert_eq!(me.status, StatusCode::OK, "{}", me.body);
    assert_eq!(me.json()["username"], json!("flynn"));
    assert_eq!(me.json()["role"], json!("admin"));

    let stored: (i64,) =
        sqlx::query_as("SELECT count(*) FROM web_sessions WHERE token_digest = $1")
            .bind(&whio_core::features::auth::users::secrets::lookup_digest(&session)[..])
            .fetch_one(&f.pool)
            .await
            .unwrap();
    assert_eq!(stored.0, 1, "only the digest is stored");

    let out = send(
        &f.app,
        request("POST", "/auth/logout", &[("whio_session", &session)]),
    )
    .await;
    assert_eq!(out.status, StatusCode::NO_CONTENT);
    assert_eq!(out.cookie("whio_session").as_deref(), Some(""));

    let me = send(
        &f.app,
        request("GET", "/api/v1/me", &[("whio_session", &session)]),
    )
    .await;
    assert_eq!(me.status, StatusCode::UNAUTHORIZED);
}

#[sqlx::test(migrator = "whio_db::MIGRATOR")]
async fn an_unlinked_identity_is_told_how_to_get_linked(pool: PgPool) {
    let f = fixture(pool).await;

    let reply = sign_in(&f, "sub-stranger").await;
    assert_eq!(reply.status, StatusCode::FORBIDDEN);
    assert!(reply.cookie("whio_session").is_none());
    assert!(reply.body.contains("whio-cli link-identity"));
    assert!(reply.body.contains("sub-stranger"));

    sessions::service(f.pool.clone())
        .link("guest", &f.provider.issuer, "sub-stranger")
        .await
        .unwrap();
    let reply = sign_in(&f, "sub-stranger").await;
    let session = reply.cookie("whio_session").expect("session after linking");
    let me = send(
        &f.app,
        request("GET", "/api/v1/me", &[("whio_session", &session)]),
    )
    .await;
    assert_eq!(me.json()["username"], json!("guest"));
    assert_eq!(me.json()["role"], json!("member"));
}

#[sqlx::test(migrator = "whio_db::MIGRATOR")]
async fn a_callback_without_its_login_cookie_or_state_is_refused(pool: PgPool) {
    let f = fixture(pool).await;

    let (query, login_cookie) = authorize(&f, "sub-flynn", "/").await;
    let missing_cookie = send(
        &f.app,
        request("GET", &format!("/auth/callback?{query}"), &[]),
    )
    .await;
    assert_eq!(missing_cookie.status, StatusCode::BAD_REQUEST);

    let forged = query.replace("state=", "state=x");
    let wrong_state = send(
        &f.app,
        request(
            "GET",
            &format!("/auth/callback?{forged}"),
            &[(login_cookie.0.as_str(), login_cookie.1.as_str())],
        ),
    )
    .await;
    assert_eq!(wrong_state.status, StatusCode::BAD_REQUEST);
    assert!(wrong_state.cookie("whio_session").is_none());

    let cancelled = send(
        &f.app,
        request("GET", "/auth/callback?error=access_denied", &[]),
    )
    .await;
    assert_eq!(cancelled.status, StatusCode::UNAUTHORIZED);
}

#[sqlx::test(migrator = "whio_db::MIGRATOR")]
async fn a_token_for_another_sign_in_attempt_is_rejected(pool: PgPool) {
    let f = fixture(pool).await;

    let (query, login_cookie) = authorize(&f, "sub-flynn", "/").await;
    // the provider answers with a nonce from some other attempt
    for grant in f.provider.grants.lock().unwrap().values_mut() {
        grant.nonce = "replayed".to_owned();
    }
    let reply = send(
        &f.app,
        request(
            "GET",
            &format!("/auth/callback?{query}"),
            &[(login_cookie.0.as_str(), login_cookie.1.as_str())],
        ),
    )
    .await;
    assert_eq!(reply.status, StatusCode::UNAUTHORIZED);
    assert!(reply.cookie("whio_session").is_none());
}

#[sqlx::test(migrator = "whio_db::MIGRATOR")]
async fn return_to_never_leaves_the_site(pool: PgPool) {
    let f = fixture(pool).await;
    let (query, login_cookie) = authorize(&f, "sub-flynn", "//evil.test/x").await;
    let reply = send(
        &f.app,
        request(
            "GET",
            &format!("/auth/callback?{query}"),
            &[(login_cookie.0.as_str(), login_cookie.1.as_str())],
        ),
    )
    .await;
    assert_eq!(reply.location(), "/");
}

#[sqlx::test(migrator = "whio_db::MIGRATOR")]
async fn a_provider_key_rotation_heals_at_the_next_sign_in(pool: PgPool) {
    let f = fixture(pool).await;
    assert!(
        sign_in(&f, "sub-flynn")
            .await
            .cookie("whio_session")
            .is_some()
    );

    f.provider
        .rotated
        .store(true, std::sync::atomic::Ordering::SeqCst);
    let reply = sign_in(&f, "sub-flynn").await;
    assert_eq!(reply.status, StatusCode::SEE_OTHER, "{}", reply.body);
    assert!(reply.cookie("whio_session").is_some());
}

#[sqlx::test(migrator = "whio_db::MIGRATOR")]
async fn a_non_ascii_return_path_falls_back_home(pool: PgPool) {
    let f = fixture(pool).await;
    let (query, login_cookie) = authorize(&f, "sub-flynn", "/%C3%A9").await;
    let reply = send(
        &f.app,
        request(
            "GET",
            &format!("/auth/callback?{query}"),
            &[(login_cookie.0.as_str(), login_cookie.1.as_str())],
        ),
    )
    .await;
    assert_eq!(reply.status, StatusCode::SEE_OTHER);
    assert_eq!(reply.location(), "/");
    assert!(reply.cookie("whio_session").is_some());
}

#[sqlx::test(migrator = "whio_db::MIGRATOR")]
async fn sign_ins_started_in_two_tabs_both_complete(pool: PgPool) {
    let f = fixture(pool).await;
    let (first_query, first_cookie) = authorize(&f, "sub-flynn", "/one").await;
    let (second_query, second_cookie) = authorize(&f, "sub-flynn", "/two").await;
    assert_ne!(first_cookie.0, second_cookie.0);
    let both = [
        (first_cookie.0.as_str(), first_cookie.1.as_str()),
        (second_cookie.0.as_str(), second_cookie.1.as_str()),
    ];
    for (query, expected) in [(first_query, "/one"), (second_query, "/two")] {
        let reply = send(
            &f.app,
            request("GET", &format!("/auth/callback?{query}"), &both),
        )
        .await;
        assert_eq!(reply.location(), expected);
        assert!(reply.cookie("whio_session").is_some());
    }
}

#[sqlx::test(migrator = "whio_db::MIGRATOR")]
async fn cookie_authenticated_writes_must_be_same_origin(pool: PgPool) {
    let f = fixture(pool).await;
    let session = sign_in(&f, "sub-flynn")
        .await
        .cookie("whio_session")
        .unwrap();

    let mut cross = request("POST", "/api/v1/listens", &[("whio_session", &session)]);
    cross
        .headers_mut()
        .insert("origin", "https://evil.test".parse().unwrap());
    let reply = send(&f.app, cross).await;
    assert_eq!(reply.status, StatusCode::FORBIDDEN);
    assert_eq!(reply.json()["code"], json!("cross_origin_request"));

    let mut logout = request("POST", "/auth/logout", &[("whio_session", &session)]);
    logout
        .headers_mut()
        .insert("origin", "https://evil.test".parse().unwrap());
    assert_eq!(send(&f.app, logout).await.status, StatusCode::FORBIDDEN);
    let me = send(
        &f.app,
        request("GET", "/api/v1/me", &[("whio_session", &session)]),
    )
    .await;
    assert_eq!(
        me.status,
        StatusCode::OK,
        "a refused logout leaves the session alone"
    );
}

#[sqlx::test(migrator = "whio_db::MIGRATOR")]
async fn a_new_sign_in_replaces_the_previous_session(pool: PgPool) {
    let f = fixture(pool).await;
    let first = sign_in(&f, "sub-flynn")
        .await
        .cookie("whio_session")
        .unwrap();

    let (query, login_cookie) = authorize(&f, "sub-flynn", "/").await;
    let second = send(
        &f.app,
        request(
            "GET",
            &format!("/auth/callback?{query}"),
            &[
                (login_cookie.0.as_str(), login_cookie.1.as_str()),
                ("whio_session", &first),
            ],
        ),
    )
    .await
    .cookie("whio_session")
    .unwrap();
    assert_ne!(first, second);

    let old = send(
        &f.app,
        request("GET", "/api/v1/me", &[("whio_session", &first)]),
    )
    .await;
    assert_eq!(old.status, StatusCode::UNAUTHORIZED);
    let new = send(
        &f.app,
        request("GET", "/api/v1/me", &[("whio_session", &second)]),
    )
    .await;
    assert_eq!(new.status, StatusCode::OK);
}

#[sqlx::test(migrator = "whio_db::MIGRATOR")]
async fn unlinking_ends_the_identitys_sessions(pool: PgPool) {
    let f = fixture(pool).await;
    let session = sign_in(&f, "sub-flynn")
        .await
        .cookie("whio_session")
        .unwrap();

    assert!(
        sessions::service(f.pool.clone())
            .unlink(&f.provider.issuer, "sub-flynn")
            .await
            .unwrap()
    );
    let me = send(
        &f.app,
        request("GET", "/api/v1/me", &[("whio_session", &session)]),
    )
    .await;
    assert_eq!(me.status, StatusCode::UNAUTHORIZED);
}

#[sqlx::test(migrator = "whio_db::MIGRATOR")]
async fn sign_in_routes_answer_not_found_when_unconfigured(pool: PgPool) {
    let access = database_access(
        pool.clone(),
        CredentialKey::from_base64(&STANDARD_NO_PAD.encode([5u8; 32])).unwrap(),
        LoginThrottleConfig::default(),
    );
    let ports = StorePorts::new(pool);
    let (search, library) = ports.bare_catalogue();
    let app = whio_core::app::router(AppState::new(
        access,
        search,
        library,
        ports.streaming(Vec::new()),
    ));
    let reply = send(&app, request("GET", "/auth/login", &[])).await;
    assert_eq!(reply.status, StatusCode::NOT_FOUND);
    assert_eq!(reply.json()["code"], json!("sign_in_not_configured"));
}
