//! `/auth/*` sign-in routes, the session cookie, and `/api/v1/me`.

use std::sync::Arc;

use axum::{
    Extension, Json,
    extract::{FromRef, FromRequestParts, Path, Query, State},
    http::{HeaderMap, HeaderValue, Method, StatusCode, header, request::Parts},
    response::{Html, IntoResponse, Response},
};
use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};
use utoipa::ToSchema;
use uuid::Uuid;

use crate::features::auth::sessions::domain::{ActiveSession, SessionToken};
use crate::features::auth::sessions::login::{LoginError, OidcLogin, STATE_TTL_SECS};
use crate::features::auth::sessions::service::NativeAuthService;
use crate::features::auth::users::domain::Principal;
use crate::features::auth::users::service::UserDirectory;
use whio_platform::http_response::{ErrorBody, error_response};
use whio_platform::request::{RequestContext, RequestId};

pub(crate) const SESSION_COOKIE: &str = "whio_session";

#[derive(Clone)]
pub(crate) struct WebAuthState {
    pub(crate) login: Option<Arc<OidcLogin>>,
    pub(crate) auth: Arc<NativeAuthService>,
    pub(crate) directory: Arc<UserDirectory>,
}

impl WebAuthState {
    fn secure(&self) -> bool {
        self.login
            .as_ref()
            .is_some_and(|login| login.secure_cookies())
    }
}

/// The value of cookie `name`, across every `Cookie` header.
pub(crate) fn read_cookie<'a>(headers: &'a HeaderMap, name: &str) -> Option<&'a str> {
    headers
        .get_all(header::COOKIE)
        .iter()
        .filter_map(|value| value.to_str().ok())
        .flat_map(|value| value.split(';'))
        .filter_map(|pair| pair.trim().split_once('='))
        .find(|(key, _)| *key == name)
        .map(|(_, value)| value.trim_matches('"'))
        .filter(|value| !value.is_empty())
}

pub(crate) fn session_token(headers: &HeaderMap) -> Option<SessionToken> {
    read_cookie(headers, SESSION_COOKIE).map(SessionToken::from_cookie)
}

/// Cookie-authenticated writes must come from whio's own pages. SameSite=Lax
/// already keeps the cookie off cross-site posts; this refuses what slips
/// through (old browsers, same-site but cross-origin pages). With a public
/// URL configured, `trusted_origin` is its origin and the browser's `Origin`
/// must equal it; otherwise the origin's host must match the request's.
pub(crate) fn same_origin_write(
    method: &Method,
    headers: &HeaderMap,
    trusted_origin: Option<&str>,
) -> bool {
    if matches!(*method, Method::GET | Method::HEAD | Method::OPTIONS) {
        return true;
    }
    let header = |name: &str| headers.get(name).and_then(|value| value.to_str().ok());
    if header("sec-fetch-site").is_some_and(|site| site != "same-origin" && site != "none") {
        return false;
    }
    let Some(origin) = header("origin") else {
        return true;
    };
    if let Some(trusted) = trusted_origin {
        return origin.eq_ignore_ascii_case(trusted);
    }
    let Some(authority) = origin.split_once("://").map(|(_, rest)| rest) else {
        return false;
    };
    let forwarded = header("x-forwarded-host").and_then(|hosts| hosts.split(',').next());
    [forwarded, header("host")]
        .into_iter()
        .flatten()
        .any(|host| host.trim().eq_ignore_ascii_case(authority))
}

fn cookie(name: &str, value: &str, max_age: i64, secure: bool) -> HeaderValue {
    let secure = if secure { "; Secure" } else { "" };
    HeaderValue::from_str(&format!(
        "{name}={value}; Path=/; Max-Age={max_age}; HttpOnly; SameSite=Lax{secure}"
    ))
    .expect("cookie values are header-safe")
}

fn clear(name: &str, secure: bool) -> HeaderValue {
    cookie(name, "", 0, secure)
}

fn redirect(location: &str) -> Response {
    let mut response = StatusCode::SEE_OTHER.into_response();
    response.headers_mut().insert(
        header::LOCATION,
        HeaderValue::from_str(location).unwrap_or_else(|_| HeaderValue::from_static("/")),
    );
    response
}

#[derive(Deserialize)]
pub(crate) struct LoginQuery {
    return_to: Option<String>,
}

