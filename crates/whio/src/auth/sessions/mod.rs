//! Native sign-in: OIDC provider identities and server-side web sessions over PostgreSQL.

pub mod login;

use std::{fmt, time::Duration};

use chrono::{DateTime, Utc};
use sqlx::PgPool;
use thiserror::Error;
use uuid::Uuid;

use crate::auth::users::domain::UserId;
use crate::platform::clock::Clock;

pub use login::OidcLogin;

pub mod domain {
    pub use super::{ActiveSession, LinkedIdentity, SessionPolicy, SessionSummary, SessionToken};
}

pub fn service(pool: PgPool) -> NativeAuthService {
    NativeAuthService::new(pool, Clock::system(), SessionPolicy::default())
}

#[derive(Clone, PartialEq, Eq)]
pub struct SessionToken(String);

impl SessionToken {
    fn generate() -> Self {
        Self(crate::auth::users::secrets::generate_app_secret())
    }
    pub fn from_cookie(value: &str) -> Self {
        Self(value.to_owned())
    }
    pub fn expose(&self) -> &str {
        &self.0
    }
    fn digest(&self) -> [u8; 32] {
        crate::auth::users::secrets::lookup_digest(&self.0)
    }
}

impl fmt::Debug for SessionToken {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("SessionToken(<redacted>)")
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LinkedIdentity {
    pub id: Uuid,
    pub user_id: UserId,
    pub issuer: String,
    pub subject: String,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ActiveSession {
    pub id: Uuid,
    pub user_id: UserId,
    pub last_seen_at: DateTime<Utc>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SessionSummary {
    pub id: Uuid,
    pub created_at: DateTime<Utc>,
    pub last_seen_at: DateTime<Utc>,
    pub ends_at: DateTime<Utc>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct SessionPolicy {
    pub idle: Duration,
    pub absolute: Duration,
    pub touch_after: Duration,
}

impl Default for SessionPolicy {
    fn default() -> Self {
        Self {
            idle: Duration::from_secs(30 * 24 * 3600),
            absolute: Duration::from_secs(90 * 24 * 3600),
            touch_after: Duration::from_secs(5 * 60),
        }
    }
}

#[derive(Debug, Error)]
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

fn unavailable(error: sqlx::Error) -> NativeAuthStoreError {
    tracing::error!(%error, "native auth storage failed");
    NativeAuthStoreError::Unavailable
}

fn decode_identity((id, user_id, issuer, subject): (Uuid, Uuid, String, String)) -> LinkedIdentity {
    LinkedIdentity {
        id,
        user_id: UserId::from_uuid(user_id),
        issuer,
        subject,
    }
}

fn chrono_dur(d: Duration) -> chrono::Duration {
    chrono::Duration::from_std(d).expect("session durations fit")
}

pub struct NativeAuthService {
    pool: PgPool,
    clock: Clock,
    policy: SessionPolicy,
    trusted_origin: Option<String>,
}

impl NativeAuthService {
    pub fn new(pool: PgPool, clock: Clock, policy: SessionPolicy) -> Self {
        Self {
            pool,
            clock,
            policy,
            trusted_origin: None,
        }
    }

    pub fn with_trusted_origin(mut self, public_url: &reqwest::Url) -> Self {
        self.trusted_origin = Some(public_url.origin().ascii_serialization());
        self
    }

    pub fn trusted_origin(&self) -> Option<&str> {
        self.trusted_origin.as_deref()
    }

    pub fn policy(&self) -> SessionPolicy {
        self.policy
    }

    fn idle_cutoff(&self, now: DateTime<Utc>) -> DateTime<Utc> {
        now - chrono_dur(self.policy.idle)
    }

    pub async fn link(
        &self,
        username: &str,
        issuer: &str,
        subject: &str,
    ) -> Result<LinkedIdentity, NativeAuthStoreError> {
        let valid = |v: &str| (1..=512).contains(&v.chars().count());
        if !valid(issuer) || !valid(subject) {
            return Err(NativeAuthStoreError::InvalidIdentity);
        }
        let res = sqlx::query_as::<_, (Uuid, Uuid, String, String)>(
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
        match res {
            Ok(Some(row)) => Ok(decode_identity(row)),
            Ok(None) => Err(NativeAuthStoreError::UserNotFound),
            Err(sqlx::Error::Database(e)) if e.is_unique_violation() => {
                Err(NativeAuthStoreError::AlreadyLinked)
            }
            Err(e) => Err(unavailable(e)),
        }
    }

    pub async fn unlink(&self, issuer: &str, subject: &str) -> Result<bool, NativeAuthStoreError> {
        let r = sqlx::query("DELETE FROM oidc_identities WHERE issuer = $1 AND subject = $2")
            .bind(issuer)
            .bind(subject)
            .execute(&self.pool)
            .await
            .map_err(unavailable)?;
        Ok(r.rows_affected() > 0)
    }

    pub async fn identities(
        &self,
        username: &str,
    ) -> Result<Vec<LinkedIdentity>, NativeAuthStoreError> {
        let user_id: Uuid =
            sqlx::query_scalar("SELECT id FROM users WHERE lower(username) = lower($1)")
                .bind(username)
                .fetch_optional(&self.pool)
                .await
                .map_err(unavailable)?
                .ok_or(NativeAuthStoreError::UserNotFound)?;
        Ok(sqlx::query_as::<_, (Uuid, Uuid, String, String)>(
            "SELECT id, user_id, issuer, subject FROM oidc_identities \
             WHERE user_id = $1 ORDER BY created_at, id",
        )
        .bind(user_id)
        .fetch_all(&self.pool)
        .await
        .map_err(unavailable)?
        .into_iter()
        .map(decode_identity)
        .collect())
    }

    pub async fn identity_sign_in(
        &self,
        issuer: &str,
        subject: &str,
    ) -> Result<Option<LinkedIdentity>, NativeAuthStoreError> {
        Ok(sqlx::query_as::<_, (Uuid, Uuid, String, String)>(
            "UPDATE oidc_identities SET last_login_at = $3 \
             WHERE issuer = $1 AND subject = $2 \
             RETURNING id, user_id, issuer, subject",
        )
        .bind(issuer)
        .bind(subject)
        .bind(self.clock.now())
        .fetch_optional(&self.pool)
        .await
        .map_err(unavailable)?
        .map(decode_identity))
    }

    pub async fn start_session(
        &self,
        user_id: UserId,
        identity_id: Option<Uuid>,
    ) -> Result<SessionToken, NativeAuthStoreError> {
        let now = self.clock.now();
        let _ = sqlx::query(
            "DELETE FROM web_sessions WHERE expires_at <= $1 OR last_seen_at < $2 OR revoked_at IS NOT NULL",
        )
        .bind(now)
        .bind(self.idle_cutoff(now))
        .execute(&self.pool)
        .await
        .map_err(unavailable)?;
        let token = SessionToken::generate();
        let digest = token.digest();
        sqlx::query(
            "INSERT INTO web_sessions \
             (id, token_digest, user_id, identity_id, created_at, last_seen_at, expires_at) \
             VALUES ($1, $2, $3, $4, $5, $5, $6)",
        )
        .bind(Uuid::now_v7())
        .bind(&digest[..])
        .bind(user_id.as_uuid())
        .bind(identity_id)
        .bind(now)
        .bind(now + chrono_dur(self.policy.absolute))
        .execute(&self.pool)
        .await
        .map_err(unavailable)?;
        Ok(token)
    }

    pub async fn resolve(
        &self,
        token: &SessionToken,
    ) -> Result<Option<UserId>, NativeAuthStoreError> {
        Ok(self.resolve_session(token).await?.map(|s| s.user_id))
    }

    pub async fn resolve_session(
        &self,
        token: &SessionToken,
    ) -> Result<Option<ActiveSession>, NativeAuthStoreError> {
        let now = self.clock.now();
        let digest = token.digest();
        let Some((id, user_id, last_seen_at)) = sqlx::query_as::<_, (Uuid, Uuid, DateTime<Utc>)>(
            "SELECT id, user_id, last_seen_at FROM web_sessions \
             WHERE token_digest = $1 AND revoked_at IS NULL \
               AND expires_at > $2 AND last_seen_at >= $3",
        )
        .bind(&digest[..])
        .bind(now)
        .bind(self.idle_cutoff(now))
        .fetch_optional(&self.pool)
        .await
        .map_err(unavailable)?
        else {
            return Ok(None);
        };
        if now - last_seen_at >= chrono_dur(self.policy.touch_after) {
            sqlx::query("UPDATE web_sessions SET last_seen_at = $2 WHERE id = $1")
                .bind(id)
                .bind(now)
                .execute(&self.pool)
                .await
                .map_err(unavailable)?;
        }
        Ok(Some(ActiveSession {
            id,
            user_id: UserId::from_uuid(user_id),
            last_seen_at,
        }))
    }

    pub async fn sessions_of(
        &self,
        user_id: UserId,
    ) -> Result<Vec<SessionSummary>, NativeAuthStoreError> {
        let now = self.clock.now();
        let idle = chrono_dur(self.policy.idle);
        let rows = sqlx::query_as::<_, (Uuid, DateTime<Utc>, DateTime<Utc>, DateTime<Utc>)>(
            "SELECT id, created_at, last_seen_at, expires_at FROM web_sessions \
             WHERE user_id = $1 AND revoked_at IS NULL \
               AND expires_at > $2 AND last_seen_at >= $3 \
             ORDER BY created_at DESC, id DESC",
        )
        .bind(user_id.as_uuid())
        .bind(now)
        .bind(self.idle_cutoff(now))
        .fetch_all(&self.pool)
        .await
        .map_err(unavailable)?;
        Ok(rows
            .into_iter()
            .map(
                |(id, created_at, last_seen_at, expires_at)| SessionSummary {
                    id,
                    created_at,
                    last_seen_at,
                    ends_at: expires_at.min(last_seen_at + idle),
                },
            )
            .collect())
    }

    pub async fn end_session_of(
        &self,
        user_id: UserId,
        id: Uuid,
    ) -> Result<bool, NativeAuthStoreError> {
        let r = sqlx::query(
            "UPDATE web_sessions SET revoked_at = $3 \
             WHERE id = $1 AND user_id = $2 AND revoked_at IS NULL",
        )
        .bind(id)
        .bind(user_id.as_uuid())
        .bind(self.clock.now())
        .execute(&self.pool)
        .await
        .map_err(unavailable)?;
        Ok(r.rows_affected() > 0)
    }

    pub async fn end_other_sessions(
        &self,
        user_id: UserId,
        keep: Uuid,
    ) -> Result<u64, NativeAuthStoreError> {
        let r = sqlx::query(
            "UPDATE web_sessions SET revoked_at = $3 \
             WHERE user_id = $1 AND id <> $2 AND revoked_at IS NULL",
        )
        .bind(user_id.as_uuid())
        .bind(keep)
        .bind(self.clock.now())
        .execute(&self.pool)
        .await
        .map_err(unavailable)?;
        Ok(r.rows_affected())
    }

    pub async fn end_session(&self, token: &SessionToken) -> Result<bool, NativeAuthStoreError> {
        let digest = token.digest();
        let r = sqlx::query(
            "UPDATE web_sessions SET revoked_at = $2 \
             WHERE token_digest = $1 AND revoked_at IS NULL",
        )
        .bind(&digest[..])
        .bind(self.clock.now())
        .execute(&self.pool)
        .await
        .map_err(unavailable)?;
        Ok(r.rows_affected() > 0)
    }

    pub async fn end_user_sessions(&self, username: &str) -> Result<u64, NativeAuthStoreError> {
        let user_id: Uuid =
            sqlx::query_scalar("SELECT id FROM users WHERE lower(username) = lower($1)")
                .bind(username)
                .fetch_optional(&self.pool)
                .await
                .map_err(unavailable)?
                .ok_or(NativeAuthStoreError::UserNotFound)?;
        let r = sqlx::query(
            "UPDATE web_sessions SET revoked_at = $2 WHERE user_id = $1 AND revoked_at IS NULL",
        )
        .bind(user_id)
        .bind(self.clock.now())
        .execute(&self.pool)
        .await
        .map_err(unavailable)?;
        Ok(r.rows_affected())
    }
}
