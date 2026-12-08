//! `/api/v1/me/facade-accounts`: a signed-in user manages their own app logins.

use std::sync::Arc;

use axum::{
    Extension, Json,
    extract::{Path, State, rejection::JsonRejection},
    http::StatusCode,
    response::{IntoResponse, Response},
};
use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};
use utoipa::ToSchema;
use uuid::Uuid;

use crate::features::auth::app_logins::{
    Facade, FacadeAccountId, FacadeCredentialService,
    provisioning::{FacadeProvisioningError, FacadeProvisioningService, OwnedFacadeAccount},
};
use crate::features::auth::sessions::api::{SignedIn, internal};
use crate::platform::http_response::{ErrorBody, error_response, invalid_request_response};
use crate::platform::request::RequestContext;

#[derive(Clone)]
pub(crate) struct FacadeAccountsState {
    pub(crate) provisioning: Option<Arc<FacadeProvisioningService>>,
    pub(crate) facades: Arc<FacadeCredentialService>,
}

/// Which app API an account opens.
#[derive(Serialize, Deserialize, ToSchema, Clone, Copy)]
#[serde(rename_all = "lowercase")]
pub(crate) enum FacadeKind {
    /// `/rest`, for Subsonic apps
    Subsonic,
    /// `/compat/navidrome`, for Navidrome apps
    Navidrome,
}

impl From<FacadeKind> for Facade {
    fn from(kind: FacadeKind) -> Self {
        match kind {
            FacadeKind::Subsonic => Facade::Subsonic,
            FacadeKind::Navidrome => Facade::Navidrome,
        }
    }
}

impl From<Facade> for FacadeKind {
    fn from(facade: Facade) -> Self {
        match facade {
            Facade::Subsonic => FacadeKind::Subsonic,
            Facade::Navidrome => FacadeKind::Navidrome,
        }
    }
}

/// An app login. It opens only its own facade, never the native API, and
/// never has admin rights.
#[derive(Serialize, ToSchema)]
pub(crate) struct FacadeAccount {
    id: Uuid,
    facade: FacadeKind,
    username: String,
    label: String,
    /// carried over from the old app passwords
    migrated: bool,
    created_at: DateTime<Utc>,
}

impl From<OwnedFacadeAccount> for FacadeAccount {
    fn from(owned: OwnedFacadeAccount) -> Self {
        Self {
            id: owned.account.id.as_uuid(),
            facade: owned.account.facade.into(),
            username: owned.account.username,
            label: owned.account.label,
            migrated: owned.account.migrated,
            created_at: owned.created_at,
        }
    }
}

#[derive(Deserialize, ToSchema)]
pub(crate) struct NewFacadeAccount {
    facade: FacadeKind,
    /// 1 to 64 of letters, digits and `. _ - @ +`; unique per facade
    username: String,
    /// what it's for, e.g. "navibeat on my phone"; defaults to the username
    label: Option<String>,
}

/// A new account and its password. The password is shown only this once.
#[derive(Serialize, ToSchema)]
pub(crate) struct CreatedFacadeAccount {
    account: FacadeAccount,
    password: String,
}

/// A fresh password. The old ones stopped working.
#[derive(Serialize, ToSchema)]
pub(crate) struct NewPassword {
    password: String,
}

#[utoipa::path(
    get,
    path = "/api/v1/me/facade-accounts",
    operation_id = "listFacadeAccounts",
    tag = "facade accounts",
    responses(
        (status = 200, description = "your active app logins", body = [FacadeAccount]),
        (status = 401, description = "not signed in", body = ErrorBody),
    ),
)]
pub(crate) async fn list(
    State(state): State<FacadeAccountsState>,
    Extension(context): Extension<RequestContext>,
    signed_in: SignedIn,
) -> Response {
    let Some(provisioning) = state.provisioning else {
        return unavailable(context);
    };
    match provisioning.accounts_of(signed_in.principal.user_id).await {
        Ok(accounts) => Json(
            accounts
                .into_iter()
                .map(FacadeAccount::from)
                .collect::<Vec<_>>(),
        )
        .into_response(),
        Err(error) => failure(error, context),
    }
}

