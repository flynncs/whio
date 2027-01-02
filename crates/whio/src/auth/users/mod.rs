//! Native user directory, provisioning, credential sealing, and login throttling.

pub mod secrets;
pub mod throttle;

use std::fmt;

use sqlx::PgPool;
use thiserror::Error;
use uuid::Uuid;

pub use secrets::{CredentialKey, SecretError};
pub use throttle::{LoginThrottle, LoginThrottleConfig};

pub mod domain {
    pub use super::{Principal, User, UserId, UserRole};
}

pub mod service {
    pub use super::{AuthError, DirectoryUser, UserDirectory};
}

pub mod provisioning {
    pub use super::{ProvisioningError, ProvisioningService};
}

pub fn directory(pool: PgPool) -> UserDirectory {
    UserDirectory::new(pool)
}

pub fn provision(pool: PgPool) -> ProvisioningService {
    ProvisioningService::new(pool)
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct UserId(Uuid);

impl UserId {
    pub fn from_uuid(value: Uuid) -> Self {
        Self(value)
    }
    pub fn as_uuid(self) -> Uuid {
        self.0
    }
}

impl fmt::Display for UserId {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        self.0.fmt(f)
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum UserRole {
    #[default]
    Member,
    Admin,
}

impl UserRole {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Member => "member",
            Self::Admin => "admin",
        }
    }
    pub fn parse(value: &str) -> Option<Self> {
        match value {
            "member" => Some(Self::Member),
            "admin" => Some(Self::Admin),
            _ => None,
        }
    }
    pub fn is_admin(self) -> bool {
        matches!(self, Self::Admin)
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Principal {
    pub user_id: UserId,
    pub role: UserRole,
}

impl Principal {
    pub fn is_admin(&self) -> bool {
        self.role.is_admin()
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct User {
    pub id: UserId,
    pub username: String,
    pub display_name: String,
    pub role: UserRole,
}

pub type DirectoryUser = User;

#[derive(Debug, Clone, PartialEq, Eq, Error)]
pub enum CredentialStoreError {
    #[error("credential store unavailable")]
    Unavailable,
    #[error("credential store contains invalid data")]
    InvalidData,
}

#[derive(Debug, Clone, PartialEq, Eq, Error)]
pub enum AuthError {
    #[error("invalid credentials")]
    InvalidCredentials,
    #[error("credential storage failed")]
    Storage(#[from] CredentialStoreError),
}

pub struct UserDirectory {
    pool: PgPool,
}

fn decode_user(
    (id, username, display_name, role): (Uuid, String, String, String),
) -> Result<User, CredentialStoreError> {
    Ok(User {
        id: UserId::from_uuid(id),
        username,
        display_name,
        role: UserRole::parse(&role).ok_or(CredentialStoreError::InvalidData)?,
    })
}

impl UserDirectory {
    pub fn new(pool: PgPool) -> Self {
        Self { pool }
    }

    pub async fn user(&self, id: UserId) -> Result<Option<DirectoryUser>, CredentialStoreError> {
        sqlx::query_as::<_, (Uuid, String, String, String)>(
            "SELECT id, username, display_name, role FROM users WHERE id = $1",
        )
        .bind(id.as_uuid())
        .fetch_optional(&self.pool)
        .await
        .map_err(|_| CredentialStoreError::Unavailable)?
        .map(decode_user)
        .transpose()
    }

    pub async fn directory(
        &self,
        viewer: &Principal,
    ) -> Result<Vec<DirectoryUser>, CredentialStoreError> {
        let rows = sqlx::query_as::<_, (Uuid, String, String, String)>(
            "SELECT id, username, display_name, role FROM users ORDER BY lower(username), id",
        )
        .fetch_all(&self.pool)
        .await
        .map_err(|_| CredentialStoreError::Unavailable)?;
        let users = rows
            .into_iter()
            .map(decode_user)
            .collect::<Result<Vec<_>, _>>()?;
        if viewer.is_admin() {
            return Ok(users);
        }
        Ok(users
            .into_iter()
            .filter(|u| u.id == viewer.user_id)
            .collect())
    }

    pub async fn visible_user(
        &self,
        viewer: &Principal,
        username: &str,
    ) -> Result<Option<DirectoryUser>, CredentialStoreError> {
        let row = sqlx::query_as::<_, (Uuid, String, String, String)>(
            "SELECT id, username, display_name, role FROM users WHERE lower(username) = lower($1)",
        )
        .bind(username)
        .fetch_optional(&self.pool)
        .await
        .map_err(|_| CredentialStoreError::Unavailable)?;
        let user = row.map(decode_user).transpose()?;
        Ok(user.filter(|u| u.id == viewer.user_id || viewer.is_admin()))
    }
}

#[derive(Debug, Error)]
pub enum ProvisioningError {
    #[error("user was not found")]
    UserNotFound,
    #[error("a user with that username already exists")]
    UserAlreadyExists,
    #[error("credential storage failed: {0}")]
    Storage(#[source] sqlx::Error),
}

pub struct ProvisioningService {
    pool: PgPool,
}

impl ProvisioningService {
    pub fn new(pool: PgPool) -> Self {
        Self { pool }
    }

    pub async fn create_user(
        &self,
        username: &str,
        display_name: &str,
    ) -> Result<Uuid, ProvisioningError> {
        let id = Uuid::now_v7();
        sqlx::query("INSERT INTO users (id, username, display_name) VALUES ($1, $2, $3)")
            .bind(id)
            .bind(username)
            .bind(display_name)
            .execute(&self.pool)
            .await
            .map_err(|e| match &e {
                sqlx::Error::Database(db) if db.code().as_deref() == Some("23505") => {
                    ProvisioningError::UserAlreadyExists
                }
                _ => ProvisioningError::Storage(e),
            })?;
        Ok(id)
    }

    pub async fn assign_admin(&self, username: &str) -> Result<UserRole, ProvisioningError> {
        let user_id =
            sqlx::query_scalar::<_, Uuid>("SELECT id FROM users WHERE lower(username) = lower($1)")
                .bind(username)
                .fetch_optional(&self.pool)
                .await
                .map_err(ProvisioningError::Storage)?
                .ok_or(ProvisioningError::UserNotFound)?;
        sqlx::query("UPDATE users SET role = $1 WHERE id = $2")
            .bind(UserRole::Admin.as_str())
            .bind(user_id)
            .execute(&self.pool)
            .await
            .map_err(ProvisioningError::Storage)?;
        Ok(UserRole::Admin)
    }
}
