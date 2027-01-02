//! Per-app facade logins (Subsonic & Navidrome), backed directly by PostgreSQL.

use std::{fmt, sync::Arc};

use chrono::{DateTime, Utc};
use md5::{Digest, Md5};
use sqlx::PgPool;
use subtle::ConstantTimeEq;
use thiserror::Error;
use tracing::warn;
use uuid::Uuid;

use crate::auth::users::CredentialStoreError;
use crate::auth::users::domain::{Principal, UserId, UserRole};
use crate::auth::users::secrets::{
    CredentialKey, SecretError, decrypt_secret, encrypt_secret, generate_app_secret, lookup_digest,
};
use crate::auth::users::service::AuthError;
use crate::auth::users::throttle::{LoginThrottle, LoginThrottleConfig};
use crate::platform::{clock::Clock, request::RequestContext};

pub mod domain {
    pub use super::{Facade, FacadeAccount, FacadeAccountId, FacadePrincipal, PresentedAuth};
}

pub mod provisioning {
    pub use super::{
        FacadeProvisioningError, FacadeProvisioningService, IssuedAccount, IssuedCredential,
        OwnedFacadeAccount,
    };
}

pub fn credentials(
    pool: PgPool,
    key: CredentialKey,
    throttle: LoginThrottleConfig,
) -> FacadeCredentialService {
    FacadeCredentialService::new(pool, key, throttle)
}

pub fn provision(pool: PgPool) -> FacadeProvisioningService {
    FacadeProvisioningService::new(pool)
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Facade {
    Subsonic,
    Navidrome,
}

impl Facade {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Subsonic => "subsonic",
            Self::Navidrome => "navidrome",
        }
    }
    pub fn parse(value: &str) -> Option<Self> {
        match value {
            "subsonic" => Some(Self::Subsonic),
            "navidrome" => Some(Self::Navidrome),
            _ => None,
        }
    }
}

impl fmt::Display for Facade {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.as_str())
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct FacadeAccountId(Uuid);

impl FacadeAccountId {
    pub fn from_uuid(value: Uuid) -> Self {
        Self(value)
    }
    pub fn as_uuid(self) -> Uuid {
        self.0
    }
}