#[utoipa::path(
    post,
    path = "/api/v1/me/facade-accounts",
    operation_id = "createFacadeAccount",
    tag = "facade accounts",
    request_body = NewFacadeAccount,
    responses(
        (status = 201, description = "created; save the password now", body = CreatedFacadeAccount),
        (status = 400, description = "invalid_request, invalid_username or invalid_label", body = ErrorBody),
        (status = 401, description = "not signed in", body = ErrorBody),
        (status = 409, description = "username_taken on that facade", body = ErrorBody),
    ),
)]
pub(crate) async fn create(
    State(state): State<FacadeAccountsState>,
    Extension(context): Extension<RequestContext>,
    signed_in: SignedIn,
    body: Result<Json<NewFacadeAccount>, JsonRejection>,
) -> Response {
    let Some(provisioning) = state.provisioning else {
        return unavailable(context);
    };
    let Ok(Json(body)) = body else {
        return invalid_request_response(context);
    };
    let label = body.label.as_deref().unwrap_or(&body.username);
    match provisioning
        .create_account_for(
            state.facades.key(),
            signed_in.principal.user_id,
            body.facade.into(),
            &body.username,
            label,
        )
        .await
    {
        Ok(issued) => (
            StatusCode::CREATED,
            Json(CreatedFacadeAccount {
                account: issued.account.into(),
                password: issued.credential.secret,
            }),
        )
            .into_response(),
        Err(error) => failure(error, context),
    }
}

#[utoipa::path(
    post,
    path = "/api/v1/me/facade-accounts/{id}/password",
    operation_id = "rotateFacadeAccountPassword",
    tag = "facade accounts",
    description = "replaces the account's passwords with a new one. apps using the old one get signed out",
    params(("id" = Uuid, Path, description = "facade account id")),
    responses(
        (status = 200, description = "save the new password now", body = NewPassword),
        (status = 401, description = "not signed in", body = ErrorBody),
        (status = 404, description = "no such active account of yours", body = ErrorBody),
    ),
)]
pub(crate) async fn rotate_password(
    State(state): State<FacadeAccountsState>,
    Extension(context): Extension<RequestContext>,
    signed_in: SignedIn,
    Path(id): Path<Uuid>,
) -> Response {
    let Some(provisioning) = state.provisioning else {
        return unavailable(context);
    };
    match provisioning
        .rotate_password_for(
            state.facades.key(),
            signed_in.principal.user_id,
            FacadeAccountId::from_uuid(id),
        )
        .await
    {
        Ok(issued) => Json(NewPassword {
            password: issued.secret,
        })
        .into_response(),
        Err(error) => failure(error, context),
    }
}

#[utoipa::path(
    delete,
    path = "/api/v1/me/facade-accounts/{id}",
    operation_id = "revokeFacadeAccount",
    tag = "facade accounts",
    description = "revokes the account and every password under it",
    params(("id" = Uuid, Path, description = "facade account id")),
    responses(
        (status = 204, description = "revoked"),
        (status = 401, description = "not signed in", body = ErrorBody),
        (status = 404, description = "no such active account of yours", body = ErrorBody),
    ),
)]
pub(crate) async fn revoke(
    State(state): State<FacadeAccountsState>,
    Extension(context): Extension<RequestContext>,
    signed_in: SignedIn,
    Path(id): Path<Uuid>,
) -> Response {
    let Some(provisioning) = state.provisioning else {
        return unavailable(context);
    };
    match provisioning
        .revoke_account_for(signed_in.principal.user_id, FacadeAccountId::from_uuid(id))
        .await
    {
        Ok(()) => StatusCode::NO_CONTENT.into_response(),
        Err(error) => failure(error, context),
    }
}

fn failure(error: FacadeProvisioningError, context: RequestContext) -> Response {
    match error {
        FacadeProvisioningError::InvalidUsername => error_response(
            StatusCode::BAD_REQUEST,
            "invalid_username",
            "Usernames are 1 to 64 letters, digits, or . _ - @ +",
            context,
        ),
        FacadeProvisioningError::InvalidLabel => error_response(
            StatusCode::BAD_REQUEST,
            "invalid_label",
            "Labels are 1 to 200 characters",
            context,
        ),
        FacadeProvisioningError::UsernameTaken => error_response(
            StatusCode::CONFLICT,
            "username_taken",
            "That username is already taken on this facade",
            context,
        ),
        FacadeProvisioningError::AccountNotFound | FacadeProvisioningError::UserNotFound => {
            error_response(StatusCode::NOT_FOUND, "not_found", "Not found", context)
        }
        FacadeProvisioningError::Storage(error) => {
            tracing::error!(%error, "facade account storage failed");
            internal(context)
        }
        FacadeProvisioningError::Secret(error) => {
            tracing::error!(%error, "facade password could not be sealed");
            internal(context)
        }
    }
}

fn unavailable(context: RequestContext) -> Response {
    error_response(
        StatusCode::SERVICE_UNAVAILABLE,
        "unavailable",
        "App logins can't be managed on this server",
        context,
    )
}
