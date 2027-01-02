//! Scrobble destinations (ListenBrainz): per-user connected accounts & encrypted tokens.

use std::{fmt, sync::Arc};

use async_trait::async_trait;
use chrono::{DateTime, Utc};
use serde::Serialize;
use sqlx::PgPool;
use uuid::Uuid;

use crate::auth::users::domain::Principal;
use crate::auth::users::secrets::{CredentialKey, decrypt_secret, encrypt_secret};

const MAX_TOKEN_LEN: usize = 1024;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum DestinationProvider {
    ListenBrainz,
}

impl DestinationProvider {
    pub fn parse(value: &str) -> Option<Self> {
        (value == "listenbrainz").then_some(Self::ListenBrainz)
    }
    pub fn as_str(self) -> &'static str {
        "listenbrainz"
    }
}

#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum DestinationStoreError {
    #[error("destination storage is unavailable")]
    Unavailable,
    #[error("destination storage returned invalid data")]
    InvalidData,
}

#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum DestinationError {
    #[error("destination credentials are not configured")]
    Disabled,
    #[error("the destination provider is not supported")]
    Unsupported,
    #[error("the destination rejected the credential")]
    InvalidCredential,
    #[error("a destination for this provider is already connected")]
    AlreadyConnected,
    #[error("the destination account was not found")]
    NotFound,
    #[error("the destination host is unavailable")]
    Unavailable,
    #[error("destination storage failed")]
    Repository(#[from] DestinationStoreError),
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct DestinationStatus {
    pub provider_id: String,
    pub username: Option<String>,
    pub enabled: bool,
    #[serde(serialize_with = "timestamp")]
    pub connected_at: DateTime<Utc>,
    #[serde(serialize_with = "optional_timestamp")]
    pub last_verified_at: Option<DateTime<Utc>>,
    pub revoked: bool,
}

pub struct DestinationCredential {
    pub destination_id: Uuid,
    pub provider_id: DestinationProvider,
    pub username: Option<String>,
    pub token: String,
}

impl fmt::Debug for DestinationCredential {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("DestinationCredential")
            .field("destination_id", &self.destination_id)
            .field("provider_id", &self.provider_id)
            .field("username", &self.username)
            .finish_non_exhaustive()
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ValidatedDestination {
    pub provider_id: DestinationProvider,
    pub username: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum ValidationError {
    #[error("the destination rejected the credential")]
    InvalidCredential,
    #[error("the destination host is unavailable")]
    Unavailable,
}

#[async_trait]
pub trait DestinationValidator: Send + Sync {
    async fn validate(
        &self,
        provider_id: &DestinationProvider,
        token: &str,
    ) -> Result<ValidatedDestination, ValidationError>;
}

#[derive(sqlx::FromRow)]
struct AccountRow {
    id: Uuid,
    provider_id: String,
    external_username: Option<String>,
    encrypted_secret: Vec<u8>,
    enabled: bool,
    created_at: DateTime<Utc>,
    last_verified_at: Option<DateTime<Utc>>,
    revoked_at: Option<DateTime<Utc>>,
}

impl AccountRow {
    fn status(&self) -> DestinationStatus {
        DestinationStatus {
            provider_id: self.provider_id.clone(),
            username: self.external_username.clone(),
            enabled: self.enabled,
            connected_at: self.created_at,
            last_verified_at: self.last_verified_at,
            revoked: self.revoked_at.is_some(),
        }
    }
}

const ACCOUNT_SELECT: &str = "SELECT id, provider_id, external_username, encrypted_secret, \
     enabled, created_at, last_verified_at, revoked_at FROM destination_accounts";

pub struct DestinationService {
    pool: Option<PgPool>,
    key: Option<CredentialKey>,
    validator: Arc<dyn DestinationValidator>,
}

pub fn service(
    pool: PgPool,
    key: Option<CredentialKey>,
    validator: Arc<dyn DestinationValidator>,
) -> DestinationService {
    DestinationService {
        pool: Some(pool),
        key,
        validator,
    }
}

pub fn disabled(validator: Arc<dyn DestinationValidator>) -> DestinationService {
    DestinationService {
        pool: None,
        key: None,
        validator,
    }
}

impl DestinationService {
    fn pool(&self) -> Result<&PgPool, DestinationError> {
        self.pool.as_ref().ok_or(DestinationError::Repository(
            DestinationStoreError::Unavailable,
        ))
    }

    fn credential_key(&self) -> Result<&CredentialKey, DestinationError> {
        self.key.as_ref().ok_or(DestinationError::Disabled)
    }

    async fn find(
        &self,
        user_id: Uuid,
        provider_id: &str,
    ) -> Result<Option<AccountRow>, DestinationError> {
        sqlx::query_as::<_, AccountRow>(&format!(
            "{ACCOUNT_SELECT} WHERE user_id = $1 AND provider_id = $2"
        ))
        .bind(user_id)
        .bind(provider_id)
        .fetch_optional(self.pool()?)
        .await
        .map_err(|_| DestinationError::Repository(DestinationStoreError::Unavailable))
    }

    pub async fn connect(
        &self,
        caller: &Principal,
        provider_id: &str,
        token: &str,
    ) -> Result<DestinationStatus, DestinationError> {
        let provider =
            DestinationProvider::parse(provider_id).ok_or(DestinationError::Unsupported)?;
        let key = self.credential_key()?;
        if token.is_empty() || token.chars().count() > MAX_TOKEN_LEN {
            return Err(DestinationError::InvalidCredential);
        }
        let user_id = caller.user_id.as_uuid();
        let existing = self.find(user_id, provider.as_str()).await?;
        if existing
            .as_ref()
            .is_some_and(|a| a.enabled && a.revoked_at.is_none())
        {
            return Err(DestinationError::AlreadyConnected);
        }
        let validated = self
            .validator
            .validate(&provider, token)
            .await
            .map_err(|e| match e {
                ValidationError::InvalidCredential => DestinationError::InvalidCredential,
                ValidationError::Unavailable => DestinationError::Unavailable,
            })?;
        if validated.provider_id != provider {
            return Err(DestinationError::Unsupported);
        }
        let now = Utc::now();
        let id = existing.as_ref().map_or_else(Uuid::now_v7, |a| a.id);
        let created_at = existing.as_ref().map_or(now, |a| a.created_at);
        let encrypted = encrypt_secret(key, token.as_bytes(), id.as_bytes())
            .map_err(|_| DestinationError::Repository(DestinationStoreError::Unavailable))?;

        sqlx::query(
            "INSERT INTO destination_accounts \
             (id, user_id, provider_id, external_username, encrypted_secret, enabled, \
              created_at, updated_at, last_verified_at, revoked_at) \
             VALUES ($1, $2, $3, $4, $5, TRUE, $6, $7, $7, NULL) \
             ON CONFLICT (user_id, provider_id) DO UPDATE SET \
                 external_username = EXCLUDED.external_username, \
                 encrypted_secret = EXCLUDED.encrypted_secret, \
                 enabled = TRUE, updated_at = EXCLUDED.updated_at, \
                 last_verified_at = EXCLUDED.last_verified_at, revoked_at = NULL",
        )
        .bind(id)
        .bind(user_id)
        .bind(provider.as_str())
        .bind(&validated.username)
        .bind(&encrypted)
        .bind(created_at)
        .bind(now)
        .execute(self.pool()?)
        .await
        .map_err(|_| DestinationError::Repository(DestinationStoreError::Unavailable))?;

        Ok(DestinationStatus {
            provider_id: provider.as_str().to_owned(),
            username: validated.username,
            enabled: true,
            connected_at: created_at,
            last_verified_at: Some(now),
            revoked: false,
        })
    }

    pub async fn status(
        &self,
        caller: &Principal,
    ) -> Result<Vec<DestinationStatus>, DestinationError> {
        self.credential_key()?;
        let rows = sqlx::query_as::<_, AccountRow>(&format!(
            "{ACCOUNT_SELECT} WHERE user_id = $1 ORDER BY provider_id"
        ))
        .bind(caller.user_id.as_uuid())
        .fetch_all(self.pool()?)
        .await
        .map_err(|_| DestinationError::Repository(DestinationStoreError::Unavailable))?;
        Ok(rows.iter().map(AccountRow::status).collect())
    }

    pub async fn set_enabled(
        &self,
        caller: &Principal,
        provider_id: &str,
        enabled: bool,
    ) -> Result<DestinationStatus, DestinationError> {
        let provider =
            DestinationProvider::parse(provider_id).ok_or(DestinationError::Unsupported)?;
        self.credential_key()?;
        let user_id = caller.user_id.as_uuid();
        let acct = self
            .find(user_id, provider.as_str())
            .await?
            .ok_or(DestinationError::NotFound)?;
        let updated = sqlx::query(
            "UPDATE destination_accounts SET enabled = $2, updated_at = CURRENT_TIMESTAMP WHERE id = $1",
        )
        .bind(acct.id)
        .bind(enabled)
        .execute(self.pool()?)
        .await
        .map_err(|_| DestinationError::Repository(DestinationStoreError::Unavailable))?
        .rows_affected();
        if updated == 0 {
            return Err(DestinationError::NotFound);
        }
        Ok(self
            .find(user_id, provider.as_str())
            .await?
            .ok_or(DestinationError::NotFound)?
            .status())
    }

    pub async fn disconnect(
        &self,
        caller: &Principal,
        provider_id: &str,
    ) -> Result<(), DestinationError> {
        let provider =
            DestinationProvider::parse(provider_id).ok_or(DestinationError::Unsupported)?;
        self.credential_key()?;
        let acct = self
            .find(caller.user_id.as_uuid(), provider.as_str())
            .await?
            .ok_or(DestinationError::NotFound)?;
        let revoked = sqlx::query(
            "UPDATE destination_accounts SET revoked_at = CURRENT_TIMESTAMP, updated_at = CURRENT_TIMESTAMP \
             WHERE id = $1 AND revoked_at IS NULL",
        )
        .bind(acct.id)
        .execute(self.pool()?)
        .await
        .map_err(|_| DestinationError::Repository(DestinationStoreError::Unavailable))?
        .rows_affected();
        if revoked == 0 {
            return Err(DestinationError::NotFound);
        }
        Ok(())
    }

    pub async fn enabled_credential(
        &self,
        user_id: Uuid,
        provider_id: &str,
    ) -> Result<Option<DestinationCredential>, DestinationError> {
        let provider =
            DestinationProvider::parse(provider_id).ok_or(DestinationError::Unsupported)?;
        let key = self.credential_key()?;
        let Some(acct) = self.find(user_id, provider.as_str()).await? else {
            return Ok(None);
        };
        if !acct.enabled || acct.revoked_at.is_some() {
            return Ok(None);
        }
        let plain = decrypt_secret(key, &acct.encrypted_secret, acct.id.as_bytes())
            .map_err(|_| DestinationError::Repository(DestinationStoreError::InvalidData))?;
        let token = String::from_utf8(plain)
            .map_err(|_| DestinationError::Repository(DestinationStoreError::InvalidData))?;
        Ok(Some(DestinationCredential {
            destination_id: acct.id,
            provider_id: provider,
            username: acct.external_username,
            token,
        }))
    }

    pub async fn enabled_destinations(
        &self,
        user_id: Uuid,
    ) -> Result<Vec<(Uuid, String)>, DestinationError> {
        sqlx::query_as::<_, (Uuid, String)>(
            "SELECT id, provider_id FROM destination_accounts \
             WHERE user_id = $1 AND enabled AND revoked_at IS NULL ORDER BY provider_id",
        )
        .bind(user_id)
        .fetch_all(self.pool()?)
        .await
        .map_err(|_| DestinationError::Repository(DestinationStoreError::Unavailable))
    }
}

fn timestamp<S: serde::Serializer>(value: &DateTime<Utc>, s: S) -> Result<S::Ok, S::Error> {
    s.serialize_str(&value.to_rfc3339())
}

fn optional_timestamp<S: serde::Serializer>(
    value: &Option<DateTime<Utc>>,
    s: S,
) -> Result<S::Ok, S::Error> {
    match value {
        Some(v) => s.serialize_some(&v.to_rfc3339()),
        None => s.serialize_none(),
    }
}