#[utoipa::path(
    get,
    path = "/auth/login",
    operation_id = "login",
    tag = "auth",
    description = "starts sign-in: a browser navigation, not a fetch",
    params(("return_to" = Option<String>, Query, description = "same-origin path to land on afterwards")),
    responses(
        (status = 303, description = "off to the identity provider"),
        (status = 404, description = "sign-in is not configured on this server", body = ErrorBody),
    ),
)]
pub(crate) async fn login(
    State(state): State<WebAuthState>,
    Extension(context): Extension<RequestContext>,
    Query(query): Query<LoginQuery>,
) -> Response {
    let Some(login) = state.login.as_ref() else {
        return not_configured(context);
    };
    match login.begin(query.return_to.as_deref()).await {
        Ok(redirect_to) => {
            let mut response = redirect(redirect_to.location.as_str());
            response.headers_mut().append(
                header::SET_COOKIE,
                cookie(
                    &redirect_to.state_cookie_name,
                    &redirect_to.state_cookie,
                    STATE_TTL_SECS,
                    state.secure(),
                ),
            );
            response
        }
        Err(error) => login_failure(&error),
    }
}

#[derive(Deserialize)]
pub(crate) struct CallbackQuery {
    code: Option<String>,
    state: Option<String>,
    error: Option<String>,
}

pub(crate) async fn callback(
    State(state): State<WebAuthState>,
    Extension(context): Extension<RequestContext>,
    headers: HeaderMap,
    Query(query): Query<CallbackQuery>,
) -> Response {
    let Some(login) = state.login.as_ref() else {
        return not_configured(context);
    };
    let secure = state.secure();
    let (Some(code), Some(flow_state), None) = (query.code, query.state, query.error) else {
        return page(
            StatusCode::UNAUTHORIZED,
            "Sign-in was cancelled",
            "The identity provider did not complete the sign-in.",
            None,
        );
    };
    let state_cookie = OidcLogin::state_cookie_name(&flow_state);
    let result = login
        .complete(&code, &flow_state, read_cookie(&headers, &state_cookie))
        .await;
    let mut response = match result {
        Ok(completed) => {
            if let Some(previous) = session_token(&headers)
                && let Err(error) = state.auth.end_session(&previous).await
            {
                tracing::warn!(%error, "could not end the session a sign-in replaced");
            }
            let mut response = redirect(&completed.return_to);
            response.headers_mut().append(
                header::SET_COOKIE,
                cookie(
                    SESSION_COOKIE,
                    completed.token.expose(),
                    state.auth.policy().absolute.as_secs() as i64,
                    secure,
                ),
            );
            response
        }
        Err(error) => login_failure(&error),
    };
    response
        .headers_mut()
        .append(header::SET_COOKIE, clear(&state_cookie, secure));
    response
}

#[utoipa::path(
    post,
    path = "/auth/logout",
    operation_id = "logout",
    tag = "auth",
    responses(
        (status = 204, description = "signed out, cookie cleared (also when already signed out)"),
        (status = 403, description = "cross-origin request", body = ErrorBody),
    ),
)]
pub(crate) async fn logout(
    State(state): State<WebAuthState>,
    Extension(context): Extension<RequestContext>,
    method: Method,
    headers: HeaderMap,
) -> Response {
    if !same_origin_write(&method, &headers, state.auth.trusted_origin()) {
        return SessionRejection::CrossOrigin.into_response(context);
    }
    if let Some(token) = session_token(&headers)
        && let Err(storage) = state.auth.end_session(&token).await
    {
        tracing::error!(error = %storage, "could not end a session at logout");
        return internal(context);
    }
    let mut response = StatusCode::NO_CONTENT.into_response();
    response
        .headers_mut()
        .append(header::SET_COOKIE, clear(SESSION_COOKIE, state.secure()));
    response
}

/// The signed-in user.
#[derive(Serialize, ToSchema)]
pub(crate) struct Me {
    id: Uuid,
    username: String,
    display_name: String,
    role: Role,
}

#[derive(Serialize, ToSchema)]
#[serde(rename_all = "lowercase")]
pub(crate) enum Role {
    Member,
    Admin,
}

