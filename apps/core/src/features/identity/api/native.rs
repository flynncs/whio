use std::sync::Arc;

use axum::{
    Json,
    extract::{FromRef, FromRequestParts},
    http::{StatusCode, request::Parts},
    response::{IntoResponse, Response},
};
use serde::Serialize;

use crate::{
    features::facade_access::{Facade, FacadeCredentialService},
    features::identity::api::query_auth,
    features::identity::{domain::Principal, service::AuthError},
    platform::raw_query::RawQuery,
    platform::request::{RequestContext, RequestId},
};

#[derive(Clone)]
pub(crate) struct NativeState {
    pub(crate) directory: Arc<crate::features::identity::service::UserDirectory>,
    pub(crate) facades: Arc<FacadeCredentialService>,
}

impl From<&crate::app::Access> for NativeState {
    fn from(access: &crate::app::Access) -> Self {
        Self {
            directory: Arc::clone(&access.directory),
            facades: Arc::clone(&access.facades),
        }
    }
}

/// The caller of a native route.
///
/// Transitional: until native sessions land, native routes still accept the
/// query credentials of the caller's Subsonic facade account and resolve them
/// to the owning user with that user's role. Native sessions replace this
/// bridge, after which no facade credential opens a native route.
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
            RequestContext::new(RequestId::new(request_id.clone()).expect("validated request ID"))
        });
        let native = NativeState::from_ref(state);
        let resolved = match native
            .facades
            .authenticate(Facade::Subsonic, &auth, &context)
            .await
        {
            Ok(facade) => native
                .directory
                .user(facade.user_id)
                .await
                .map_err(AuthError::Storage)
                .and_then(|user| user.ok_or(AuthError::InvalidCredentials))
                .map(|user| Principal {
                    user_id: user.id,
                    role: user.role,
                }),
            Err(error) => Err(error),
        };
        match resolved {
            Ok(principal) => Ok(Self(principal)),
            Err(AuthError::InvalidCredentials) => Err(auth_error(
                StatusCode::UNAUTHORIZED,
                "Invalid credentials",
                request_id,
            )),
            Err(AuthError::Storage(error)) => {
                tracing::error!(%error, %request_id, "credential storage failed");
                Err(auth_error(
                    StatusCode::INTERNAL_SERVER_ERROR,
                    "An unexpected error occurred",
                    request_id,
                ))
            }
        }
    }
}

fn auth_error(status: StatusCode, message: &'static str, request_id: String) -> Response {
    (
        status,
        Json(AuthErrorResponse {
            code: "authentication_failed",
            message,
            request_id,
        }),
    )
        .into_response()
}
