use std::sync::Arc;

use axum::{
    Json,
    extract::{FromRef, FromRequestParts},
    http::{StatusCode, request::Parts},
    response::{IntoResponse, Response},
};
use serde::Serialize;

use crate::{
    features::auth::{
        app_logins::{Facade, FacadeCredentialService},
        sessions::NativeAuthService,
        users::{api::query_auth, domain::Principal, service::AuthError},
    },
    platform::{
        raw_query::RawQuery,
        request::{RequestContext, RequestId},
    },
};

#[derive(Clone)]
pub(crate) struct NativeState {
    pub(crate) directory: Arc<crate::features::auth::users::service::UserDirectory>,
    pub(crate) native: Arc<NativeAuthService>,
    pub(crate) facades: Arc<FacadeCredentialService>,
}

impl From<&crate::features::auth::Access> for NativeState {
    fn from(access: &crate::features::auth::Access) -> Self {
        Self {
            directory: Arc::clone(&access.directory),
            native: Arc::clone(&access.native),
            facades: Arc::clone(&access.facades),
        }
    }
}

/// The caller of a native route: the user behind a live web session cookie,
/// with that user's current role.
///
/// Transitional: a request without a live session may still present the
/// query credentials of the caller's Subsonic facade account, resolved to
/// the owning user. That bridge goes once the native tests and clients sign
/// in with sessions.
pub(crate) struct AuthenticatedPrincipal(pub(crate) Principal);

#[derive(Serialize)]
struct AuthErrorResponse {
    code: &'static str,
    message: &'static str,
    request_id: String,
}

impl<S> FromRequestParts<S> for AuthenticatedPrincipal
where
    S: Send + Sync,
    NativeState: FromRef<S>,
{
    type Rejection = Response;

    async fn from_request_parts(parts: &mut Parts, state: &S) -> Result<Self, Self::Rejection> {
        let context = parts.extensions.get::<RequestContext>().cloned();
        let request_id = context
            .as_ref()
            .map(|context| context.request_id().as_str().to_owned())
            .unwrap_or_else(|| RequestId::generate().into_string());

        let native = NativeState::from_ref(state);
        let session =
            crate::features::auth::sessions::api::session_from_parts(parts, &native.native)
                .await
                .map_err(|rejection| {
                    rejection.into_response(RequestContext::new(
                        RequestId::new(request_id.clone()).expect("validated request ID"),
                    ))
                })?
                .map(|session| session.user_id);

        let user_id = match session {
            Some(user_id) => user_id,
            None => {
                let query = RawQuery::from_request_parts(parts, state)
                    .await
                    .unwrap_or_else(|infallible| match infallible {});
                let auth = query_auth::presented(&query).map_err(|_| {
                    auth_error(
                        StatusCode::UNAUTHORIZED,
                        "Authentication is required",
                        request_id.clone(),
                    )
                })?;
                let context = context.unwrap_or_else(|| {
                    RequestContext::new(
                        RequestId::new(request_id.clone()).expect("validated request ID"),
                    )
                });
                match native
                    .facades
                    .authenticate(Facade::Subsonic, &auth, &context)
                    .await
                {
                    Ok(facade) => facade.user_id,
                    Err(error) => return Err(reject(error, request_id)),
                }
            }
        };

        let resolved = native
            .directory
            .user(user_id)
            .await
            .map_err(AuthError::Storage)
            .and_then(|user| user.ok_or(AuthError::InvalidCredentials))
            .map(|user| Principal {
                user_id: user.id,
                role: user.role,
            });
        resolved
            .map(Self)
            .map_err(|error| reject(error, request_id))
    }
}

fn reject(error: AuthError, request_id: String) -> Response {
    match error {
        AuthError::InvalidCredentials => {
            auth_error(StatusCode::UNAUTHORIZED, "Invalid credentials", request_id)
        }
        AuthError::Storage(error) => {
            tracing::error!(%error, %request_id, "credential storage failed");
            auth_error(
                StatusCode::INTERNAL_SERVER_ERROR,
                "An unexpected error occurred",
                request_id,
            )
        }
    }
}

fn auth_error(status: StatusCode, message: &'static str, request_id: String) -> Response {
    auth_error_with(status, "authentication_failed", message, request_id)
}

fn auth_error_with(
    status: StatusCode,
    code: &'static str,
    message: &'static str,
    request_id: String,
) -> Response {
    (
        status,
        Json(AuthErrorResponse {
            code,
            message,
            request_id,
        }),
    )
        .into_response()
}