impl fmt::Display for FacadeAccountId {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        self.0.fmt(f)
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FacadeAccount {
    pub id: FacadeAccountId,
    pub user_id: UserId,
    pub facade: Facade,
    pub username: String,
    pub label: String,
    pub migrated: bool,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FacadePrincipal {
    pub user_id: UserId,
    pub account_id: FacadeAccountId,
    pub facade: Facade,
    pub username: String,
}

impl FacadePrincipal {
    fn of(a: &FacadeAccount) -> Self {
        Self {
            user_id: a.user_id,
            account_id: a.id,
            facade: a.facade,
            username: a.username.clone(),
        }
    }
    pub fn actor(&self) -> Principal {
        Principal {
            user_id: self.user_id,
            role: UserRole::Member,
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum PresentedAuth {
    Password {
        username: String,
        password: String,
    },
    Token {
        username: String,
        token: String,
        salt: String,
    },
    ApiKey {
        secret: String,
    },
}

const ACCOUNT_COLS: &str = "a.id, a.user_id, a.facade, a.username, a.label, a.migrated";
type AccountRow = (Uuid, Uuid, String, String, String, bool);

fn decode_account(
    (id, user_id, facade, username, label, migrated): AccountRow,
) -> Result<FacadeAccount, CredentialStoreError> {
    Ok(FacadeAccount {
        id: FacadeAccountId::from_uuid(id),
        user_id: UserId::from_uuid(user_id),
        facade: Facade::parse(&facade).ok_or(CredentialStoreError::InvalidData)?,
        username,
        label,
        migrated,
    })
}

pub struct FacadeCredentialService {
    pool: PgPool,
    key: Arc<CredentialKey>,
    throttle: LoginThrottle,
}

impl FacadeCredentialService {
    pub fn new(pool: PgPool, key: CredentialKey, throttle_config: LoginThrottleConfig) -> Self {
        Self {
            pool,
            key: Arc::new(key),
            throttle: LoginThrottle::new(throttle_config, Clock::system()),
        }
    }

    pub fn key(&self) -> &CredentialKey {
        &self.key
    }

    pub async fn authenticate(
        &self,
        facade: Facade,
        presented: &PresentedAuth,
        context: &RequestContext,
    ) -> Result<FacadePrincipal, AuthError> {
        let acct = match presented {
            PresentedAuth::ApiKey { .. } => None,
            PresentedAuth::Token { username, .. } | PresentedAuth::Password { username, .. } => {
                Some(format!("{}:{}", facade.as_str(), username.to_lowercase()))
            }
        };
        self.throttled(acct.as_deref(), context, async {
            match presented {
                PresentedAuth::ApiKey { secret } => self.auth_api_key(facade, secret).await,
                PresentedAuth::Token {
                    username,
                    token,
                    salt,
                } => self
                    .auth_password(facade, username, &|c| token_matches(c, salt, token))
                    .await
                    .map(|(p, _)| p),
                PresentedAuth::Password { username, password } => self
                    .auth_password(facade, username, &|c| {
                        c.as_bytes().ct_eq(password.as_bytes()).into()
                    })
                    .await
                    .map(|(p, _)| p),
            }
        })
        .await
    }

    pub async fn authenticate_password(
        &self,
        facade: Facade,
        username: &str,
        password: &str,
        context: &RequestContext,
    ) -> Result<(FacadePrincipal, Uuid), AuthError> {
        let key = format!("{}:{}", facade.as_str(), username.to_lowercase());
        self.throttled(Some(&key), context, async {
            self.auth_password(facade, username, &|c| {
                c.as_bytes().ct_eq(password.as_bytes()).into()
            })
            .await
        })
        .await
    }

    pub async fn active_credential(
        &self,
        facade: Facade,
        credential_id: Uuid,
    ) -> Result<Option<FacadePrincipal>, AuthError> {
        let row = sqlx::query_as::<_, AccountRow>(&format!(
            "SELECT {ACCOUNT_COLS} FROM facade_app_passwords p \
             JOIN facade_accounts a ON a.id = p.facade_account_id \
             WHERE p.id = $1 AND p.revoked_at IS NULL AND a.revoked_at IS NULL"
        ))
        .bind(credential_id)
        .fetch_optional(&self.pool)
        .await
        .map_err(|_| CredentialStoreError::Unavailable)?;
        let acct = row.map(decode_account).transpose()?;
        Ok(acct
            .filter(|a| a.facade == facade)
            .map(|a| FacadePrincipal::of(&a)))
    }

    async fn auth_api_key(
        &self,
        facade: Facade,
        secret: &str,
    ) -> Result<FacadePrincipal, AuthError> {
        let digest = lookup_digest(secret);
        let row = sqlx::query_as::<_, AccountRow>(&format!(
            "SELECT {ACCOUNT_COLS} FROM facade_api_keys k \
             JOIN facade_accounts a ON a.id = k.facade_account_id \
             WHERE k.lookup_digest = $1 AND k.revoked_at IS NULL AND a.revoked_at IS NULL"
        ))
        .bind(digest.as_slice())
        .fetch_optional(&self.pool)
        .await
        .map_err(|_| CredentialStoreError::Unavailable)?;
        match row.map(decode_account).transpose()? {
            Some(a) if a.facade == facade => Ok(FacadePrincipal::of(&a)),
            _ => Err(AuthError::InvalidCredentials),
        }
    }

    async fn auth_password(
        &self,
        facade: Facade,
        username: &str,
        matches: &(dyn Fn(&str) -> bool + Send + Sync),
    ) -> Result<(FacadePrincipal, Uuid), AuthError> {
        let row = sqlx::query_as::<_, AccountRow>(&format!(
            "SELECT {ACCOUNT_COLS} FROM facade_accounts a \
             WHERE a.facade = $1 AND lower(a.username) = lower($2) AND a.revoked_at IS NULL"
        ))
        .bind(facade.as_str())
        .bind(username)
        .fetch_optional(&self.pool)
        .await
        .map_err(|_| CredentialStoreError::Unavailable)?;
        let Some(acct) = row.map(decode_account).transpose()? else {
            return Err(AuthError::InvalidCredentials);
        };
        let creds = sqlx::query_as::<_, (Uuid, Uuid, Vec<u8>)>(
            "SELECT id, secret_context, encrypted_secret FROM facade_app_passwords \
             WHERE facade_account_id = $1 AND revoked_at IS NULL ORDER BY created_at, id",
        )
        .bind(acct.id.as_uuid())
        .fetch_all(&self.pool)
        .await
        .map_err(|_| CredentialStoreError::Unavailable)?;
        for (cred_id, ctx, enc) in creds {
            let Ok(raw) = decrypt_secret(&self.key, &enc, ctx.as_bytes()) else {
                warn!(credential = %cred_id, "undecryptable stored app password");
                continue;
            };
            let Ok(candidate) = String::from_utf8(raw) else {
                continue;
            };
            if matches(&candidate) {
                return Ok((FacadePrincipal::of(&acct), cred_id));
            }
        }
        Err(AuthError::InvalidCredentials)
    }

    async fn throttled<T>(
        &self,
        account: Option<&str>,
        context: &RequestContext,
        check: impl std::future::Future<Output = Result<T, AuthError>>,
    ) -> Result<T, AuthError> {
        let ip = context.client_ip();
        if !self.throttle.allowed(account, ip) {
            warn!(
                request_id = context.request_id().as_str(),
                "authentication attempt refused by throttle"
            );
            return Err(AuthError::InvalidCredentials);
        }
        match check.await {
            Err(AuthError::InvalidCredentials) => {
                self.throttle.record_failure(account, ip);
                Err(AuthError::InvalidCredentials)
            }
            res => res,
        }
    }
}

fn token_matches(password: &str, salt: &str, token_hex: &str) -> bool {
    let Ok(expected) = hex::decode(token_hex) else {
        return false;
    };
    let mut h = Md5::new();
    h.update(password.as_bytes());
    h.update(salt.as_bytes());
    h.finalize().as_slice().ct_eq(&expected).into()
}

#[derive(Debug, Error)]
pub enum FacadeProvisioningError {
    #[error("user was not found")]
    UserNotFound,
    #[error("facade account was not found")]
    AccountNotFound,
    #[error("that username is already taken on this facade")]
    UsernameTaken,
    #[error("usernames are 1 to 64 letters, digits, or . _ - @ +")]
    InvalidUsername,
    #[error("labels are 1 to 200 characters with no control characters")]
    InvalidLabel,
    #[error("credential storage failed: {0}")]
    Storage(#[source] Box<dyn std::error::Error + Send + Sync>),
    #[error("credential secret could not be encrypted")]
    Secret(#[from] SecretError),
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct OwnedFacadeAccount {
    pub account: FacadeAccount,
    pub created_at: DateTime<Utc>,
}

#[derive(Debug, Clone)]
pub struct IssuedAccount {
    pub account: OwnedFacadeAccount,
    pub credential: IssuedCredential,
}

#[derive(Debug, Clone)]
pub struct IssuedCredential {
    pub account_id: FacadeAccountId,
    pub credential_id: Uuid,
    pub secret: String,
}

pub struct FacadeProvisioningService {
    pool: PgPool,
}

impl FacadeProvisioningService {
    pub fn new(pool: PgPool) -> Self {
        Self { pool }
    }

    pub async fn create_account(
        &self,
        key: &CredentialKey,
        owner: &str,
        facade: Facade,
        username: &str,
        label: &str,
    ) -> Result<IssuedCredential, FacadeProvisioningError> {
        let user_id = self.owner_id(owner).await?;
        self.create_with_secret(key, user_id, facade, username, label, generate_app_secret())
            .await
            .map(|i| i.credential)
    }

    pub async fn create_account_for(
        &self,
        key: &CredentialKey,
        user_id: UserId,
        facade: Facade,
        username: &str,
        label: &str,
    ) -> Result<IssuedAccount, FacadeProvisioningError> {
        self.create_with_secret(key, user_id, facade, username, label, generate_app_secret())
            .await
    }

    #[cfg(any(test, feature = "test-support"))]
    pub async fn create_account_with_known_secret(
        &self,
        key: &CredentialKey,
        owner: &str,
        facade: Facade,
        username: &str,
        label: &str,
        secret: &str,
    ) -> Result<IssuedCredential, FacadeProvisioningError> {
        let user_id = self.owner_id(owner).await?;
        self.create_with_secret(key, user_id, facade, username, label, secret.to_owned())
            .await
            .map(|i| i.credential)
    }

    pub async fn add_app_password(
        &self,
        key: &CredentialKey,
        account_id: FacadeAccountId,
        label: &str,
    ) -> Result<IssuedCredential, FacadeProvisioningError> {
        let label = valid_label(label)?;
        if self.active_owner(account_id).await?.is_none() {
            return Err(FacadeProvisioningError::AccountNotFound);
        }
        let secret = generate_app_secret();
        let cred_id = Uuid::now_v7();
        let enc = encrypt_secret(key, secret.as_bytes(), cred_id.as_bytes())?;
        insert_password(&self.pool, cred_id, account_id, label, &enc).await?;
        Ok(IssuedCredential {
            account_id,
            credential_id: cred_id,
            secret,
        })
    }

    pub async fn rotate_password_for(
        &self,
        key: &CredentialKey,
        user_id: UserId,
        account_id: FacadeAccountId,
    ) -> Result<IssuedCredential, FacadeProvisioningError> {
        if self.active_owner(account_id).await? != Some(user_id) {
            return Err(FacadeProvisioningError::AccountNotFound);
        }
        let secret = generate_app_secret();
        let cred_id = Uuid::now_v7();
        let enc = encrypt_secret(key, secret.as_bytes(), cred_id.as_bytes())?;
        let mut tx = self.pool.begin().await.map_err(store_err)?;
        sqlx::query(
            "UPDATE facade_app_passwords SET revoked_at = CURRENT_TIMESTAMP \
             WHERE facade_account_id = $1 AND revoked_at IS NULL",
        )
        .bind(account_id.as_uuid())
        .execute(&mut *tx)
        .await
        .map_err(store_err)?;
        insert_password(&mut *tx, cred_id, account_id, "rotated", &enc).await?;
        tx.commit().await.map_err(store_err)?;
        Ok(IssuedCredential {
            account_id,
            credential_id: cred_id,
            secret,
        })
    }

    pub async fn list_accounts(
        &self,
        owner: &str,
    ) -> Result<Vec<OwnedFacadeAccount>, FacadeProvisioningError> {
        let user_id = self.owner_id(owner).await?;
        self.accounts_of(user_id).await
    }

    pub async fn accounts_of(
        &self,
        user_id: UserId,
    ) -> Result<Vec<OwnedFacadeAccount>, FacadeProvisioningError> {
        type OwnedRow = (Uuid, Uuid, String, String, String, bool, DateTime<Utc>);
        let rows: Vec<OwnedRow> = sqlx::query_as(&format!(
            "SELECT {ACCOUNT_COLS}, a.created_at FROM facade_accounts a \
                 WHERE a.user_id = $1 AND a.revoked_at IS NULL \
                 ORDER BY a.facade, lower(a.username), a.id"
        ))
        .bind(user_id.as_uuid())
        .fetch_all(&self.pool)
        .await
        .map_err(store_err)?;
        rows.into_iter()
            .map(|(id, uid, f, u, l, m, created_at)| {
                decode_account((id, uid, f, u, l, m))
                    .map(|account| OwnedFacadeAccount {
                        account,
                        created_at,
                    })
                    .map_err(store_err)
            })
            .collect()
    }

    pub async fn revoke(&self, id: Uuid) -> Result<bool, FacadeProvisioningError> {
        for sql in [
            "UPDATE facade_accounts SET revoked_at = CURRENT_TIMESTAMP WHERE id = $1 AND revoked_at IS NULL",
            "UPDATE facade_app_passwords SET revoked_at = CURRENT_TIMESTAMP WHERE id = $1 AND revoked_at IS NULL",
            "UPDATE facade_api_keys SET revoked_at = CURRENT_TIMESTAMP WHERE id = $1 AND revoked_at IS NULL",
        ] {
            if sqlx::query(sql)
                .bind(id)
                .execute(&self.pool)
                .await
                .map_err(store_err)?
                .rows_affected()
                > 0
            {
                return Ok(true);
            }
        }
        Ok(false)
    }

    pub async fn revoke_account_for(
        &self,
        user_id: UserId,
        account_id: FacadeAccountId,
    ) -> Result<(), FacadeProvisioningError> {
        let rows = sqlx::query(
            "UPDATE facade_accounts SET revoked_at = CURRENT_TIMESTAMP \
             WHERE id = $1 AND user_id = $2 AND revoked_at IS NULL",
        )
        .bind(account_id.as_uuid())
        .bind(user_id.as_uuid())
        .execute(&self.pool)
        .await
        .map_err(store_err)?
        .rows_affected();
        if rows > 0 {
            Ok(())
        } else {
            Err(FacadeProvisioningError::AccountNotFound)
        }
    }

    async fn owner_id(&self, username: &str) -> Result<UserId, FacadeProvisioningError> {
        sqlx::query_scalar::<_, Uuid>("SELECT id FROM users WHERE lower(username) = lower($1)")
            .bind(username)
            .fetch_optional(&self.pool)
            .await
            .map_err(store_err)?
            .map(UserId::from_uuid)
            .ok_or(FacadeProvisioningError::UserNotFound)
    }

    async fn active_owner(
        &self,
        id: FacadeAccountId,
    ) -> Result<Option<UserId>, FacadeProvisioningError> {
        sqlx::query_scalar::<_, Uuid>(
            "SELECT user_id FROM facade_accounts WHERE id = $1 AND revoked_at IS NULL",
        )
        .bind(id.as_uuid())
        .fetch_optional(&self.pool)
        .await
        .map(|o| o.map(UserId::from_uuid))
        .map_err(store_err)
    }

    async fn create_with_secret(
        &self,
        key: &CredentialKey,
        user_id: UserId,
        facade: Facade,
        username: &str,
        label: &str,
        secret: String,
    ) -> Result<IssuedAccount, FacadeProvisioningError> {
        let username = valid_username(username)?;
        let label = valid_label(label)?;
        let account_id = FacadeAccountId::from_uuid(Uuid::now_v7());
        let created_at: DateTime<Utc> = sqlx::query_scalar(
            "INSERT INTO facade_accounts (id, user_id, facade, username, label) \
             VALUES ($1, $2, $3, $4, $5) RETURNING created_at",
        )
        .bind(account_id.as_uuid())
        .bind(user_id.as_uuid())
        .bind(facade.as_str())
        .bind(username)
        .bind(label)
        .fetch_one(&self.pool)
        .await
        .map_err(|e| match &e {
            sqlx::Error::Database(db) if db.code().as_deref() == Some("23505") => {
                FacadeProvisioningError::UsernameTaken
            }
            _ => store_err(e),
        })?;
        let cred_id = Uuid::now_v7();
        let enc = encrypt_secret(key, secret.as_bytes(), cred_id.as_bytes())?;
        insert_password(&self.pool, cred_id, account_id, label, &enc).await?;
        Ok(IssuedAccount {
            account: OwnedFacadeAccount {
                account: FacadeAccount {
                    id: account_id,
                    user_id,
                    facade,
                    username: username.to_owned(),
                    label: label.to_owned(),
                    migrated: false,
                },
                created_at,
            },
            credential: IssuedCredential {
                account_id,
                credential_id: cred_id,
                secret,
            },
        })
    }
}

async fn insert_password<'e>(
    exec: impl sqlx::PgExecutor<'e>,
    id: Uuid,
    account_id: FacadeAccountId,
    label: &str,
    enc: &[u8],
) -> Result<(), FacadeProvisioningError> {
    sqlx::query(
        "INSERT INTO facade_app_passwords (id, facade_account_id, label, encrypted_secret, secret_context) \
         VALUES ($1, $2, $3, $4, $1)",
    )
    .bind(id)
    .bind(account_id.as_uuid())
    .bind(label)
    .bind(enc)
    .execute(exec)
    .await
    .map_err(store_err)?;
    Ok(())
}

fn store_err(err: impl std::error::Error + Send + Sync + 'static) -> FacadeProvisioningError {
    FacadeProvisioningError::Storage(Box::new(err))
}

fn valid_username(raw: &str) -> Result<&str, FacadeProvisioningError> {
    let s = raw.trim();
    let ok = (1..=64).contains(&s.len())
        && s.bytes()
            .all(|b| b.is_ascii_alphanumeric() || b"._-@+".contains(&b));
    ok.then_some(s)
        .ok_or(FacadeProvisioningError::InvalidUsername)
}

fn valid_label(raw: &str) -> Result<&str, FacadeProvisioningError> {
    let s = raw.trim();
    let ok = (1..=200).contains(&s.chars().count()) && !s.chars().any(char::is_control);
    ok.then_some(s).ok_or(FacadeProvisioningError::InvalidLabel)
}
