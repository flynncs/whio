use async_trait::async_trait;
use chrono::{DateTime, Utc};
use sqlx::PgPool;
use uuid::Uuid;

use super::domain::{ActiveSession, LinkedIdentity, NewSession, StoredSession};
use crate::features::auth::users::domain::UserId;

#[derive(Debug, thiserror::Error)]
pub enum NativeAuthStoreError {
    #[error("native auth storage is unavailable")]
    Unavailable,
    #[error("no user has that username")]
    UserNotFound,
    #[error("that identity is already linked")]
    AlreadyLinked,
    #[error("issuer and subject must each be 1 to 512 characters")]
    InvalidIdentity,
}

#[async_trait]
pub trait NativeAuthStore: Send + Sync {
    async fn link(
        &self,
        username: &str,
        issuer: &str,
        subject: &str,
    ) -> Result<LinkedIdentity, NativeAuthStoreError>;
    async fn unlink(&self, issuer: &str, subject: &str) -> Result<bool, NativeAuthStoreError>;
    async fn identities(&self, username: &str)
    -> Result<Vec<LinkedIdentity>, NativeAuthStoreError>;
    /// The linked identity, recording the sign-in.
    async fn sign_in(
        &self,
        issuer: &str,
        subject: &str,
        now: DateTime<Utc>,
    ) -> Result<Option<LinkedIdentity>, NativeAuthStoreError>;

    async fn insert_session(&self, session: NewSession) -> Result<(), NativeAuthStoreError>;
    /// The session behind `digest` if it is unrevoked, unexpired and was
    /// last used at or after `idle_cutoff`.
    async fn active_session(
        &self,
        digest: &[u8; 32],
        now: DateTime<Utc>,
        idle_cutoff: DateTime<Utc>,
    ) -> Result<Option<ActiveSession>, NativeAuthStoreError>;
    async fn touch_session(&self, id: Uuid, now: DateTime<Utc>)
    -> Result<(), NativeAuthStoreError>;
    async fn revoke_session(
        &self,
        digest: &[u8; 32],
        now: DateTime<Utc>,
    ) -> Result<bool, NativeAuthStoreError>;
    async fn revoke_user_sessions(
        &self,
        username: &str,
        now: DateTime<Utc>,
    ) -> Result<u64, NativeAuthStoreError>;
    /// The user's unrevoked, unexpired sessions used at or after `idle_cutoff`.
    async fn user_sessions(
        &self,
        user_id: UserId,
        now: DateTime<Utc>,
        idle_cutoff: DateTime<Utc>,
    ) -> Result<Vec<StoredSession>, NativeAuthStoreError>;
    async fn revoke_session_of(
        &self,
        user_id: UserId,
        id: Uuid,
        now: DateTime<Utc>,
    ) -> Result<bool, NativeAuthStoreError>;
    async fn revoke_other_sessions(
        &self,
        user_id: UserId,
        keep: Uuid,
        now: DateTime<Utc>,
    ) -> Result<u64, NativeAuthStoreError>;
    async fn delete_expired_sessions(
        &self,
        now: DateTime<Utc>,
        idle_cutoff: DateTime<Utc>,
    ) -> Result<u64, NativeAuthStoreError>;
}

pub struct PostgresNativeAuthStore {
    pool: PgPool,
}

impl PostgresNativeAuthStore {
    pub fn new(pool: PgPool) -> Self {
        Self { pool }
    }
}

fn unavailable(error: sqlx::Error) -> NativeAuthStoreError {
    tracing::error!(%error, "native auth storage failed");
    NativeAuthStoreError::Unavailable
}

type IdentityRow = (Uuid, Uuid, String, String);

fn identity((id, user_id, issuer, subject): IdentityRow) -> LinkedIdentity {
    LinkedIdentity {
        id,
        user_id: UserId::from_uuid(user_id),
        issuer,
        subject,
    }
}