#[utoipa::path(
    get,
    path = "/api/v1/me",
    operation_id = "getMe",
    tag = "me",
    responses(
        (status = 200, description = "the signed-in user", body = Me),
        (status = 401, description = "not signed in", body = ErrorBody),
    ),
)]
pub(crate) async fn me(
    State(state): State<WebAuthState>,
    Extension(context): Extension<RequestContext>,
    signed_in: SignedIn,
) -> Response {
    match state.directory.user(signed_in.principal.user_id).await {
        Ok(Some(user)) => Json(Me {
            id: user.id.as_uuid(),
            username: user.username,
            display_name: user.display_name,
            role: match user.role {
                crate::features::auth::users::domain::UserRole::Member => Role::Member,
                crate::features::auth::users::domain::UserRole::Admin => Role::Admin,
            },
        })
        .into_response(),
        Ok(None) => unauthorized(context),
        Err(storage) => {
            tracing::error!(error = %storage, "user lookup failed");
            internal(context)
        }
    }
}

/// One of the user's signed-in browsers.
#[derive(Serialize, ToSchema)]
pub(crate) struct Session {
    id: Uuid,
    created_at: DateTime<Utc>,
    last_seen_at: DateTime<Utc>,
    /// when the session ends if it goes unused
    ends_at: DateTime<Utc>,
    /// the session making this request
    current: bool,
}

#[utoipa::path(
    get,
    path = "/api/v1/me/sessions",
    operation_id = "listSessions",
    tag = "sessions",
    responses(
        (status = 200, description = "live sessions, newest first", body = [Session]),
        (status = 401, description = "not signed in", body = ErrorBody),
    ),
)]
pub(crate) async fn sessions(
    State(state): State<WebAuthState>,
    Extension(context): Extension<RequestContext>,
    signed_in: SignedIn,
) -> Response {
    match state.auth.sessions_of(signed_in.principal.user_id).await {
        Ok(sessions) => Json(
            sessions
                .into_iter()
                .map(|session| Session {
                    current: session.id == signed_in.session_id,
                    id: session.id,
                    created_at: session.created_at,
                    last_seen_at: session.last_seen_at,
                    ends_at: session.ends_at,
                })
                .collect::<Vec<_>>(),
        )
        .into_response(),
        Err(storage) => {
            tracing::error!(error = %storage, "session listing failed");
            internal(context)
        }
    }
}

#[utoipa::path(
    delete,
    path = "/api/v1/me/sessions/{id}",
    operation_id = "endSession",
    tag = "sessions",
    params(("id" = Uuid, Path, description = "session id")),
    responses(
        (status = 204, description = "signed out; ending the current session also clears its cookie"),
        (status = 401, description = "not signed in", body = ErrorBody),
        (status = 404, description = "no such live session of yours", body = ErrorBody),
    ),
)]
pub(crate) async fn end_session(
    State(state): State<WebAuthState>,
    Extension(context): Extension<RequestContext>,
    signed_in: SignedIn,
    Path(id): Path<Uuid>,
) -> Response {
    match state
        .auth
        .end_session_of(signed_in.principal.user_id, id)
        .await
    {
        Ok(true) => {
            let mut response = StatusCode::NO_CONTENT.into_response();
            if id == signed_in.session_id {
                response
                    .headers_mut()
                    .append(header::SET_COOKIE, clear(SESSION_COOKIE, state.secure()));
            }
            response
        }
        Ok(false) => error_response(StatusCode::NOT_FOUND, "not_found", "Not found", context),
        Err(storage) => {
            tracing::error!(error = %storage, "ending a session failed");
            internal(context)
        }
    }
}

/// How many sessions were ended.
#[derive(Serialize, ToSchema)]
pub(crate) struct Ended {
    ended: u64,
}

#[utoipa::path(
    delete,
    path = "/api/v1/me/sessions",
    operation_id = "endOtherSessions",
    tag = "sessions",
    description = "signs out every other browser, keeping this one",
    responses(
        (status = 200, description = "other sessions ended", body = Ended),
        (status = 401, description = "not signed in", body = ErrorBody),
    ),
)]
pub(crate) async fn end_other_sessions(
    State(state): State<WebAuthState>,
    Extension(context): Extension<RequestContext>,
    signed_in: SignedIn,
) -> Response {
    match state
        .auth
        .end_other_sessions(signed_in.principal.user_id, signed_in.session_id)
        .await
    {
        Ok(ended) => Json(Ended { ended }).into_response(),
        Err(storage) => {
            tracing::error!(error = %storage, "ending other sessions failed");
            internal(context)
        }
    }
}

/// The caller of a self-service route: a live web session and nothing else.
/// Facade credentials never get here, not even through the transitional
/// query bridge that other native routes still accept.
pub(crate) struct SignedIn {
    pub(crate) principal: Principal,
    pub(crate) session_id: Uuid,
}

/// Why a presented session cookie was not accepted.
pub(crate) enum SessionRejection {
    CrossOrigin,
    Storage,
}

