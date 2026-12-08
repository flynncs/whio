use std::sync::Arc;

use chrono::{DateTime, Utc};
use uuid::Uuid;

use super::domain::{
    ActiveSession, LinkedIdentity, NewSession, SessionPolicy, SessionSummary, SessionToken,
};
use super::storage::{NativeAuthStore, NativeAuthStoreError};
use crate::features::auth::users::domain::UserId;
use crate::platform::clock::Clock;

/// Native sign-in: which provider identities belong to which user, and the
/// web sessions those sign-ins open. The source of truth for native routes.
pub struct NativeAuthService {
    store: Arc<dyn NativeAuthStore>,
    clock: Clock,
    policy: SessionPolicy,
    trusted_origin: Option<String>,
}

impl NativeAuthService {
    pub fn new(store: Arc<dyn NativeAuthStore>, clock: Clock, policy: SessionPolicy) -> Self {
        Self {
            store,
            clock,
            policy,
            trusted_origin: None,
        }
    }

    /// The only origin cookie-authenticated writes may come from: whio's
    /// public URL, when one is configured.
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

    pub async fn link(
        &self,
        username: &str,
        issuer: &str,
        subject: &str,
    ) -> Result<LinkedIdentity, NativeAuthStoreError> {
        let valid = |value: &str| (1..=512).contains(&value.chars().count());
        if !valid(issuer) || !valid(subject) {
            return Err(NativeAuthStoreError::InvalidIdentity);
        }
        self.store.link(username, issuer, subject).await
    }

    pub async fn unlink(&self, issuer: &str, subject: &str) -> Result<bool, NativeAuthStoreError> {
        self.store.unlink(issuer, subject).await
    }

    pub async fn identities(
        &self,
        username: &str,
    ) -> Result<Vec<LinkedIdentity>, NativeAuthStoreError> {
        self.store.identities(username).await
    }

    /// The user a verified provider identity signs in as, if it is linked.
    pub async fn identity_sign_in(
        &self,
        issuer: &str,
        subject: &str,
    ) -> Result<Option<LinkedIdentity>, NativeAuthStoreError> {
        self.store.sign_in(issuer, subject, self.clock.now()).await
    }

    pub async fn start_session(
        &self,
        user_id: UserId,
        identity_id: Option<Uuid>,
    ) -> Result<SessionToken, NativeAuthStoreError> {
        let now = self.clock.now();
        // opportunistic cleanup: sign-ins are rare enough to carry it
        self.store
            .delete_expired_sessions(now, self.idle_cutoff(now))
            .await?;
        let token = SessionToken::generate();
        self.store
            .insert_session(NewSession {
                id: Uuid::now_v7(),
                digest: token.digest(),
                user_id,
                identity_id,
                now,
                expires_at: now + chrono_duration(self.policy.absolute),
            })
            .await?;
        Ok(token)
    }

    /// The user behind a presented session token, if the session is live.
    pub async fn resolve(
        &self,
        token: &SessionToken,
    ) -> Result<Option<UserId>, NativeAuthStoreError> {
        Ok(self
            .resolve_session(token)
            .await?
            .map(|session| session.user_id))
    }

    /// The live session behind a presented token, recording its use.
    pub async fn resolve_session(
        &self,
        token: &SessionToken,
    ) -> Result<Option<ActiveSession>, NativeAuthStoreError> {
        let now = self.clock.now();
        let Some(session) = self
            .store
            .active_session(&token.digest(), now, self.idle_cutoff(now))
            .await?
        else {
            return Ok(None);
        };
        if now - session.last_seen_at >= chrono_duration(self.policy.touch_after) {
            self.store.touch_session(session.id, now).await?;
        }
        Ok(Some(session))
    }

    /// The user's live sessions, newest first.
    pub async fn sessions_of(
        &self,
        user_id: UserId,
    ) -> Result<Vec<SessionSummary>, NativeAuthStoreError> {
        let now = self.clock.now();
        let idle = chrono_duration(self.policy.idle);
        let mut sessions: Vec<SessionSummary> = self
            .store
            .user_sessions(user_id, now, self.idle_cutoff(now))
            .await?
            .into_iter()
            .map(|stored| SessionSummary {
                id: stored.id,
                created_at: stored.created_at,
                last_seen_at: stored.last_seen_at,
                ends_at: stored.expires_at.min(stored.last_seen_at + idle),
            })
            .collect();
        sessions.sort_by(|a, b| b.created_at.cmp(&a.created_at).then(b.id.cmp(&a.id)));
        Ok(sessions)
    }

    /// Ends one of the user's own sessions. False if it is not theirs or
    /// already ended.
    pub async fn end_session_of(
        &self,
        user_id: UserId,
        session_id: Uuid,
    ) -> Result<bool, NativeAuthStoreError> {
        self.store
            .revoke_session_of(user_id, session_id, self.clock.now())
            .await
    }

    /// Ends every session of the user except `keep`.
    pub async fn end_other_sessions(
        &self,
        user_id: UserId,
        keep: Uuid,
    ) -> Result<u64, NativeAuthStoreError> {
        self.store
            .revoke_other_sessions(user_id, keep, self.clock.now())
            .await
    }

    pub async fn end_session(&self, token: &SessionToken) -> Result<bool, NativeAuthStoreError> {
        self.store
            .revoke_session(&token.digest(), self.clock.now())
            .await
    }

    pub async fn end_user_sessions(&self, username: &str) -> Result<u64, NativeAuthStoreError> {
        self.store
            .revoke_user_sessions(username, self.clock.now())
            .await
    }

    fn idle_cutoff(&self, now: DateTime<Utc>) -> DateTime<Utc> {
        now - chrono_duration(self.policy.idle)
    }
}

fn chrono_duration(duration: std::time::Duration) -> chrono::Duration {
    chrono::Duration::from_std(duration).expect("session durations fit")
}