#[async_trait]
impl NativeAuthStore for PostgresNativeAuthStore {
    async fn link(
        &self,
        username: &str,
        issuer: &str,
        subject: &str,
    ) -> Result<LinkedIdentity, NativeAuthStoreError> {
        let result = sqlx::query_as::<_, IdentityRow>(
            "INSERT INTO oidc_identities (id, user_id, issuer, subject)
             SELECT $1, u.id, $3, $4 FROM users u WHERE lower(u.username) = lower($2)
             RETURNING id, user_id, issuer, subject",
        )
        .bind(Uuid::now_v7())
        .bind(username)
        .bind(issuer)
        .bind(subject)
        .fetch_optional(&self.pool)
        .await;
        match result {
            Ok(Some(row)) => Ok(identity(row)),
            Ok(None) => Err(NativeAuthStoreError::UserNotFound),
            Err(sqlx::Error::Database(error)) if error.is_unique_violation() => {
                Err(NativeAuthStoreError::AlreadyLinked)
            }
            Err(error) => Err(unavailable(error)),
        }
    }

    async fn unlink(&self, issuer: &str, subject: &str) -> Result<bool, NativeAuthStoreError> {
        let result = sqlx::query("DELETE FROM oidc_identities WHERE issuer = $1 AND subject = $2")
            .bind(issuer)
            .bind(subject)
            .execute(&self.pool)
            .await
            .map_err(unavailable)?;
        Ok(result.rows_affected() > 0)
    }

    async fn identities(
        &self,
        username: &str,
    ) -> Result<Vec<LinkedIdentity>, NativeAuthStoreError> {
        let exists: Option<(Uuid,)> =
            sqlx::query_as("SELECT id FROM users WHERE lower(username) = lower($1)")
                .bind(username)
                .fetch_optional(&self.pool)
                .await
                .map_err(unavailable)?;
        let Some((user_id,)) = exists else {
            return Err(NativeAuthStoreError::UserNotFound);
        };
        Ok(sqlx::query_as::<_, IdentityRow>(
            "SELECT id, user_id, issuer, subject FROM oidc_identities
             WHERE user_id = $1 ORDER BY created_at, id",
        )
        .bind(user_id)
        .fetch_all(&self.pool)
        .await
        .map_err(unavailable)?
        .into_iter()
        .map(identity)
        .collect())
    }

    async fn sign_in(
        &self,
        issuer: &str,
        subject: &str,
        now: DateTime<Utc>,
    ) -> Result<Option<LinkedIdentity>, NativeAuthStoreError> {
        Ok(sqlx::query_as::<_, IdentityRow>(
            "UPDATE oidc_identities SET last_login_at = $3
             WHERE issuer = $1 AND subject = $2
             RETURNING id, user_id, issuer, subject",
        )
        .bind(issuer)
        .bind(subject)
        .bind(now)
        .fetch_optional(&self.pool)
        .await
        .map_err(unavailable)?
        .map(identity))
    }

    async fn insert_session(&self, session: NewSession) -> Result<(), NativeAuthStoreError> {
        sqlx::query(
            "INSERT INTO web_sessions
                 (id, token_digest, user_id, identity_id, created_at, last_seen_at, expires_at)
             VALUES ($1, $2, $3, $4, $5, $5, $6)",
        )
        .bind(session.id)
        .bind(&session.digest[..])
        .bind(session.user_id.as_uuid())
        .bind(session.identity_id)
        .bind(session.now)
        .bind(session.expires_at)
        .execute(&self.pool)
        .await
        .map_err(unavailable)?;
        Ok(())
    }

    async fn active_session(
        &self,
        digest: &[u8; 32],
        now: DateTime<Utc>,
        idle_cutoff: DateTime<Utc>,
    ) -> Result<Option<ActiveSession>, NativeAuthStoreError> {
        Ok(sqlx::query_as::<_, (Uuid, Uuid, DateTime<Utc>)>(
            "SELECT id, user_id, last_seen_at FROM web_sessions
             WHERE token_digest = $1 AND revoked_at IS NULL
               AND expires_at > $2 AND last_seen_at >= $3",
        )
        .bind(&digest[..])
        .bind(now)
        .bind(idle_cutoff)
        .fetch_optional(&self.pool)
        .await
        .map_err(unavailable)?
        .map(|(id, user_id, last_seen_at)| ActiveSession {
            id,
            user_id: UserId::from_uuid(user_id),
            last_seen_at,
        }))
    }