impl SessionRejection {
    pub(crate) fn into_response(self, context: RequestContext) -> Response {
        match self {
            Self::CrossOrigin => error_response(
                StatusCode::FORBIDDEN,
                "cross_origin_request",
                "Cross-origin requests are not allowed",
                context,
            ),
            Self::Storage => internal(context),
        }
    }
}

/// The live session behind the request's cookie, after the same-origin
/// check for writes. `None` when there is no cookie or it is not live.
pub(crate) async fn session_from_parts(
    parts: &Parts,
    auth: &NativeAuthService,
) -> Result<Option<ActiveSession>, SessionRejection> {
    let Some(token) = session_token(&parts.headers) else {
        return Ok(None);
    };
    if !same_origin_write(&parts.method, &parts.headers, auth.trusted_origin()) {
        return Err(SessionRejection::CrossOrigin);
    }
    auth.resolve_session(&token).await.map_err(|error| {
        tracing::error!(%error, "session storage failed");
        SessionRejection::Storage
    })
}

pub(crate) fn request_context(parts: &Parts) -> RequestContext {
    parts
        .extensions
        .get::<RequestContext>()
        .cloned()
        .unwrap_or_else(|| RequestContext::new(RequestId::generate()))
}

impl<S> FromRequestParts<S> for SignedIn
where
    S: Send + Sync,
    WebAuthState: FromRef<S>,
{
    type Rejection = Response;

    async fn from_request_parts(parts: &mut Parts, state: &S) -> Result<Self, Self::Rejection> {
        let state = WebAuthState::from_ref(state);
        let context = request_context(parts);
        let session = session_from_parts(parts, &state.auth)
            .await
            .map_err(|rejection| rejection.into_response(context.clone()))?
            .ok_or_else(|| unauthorized(context.clone()))?;
        match state.directory.user(session.user_id).await {
            Ok(Some(user)) => Ok(Self {
                principal: Principal {
                    user_id: user.id,
                    role: user.role,
                },
                session_id: session.id,
            }),
            Ok(None) => Err(unauthorized(context)),
            Err(error) => {
                tracing::error!(%error, "user lookup failed");
                Err(internal(context))
            }
        }
    }
}

pub(crate) fn unauthorized(context: RequestContext) -> Response {
    error_response(
        StatusCode::UNAUTHORIZED,
        "authentication_failed",
        "Authentication is required",
        context,
    )
}

pub(crate) fn internal(context: RequestContext) -> Response {
    error_response(
        StatusCode::INTERNAL_SERVER_ERROR,
        "internal_error",
        "An unexpected error occurred",
        context,
    )
}

fn not_configured(context: RequestContext) -> Response {
    error_response(
        StatusCode::NOT_FOUND,
        "sign_in_not_configured",
        "Sign-in is not configured on this server",
        context,
    )
}

fn login_failure(failure: &LoginError) -> Response {
    match failure {
        LoginError::InvalidState => page(
            StatusCode::BAD_REQUEST,
            "Sign-in expired",
            "This sign-in attempt expired or was already used. Please start again.",
            None,
        ),
        LoginError::ProviderUnavailable(error) => {
            tracing::error!(%error, "identity provider unavailable");
            page(
                StatusCode::BAD_GATEWAY,
                "Sign-in is unavailable",
                "whio could not reach the identity provider. Please try again shortly.",
                None,
            )
        }
        LoginError::Rejected(error) => {
            tracing::warn!(%error, "sign-in rejected");
            page(
                StatusCode::UNAUTHORIZED,
                "Sign-in failed",
                "The identity provider's response could not be verified.",
                None,
            )
        }
        LoginError::NotLinked {
            issuer,
            subject,
            preferred_username,
        } => {
            tracing::info!(%issuer, %subject, "sign-in by an unlinked identity");
            let who = preferred_username.as_deref().unwrap_or(subject);
            let command = format!(
                "whio-cli link-identity <whio-username> {} {}",
                shell_quote(issuer),
                shell_quote(subject)
            );
            page(
                StatusCode::FORBIDDEN,
                "Account not linked",
                &format!(
                    "You signed in as {who}, but that account is not linked to a whio user yet. \
                     Ask the server admin to run:"
                ),
                Some(&command),
            )
        }
        LoginError::Storage(error) => {
            tracing::error!(%error, "sign-in storage failed");
            page(
                StatusCode::INTERNAL_SERVER_ERROR,
                "Sign-in failed",
                "An unexpected error occurred.",
                None,
            )
        }
    }
}

