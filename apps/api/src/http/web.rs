//! Serves the built web app (`WHIO_WEB_DIR`) for requests no route matched.
//! Files are served as they are; any other path under `/` gets `index.html`
//! so the app's own router can handle it. API and facade prefixes never fall
//! through to the app: they keep the JSON 404.

use std::path::{Component, Path, PathBuf};

use axum::{
    Extension,
    body::Body,
    extract::State,
    http::{HeaderValue, Method, StatusCode, Uri, header},
    response::{IntoResponse, Response},
};
use whio::platform::request::RequestContext;

use crate::{http::routes, state::AppState};

/// prefixes owned by the server. an unknown path under one is a real 404.
const SERVER_PREFIXES: &[&str] = &[
    "/api",
    "/auth",
    "/rest",
    "/compat",
    "/playback",
    "/catalogue",
    "/health",
    "/media",
];

pub(crate) async fn fallback(
    State(state): State<AppState>,
    Extension(context): Extension<RequestContext>,
    method: Method,
    uri: Uri,
) -> Response {
    let Some(dir) = state.web_dir.as_deref() else {
        return routes::not_found(Extension(context)).await;
    };
    if !matches!(method, Method::GET | Method::HEAD) || is_server_path(uri.path()) {
        return routes::not_found(Extension(context)).await;
    }
    match asset_path(dir, uri.path()) {
        Some(path) if tokio::fs::metadata(&path).await.is_ok_and(|m| m.is_file()) => {
            serve(&path, cache_for(uri.path())).await
        }
        // a missing file with an extension is a broken asset link, not a page
        Some(_) | None if has_extension(uri.path()) => routes::not_found(Extension(context)).await,
        _ => serve(&dir.join("index.html"), "no-cache").await,
    }
}

fn is_server_path(path: &str) -> bool {
    SERVER_PREFIXES
        .iter()
        .any(|prefix| path == *prefix || path.starts_with(&format!("{prefix}/")))
}

fn has_extension(path: &str) -> bool {
    path.rsplit('/')
        .next()
        .is_some_and(|last| last.contains('.'))
}

/// the file a request path names inside `dir`, or `None` if the path tries
/// to leave it.
fn asset_path(dir: &Path, request_path: &str) -> Option<PathBuf> {
    let relative = Path::new(request_path.trim_start_matches('/'));
    let mut path = dir.to_path_buf();
    for component in relative.components() {
        match component {
            Component::Normal(part) => path.push(part),
            Component::CurDir => {}
            _ => return None,
        }
    }
    Some(path)
}

/// vite hashes everything under `/assets`, so those never change.
fn cache_for(request_path: &str) -> &'static str {
    if request_path.starts_with("/assets/") {
        "public, max-age=31536000, immutable"
    } else {
        "no-cache"
    }
}

async fn serve(path: &Path, cache: &'static str) -> Response {
    match tokio::fs::read(path).await {
        Ok(bytes) => (
            [
                (
                    header::CONTENT_TYPE,
                    HeaderValue::from_static(content_type(path)),
                ),
                (header::CACHE_CONTROL, HeaderValue::from_static(cache)),
                (
                    header::X_CONTENT_TYPE_OPTIONS,
                    HeaderValue::from_static("nosniff"),
                ),
            ],
            Body::from(bytes),
        )
            .into_response(),
        Err(error) => {
            tracing::warn!(%error, path = %path.display(), "web app file could not be read");
            StatusCode::NOT_FOUND.into_response()
        }
    }
}

fn content_type(path: &Path) -> &'static str {
    match path
        .extension()
        .and_then(|e| e.to_str())
        .unwrap_or_default()
    {
        "html" => "text/html; charset=utf-8",
        "js" | "mjs" => "text/javascript; charset=utf-8",
        "css" => "text/css; charset=utf-8",
        "json" | "map" => "application/json",
        "webmanifest" => "application/manifest+json",
        "svg" => "image/svg+xml",
        "png" => "image/png",
        "jpg" | "jpeg" => "image/jpeg",
        "webp" => "image/webp",
        "ico" => "image/x-icon",
        "woff2" => "font/woff2",
        "woff" => "font/woff",
        "txt" => "text/plain; charset=utf-8",
        _ => "application/octet-stream",
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn asset_paths_stay_inside_the_web_dir() {
        let dir = Path::new("/srv/web");
        assert_eq!(
            asset_path(dir, "/assets/a.js"),
            Some(PathBuf::from("/srv/web/assets/a.js"))
        );
        assert_eq!(asset_path(dir, "/"), Some(PathBuf::from("/srv/web")));
        assert_eq!(asset_path(dir, "/../etc/passwd"), None);
        assert_eq!(asset_path(dir, "/assets/../../etc/passwd"), None);
    }

    #[test]
    fn server_prefixes_keep_their_404() {
        assert!(is_server_path("/api/v1/nope"));
        assert!(is_server_path("/rest"));
        assert!(!is_server_path("/apiary"));
        assert!(!is_server_path("/library/albums"));
    }

    #[test]
    fn only_hashed_assets_are_cached_forever() {
        assert_eq!(
            cache_for("/assets/index-abc.js"),
            "public, max-age=31536000, immutable"
        );
        assert_eq!(cache_for("/index.html"), "no-cache");
    }
}
