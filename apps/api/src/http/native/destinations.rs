use axum::{
    Extension, Json, Router,
    extract::{Path, State, rejection::JsonRejection},
    http::StatusCode,
    response::{IntoResponse, Response},
    routing::{delete, get, post},
};
use serde::Deserialize;

use crate::{AppState, http::native::auth::AuthenticatedPrincipal};
use whio::auth::users::domain::Principal;
use whio::listens::destinations::{DestinationError, DestinationService, DestinationStatus};
use whio::platform::{
    http_response::{error_response, invalid_request_response},
    raw_query::RawQuery,
    request::RequestContext,
};

fn destinations<'a>(
    state: &'a AppState,
    context: &RequestContext,
) -> Result<&'a DestinationService, DestinationApiError> {
    state
        .destinations
        .as_deref()
        .ok_or_else(|| DestinationApiError::Native(DestinationError::Disabled, context.clone()))
}

#[derive(Deserialize)]
pub(crate) struct ConnectRequest {
    provider_id: String,
    token: String,
}

pub(crate) enum DestinationApiError {
    Native(DestinationError, RequestContext),
    InvalidRequest(RequestContext),
    Malformed(RequestContext),
}

impl IntoResponse for DestinationApiError {
    fn into_response(self) -> Response {
        match self {
            Self::Native(error, context) => {
                let (status, code, message) = match &error {
                    DestinationError::Disabled => (
                        StatusCode::SERVICE_UNAVAILABLE,
                        "destination_credentials_unavailable",
                        "Destination credentials are not configured",
                    ),
                    DestinationError::Unavailable => (
                        StatusCode::SERVICE_UNAVAILABLE,
                        "destination_unavailable",
                        "The destination is temporarily unavailable",
                    ),
                    DestinationError::Unsupported => {
                        return invalid_request_response(context);
                    }
                    DestinationError::InvalidCredential => (
                        StatusCode::UNPROCESSABLE_ENTITY,
                        "invalid_credential",
                        "The destination rejected the credential",
                    ),
                    DestinationError::AlreadyConnected => (
                        StatusCode::CONFLICT,
                        "already_connected",
                        "A destination for this provider is already connected",
                    ),
                    DestinationError::NotFound => (StatusCode::NOT_FOUND, "not_found", "Not found"),
                    DestinationError::Repository(_) => (
                        StatusCode::INTERNAL_SERVER_ERROR,
                        "internal_error",
                        "An unexpected error occurred",
                    ),
                };

                if matches!(
                    error,
                    DestinationError::Repository(_) | DestinationError::Unavailable
                ) {
                    tracing::error!(
                        error = %error,
                        request_id = context.request_id().as_str(),
                        "destination operation failed"
                    );
                }

                error_response(status, code, message, context)
            }
            Self::InvalidRequest(context) => invalid_request_response(context),
            Self::Malformed(context) => {
                tracing::debug!(
                    request_id = context.request_id().as_str(),
                    "malformed destination request"
                );
                invalid_request_response(context)
            }
        }
    }
}

fn reject_unknown(query: &RawQuery, context: &RequestContext) -> Result<(), DestinationApiError> {
    crate::http::native::library::reject_unknown(query, &[])
        .map_err(|_| DestinationApiError::InvalidRequest(context.clone()))
}

pub(crate) async fn connect(
    State(state): State<AppState>,
    Extension(context): Extension<RequestContext>,
    AuthenticatedPrincipal(principal): AuthenticatedPrincipal,
    query: RawQuery,
    payload: Result<Json<ConnectRequest>, JsonRejection>,
) -> Result<Json<DestinationStatus>, DestinationApiError> {
    reject_unknown(&query, &context)?;
    let Json(request) = payload.map_err(|_| DestinationApiError::Malformed(context.clone()))?;

    destinations(&state, &context)?
        .connect(&principal, &request.provider_id, &request.token)
        .await
        .map(Json)
        .map_err(|error| DestinationApiError::Native(error, context))
}

pub(crate) async fn list(
    State(state): State<AppState>,
    Extension(context): Extension<RequestContext>,
    AuthenticatedPrincipal(principal): AuthenticatedPrincipal,
    query: RawQuery,
) -> Result<Json<Vec<DestinationStatus>>, DestinationApiError> {
    reject_unknown(&query, &context)?;

    destinations(&state, &context)?
        .status(&principal)
        .await
        .map(Json)
        .map_err(|error| DestinationApiError::Native(error, context))
}

pub(crate) async fn enable(
    State(state): State<AppState>,
    Extension(context): Extension<RequestContext>,
    AuthenticatedPrincipal(principal): AuthenticatedPrincipal,
    Path(provider_id): Path<String>,
    query: RawQuery,
) -> Result<Json<DestinationStatus>, DestinationApiError> {
    set_enabled(state, context, principal, provider_id, true, &query).await
}

pub(crate) async fn disable(
    State(state): State<AppState>,
    Extension(context): Extension<RequestContext>,
    AuthenticatedPrincipal(principal): AuthenticatedPrincipal,
    Path(provider_id): Path<String>,
    query: RawQuery,
) -> Result<Json<DestinationStatus>, DestinationApiError> {
    set_enabled(state, context, principal, provider_id, false, &query).await
}

async fn set_enabled(
    state: AppState,
    context: RequestContext,
    principal: Principal,
    provider_id: String,
    enabled: bool,
    query: &RawQuery,
) -> Result<Json<DestinationStatus>, DestinationApiError> {
    reject_unknown(query, &context)?;

    destinations(&state, &context)?
        .set_enabled(&principal, &provider_id, enabled)
        .await
        .map(Json)
        .map_err(|error| DestinationApiError::Native(error, context))
}

pub(crate) async fn disconnect(
    State(state): State<AppState>,
    Extension(context): Extension<RequestContext>,
    AuthenticatedPrincipal(principal): AuthenticatedPrincipal,
    Path(provider_id): Path<String>,
    query: RawQuery,
) -> Result<StatusCode, DestinationApiError> {
    reject_unknown(&query, &context)?;

    destinations(&state, &context)?
        .disconnect(&principal, &provider_id)
        .await
        .map(|()| StatusCode::NO_CONTENT)
        .map_err(|error| DestinationApiError::Native(error, context))
}

pub fn routes() -> Router<AppState> {
    Router::new()
        .route("/api/v1/identity/destinations", get(list).post(connect))
        .route(
            "/api/v1/identity/destinations/{provider_id}/enable",
            post(enable),
        )
        .route(
            "/api/v1/identity/destinations/{provider_id}/disable",
            post(disable),
        )
        .route(
            "/api/v1/identity/destinations/{provider_id}",
            delete(disconnect),
        )
}
