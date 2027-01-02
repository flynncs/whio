use axum::{
    Router,
    body::{Body, to_bytes},
    http::{Request, StatusCode, header},
};
use sqlx::PgPool;
use tower::ServiceExt;
use whio_api::AppState;

use crate::support::{credentials, services};

fn app_with_web(pool: PgPool, dir: Option<std::path::PathBuf>) -> Router {
    let access = credentials::access_for_pool(pool.clone(), credentials::test_credential_key());
    let (search, library, playback) = services(pool, vec![]);
    whio_api::router(AppState::new(access, search, library, playback).with_web_dir(dir))
}

struct WebDir(std::path::PathBuf);

impl Drop for WebDir {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

fn web_dir() -> WebDir {
    let dir = std::env::temp_dir().join(format!("whio-web-{}", uuid::Uuid::now_v7()));
    std::fs::create_dir_all(dir.join("assets")).unwrap();
    std::fs::write(dir.join("index.html"), "<!doctype html><div id=root></div>").unwrap();
    std::fs::write(dir.join("assets/index-abc.js"), "console.log(1)").unwrap();
    WebDir(dir)
}

async fn get(app: &Router, uri: &str) -> (StatusCode, Option<String>, Option<String>, String) {
    let response = app
        .clone()
        .oneshot(Request::builder().uri(uri).body(Body::empty()).unwrap())
        .await
        .unwrap();
    let status = response.status();
    let header = |name| {
        response
            .headers()
            .get(name)
            .map(|v: &header::HeaderValue| v.to_str().unwrap().to_owned())
    };
    let (content_type, cache) = (header(header::CONTENT_TYPE), header(header::CACHE_CONTROL));
    let body = to_bytes(response.into_body(), 1 << 16).await.unwrap();
    (
        status,
        content_type,
        cache,
        String::from_utf8_lossy(&body).into_owned(),
    )
}

#[sqlx::test(migrator = "whio::db::MIGRATOR")]
async fn the_web_app_is_served_with_a_spa_fallback(pool: PgPool) {
    let dir = web_dir();
    let app = app_with_web(pool, Some(dir.0.clone()));

    let (status, content_type, cache, body) = get(&app, "/").await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(content_type.as_deref(), Some("text/html; charset=utf-8"));
    assert_eq!(cache.as_deref(), Some("no-cache"));
    assert!(body.contains("id=root"));

    let (status, _, _, body) = get(&app, "/library/albums/123").await;
    assert_eq!(status, StatusCode::OK, "client routes get index.html");
    assert!(body.contains("id=root"));

    let (status, content_type, cache, _) = get(&app, "/assets/index-abc.js").await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(
        content_type.as_deref(),
        Some("text/javascript; charset=utf-8")
    );
    assert_eq!(
        cache.as_deref(),
        Some("public, max-age=31536000, immutable")
    );

    let (status, _, _, _) = get(&app, "/assets/missing.js").await;
    assert_eq!(
        status,
        StatusCode::NOT_FOUND,
        "a missing asset is not a page"
    );

    let (status, content_type, _, _) = get(&app, "/api/v1/nope").await;
    assert_eq!(
        status,
        StatusCode::NOT_FOUND,
        "api paths keep their json 404"
    );
    assert_eq!(content_type.as_deref(), Some("application/json"));
}

#[sqlx::test(migrator = "whio::db::MIGRATOR")]
async fn without_a_web_dir_unknown_paths_are_404(pool: PgPool) {
    let app = app_with_web(pool, None);
    let (status, _, _, _) = get(&app, "/").await;
    assert_eq!(status, StatusCode::NOT_FOUND);
}