    async fn touch_session(
        &self,
        id: Uuid,
        now: DateTime<Utc>,
    ) -> Result<(), NativeAuthStoreError> {
        sqlx::query("UPDATE web_sessions SET last_seen_at = $2 WHERE id = $1")
            .bind(id)
            .bind(now)
            .execute(&self.pool)
            .await
            .map_err(unavailable)?;
        Ok(())
    }

    async fn revoke_session(
        &self,
        digest: &[u8; 32],
        now: DateTime<Utc>,
    ) -> Result<bool, NativeAuthStoreError> {
        let result = sqlx::query(
            "UPDATE web_sessions SET revoked_at = $2
             WHERE token_digest = $1 AND revoked_at IS NULL",
        )
        .bind(&digest[..])
        .bind(now)
        .execute(&self.pool)
        .await
        .map_err(unavailable)?;
        Ok(result.rows_affected() > 0)
    }

    async fn revoke_user_sessions(
        &self,
        username: &str,
        now: DateTime<Utc>,
    ) -> Result<u64, NativeAuthStoreError> {
        let exists: Option<(Uuid,)> =
            sqlx::query_as("SELECT id FROM users WHERE lower(username) = lower($1)")
                .bind(username)
                .fetch_optional(&self.pool)
                .await
                .map_err(unavailable)?;
        let Some((user_id,)) = exists else {
            return Err(NativeAuthStoreError::UserNotFound);
        };
        let result = sqlx::query(
            "UPDATE web_sessions SET revoked_at = $2 WHERE user_id = $1 AND revoked_at IS NULL",
        )
        .bind(user_id)
        .bind(now)
        .execute(&self.pool)
        .await
        .map_err(unavailable)?;
        Ok(result.rows_affected())
    }

    async fn user_sessions(
        &self,
        user_id: UserId,
        now: DateTime<Utc>,
        idle_cutoff: DateTime<Utc>,
    ) -> Result<Vec<StoredSession>, NativeAuthStoreError> {
        let rows = sqlx::query_as::<_, (Uuid, DateTime<Utc>, DateTime<Utc>, DateTime<Utc>)>(
            "SELECT id, created_at, last_seen_at, expires_at FROM web_sessions
             WHERE user_id = $1 AND revoked_at IS NULL
               AND expires_at > $2 AND last_seen_at >= $3",
        )
        .bind(user_id.as_uuid())
        .bind(now)
        .bind(idle_cutoff)
        .fetch_all(&self.pool)
        .await
        .map_err(unavailable)?;
        Ok(rows
            .into_iter()
            .map(|(id, created_at, last_seen_at, expires_at)| StoredSession {
                id,
                created_at,
                last_seen_at,
                expires_at,
            })
            .collect())
    }

    async fn revoke_session_of(
        &self,
        user_id: UserId,
        id: Uuid,
        now: DateTime<Utc>,
    ) -> Result<bool, NativeAuthStoreError> {
        let result = sqlx::query(
            "UPDATE web_sessions SET revoked_at = $3
             WHERE id = $1 AND user_id = $2 AND revoked_at IS NULL",
        )
        .bind(id)
        .bind(user_id.as_uuid())
        .bind(now)
        .execute(&self.pool)
        .await
        .map_err(unavailable)?;
        Ok(result.rows_affected() > 0)
    }

    async fn revoke_other_sessions(
        &self,
        user_id: UserId,
        keep: Uuid,
        now: DateTime<Utc>,
    ) -> Result<u64, NativeAuthStoreError> {
        let result = sqlx::query(
            "UPDATE web_sessions SET revoked_at = $3
             WHERE user_id = $1 AND id <> $2 AND revoked_at IS NULL",
        )
        .bind(user_id.as_uuid())
        .bind(keep)
        .bind(now)
        .execute(&self.pool)
        .await
        .map_err(unavailable)?;
        Ok(result.rows_affected())
    }

    async fn delete_expired_sessions(
        &self,
        now: DateTime<Utc>,
        idle_cutoff: DateTime<Utc>,
    ) -> Result<u64, NativeAuthStoreError> {
        let result = sqlx::query(
            "DELETE FROM web_sessions
             WHERE expires_at <= $1 OR last_seen_at < $2 OR revoked_at IS NOT NULL",
        )
        .bind(now)
        .bind(idle_cutoff)
        .execute(&self.pool)
        .await
        .map_err(unavailable)?;
        Ok(result.rows_affected())
    }
}