fn page(status: StatusCode, title: &str, message: &str, code: Option<&str>) -> Response {
    let code = code
        .map(|code| format!("<pre><code>{}</code></pre>", escape(code)))
        .unwrap_or_default();
    let body = format!(
        "<!doctype html><html lang=\"en\"><head><meta charset=\"utf-8\">\
         <meta name=\"viewport\" content=\"width=device-width, initial-scale=1\">\
         <title>{title}</title></head><body><h1>{title}</h1><p>{message}</p>{code}\
         <p><a href=\"login\">Sign in again</a></p></body></html>",
        title = escape(title),
        message = escape(message),
    );
    (status, Html(body)).into_response()
}

/// One POSIX shell word, whatever the provider put in it.
fn shell_quote(raw: &str) -> String {
    format!("'{}'", raw.replace('\'', "'\\''"))
}

fn escape(raw: &str) -> String {
    raw.replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
        .replace('"', "&quot;")
        .replace('\'', "&#39;")
}

#[cfg(test)]
mod tests {
    use super::*;

    fn headers(pairs: &[(&'static str, &str)]) -> HeaderMap {
        let mut map = HeaderMap::new();
        for (name, value) in pairs {
            map.append(*name, HeaderValue::from_str(value).unwrap());
        }
        map
    }

    #[test]
    fn cookies_are_found_across_headers_and_pairs() {
        let map = headers(&[
            ("cookie", "a=1; whio_session=abc"),
            ("cookie", "whio_oidc=\"xyz\""),
        ]);
        assert_eq!(read_cookie(&map, SESSION_COOKIE), Some("abc"));
        assert_eq!(read_cookie(&map, "whio_oidc"), Some("xyz"));
        assert_eq!(read_cookie(&map, "missing"), None);
        assert_eq!(
            read_cookie(&headers(&[("cookie", "whio_session=")]), SESSION_COOKIE),
            None
        );
    }

    #[test]
    fn writes_must_come_from_the_same_origin() {
        let post = Method::POST;
        let check =
            |pairs: &[(&'static str, &str)]| same_origin_write(&post, &headers(pairs), None);
        assert!(same_origin_write(
            &Method::GET,
            &headers(&[("origin", "https://evil.test")]),
            None
        ));
        assert!(check(&[
            ("host", "whio.test"),
            ("origin", "https://whio.test")
        ]));
        assert!(check(&[
            ("host", "core:3000"),
            ("x-forwarded-host", "whio.test, proxy.internal"),
            ("origin", "https://whio.test"),
        ]));
        assert!(!check(&[
            ("host", "whio.test"),
            ("origin", "https://evil.test")
        ]));
        assert!(!check(&[
            ("host", "whio.test"),
            ("sec-fetch-site", "cross-site")
        ]));
        assert!(!check(&[("host", "whio.test"), ("origin", "null")]));
        assert!(check(&[("host", "whio.test")]));
    }

    #[test]
    fn a_configured_public_origin_is_the_only_accepted_origin() {
        let trusted = Some("https://whio.test");
        let post = Method::POST;
        // the proxy rewrote Host, which no longer matters
        assert!(same_origin_write(
            &post,
            &headers(&[("host", "core:3000"), ("origin", "https://whio.test")]),
            trusted
        ));
        assert!(!same_origin_write(
            &post,
            &headers(&[("host", "whio.test"), ("origin", "http://whio.test")]),
            trusted
        ));
    }

    #[test]
    fn session_cookies_are_http_only_and_lax() {
        let value = cookie(SESSION_COOKIE, "tok", 60, true);
        let value = value.to_str().unwrap();
        assert!(value.contains("HttpOnly"));
        assert!(value.contains("SameSite=Lax"));
        assert!(value.ends_with("; Secure"));
        assert!(
            !cookie(SESSION_COOKIE, "tok", 60, false)
                .to_str()
                .unwrap()
                .contains("Secure")
        );
    }

    #[test]
    fn provider_values_stay_one_shell_word() {
        assert_eq!(shell_quote("plain"), "'plain'");
        assert_eq!(shell_quote("a'; rm -rf ~; '"), "'a'\\''; rm -rf ~; '\\'''");
    }

    #[test]
    fn pages_escape_provider_values() {
        assert_eq!(escape("<a href='x'>&"), "&lt;a href=&#39;x&#39;&gt;&amp;");
    }
}
