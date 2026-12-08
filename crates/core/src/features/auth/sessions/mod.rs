//! Native sign-in, the source of truth for native routes: provider
//! identities linked to users, and the server-side web sessions they open.
//! Facade accounts (`facade_access`) never authenticate here.

pub(crate) mod api;
pub(crate) mod cli;
pub mod domain;
pub mod login;
pub mod service;
mod storage;

use std::sync::Arc;

pub use domain::{SessionPolicy, SessionToken};
pub use login::OidcLogin;
pub use service::NativeAuthService;
pub use storage::{NativeAuthStore, NativeAuthStoreError};

pub fn service(pool: sqlx::PgPool) -> NativeAuthService {
    NativeAuthService::new(
        Arc::new(storage::PostgresNativeAuthStore::new(pool)),
        crate::platform::clock::Clock::system(),
        SessionPolicy::default(),
    )
}

#[cfg(any(test, feature = "postgres-integration"))]
pub mod test_support {
    //! An in-memory store, for fixtures that have no database.

    use std::{collections::HashMap, sync::Mutex};

    use async_trait::async_trait;
    use chrono::{DateTime, Utc};
    use uuid::Uuid;

    use super::domain::{ActiveSession, LinkedIdentity, NewSession, StoredSession as SessionRow};
    use super::{NativeAuthStore, NativeAuthStoreError};
    use crate::features::auth::users::domain::UserId;

    struct StoredSession {
        session: NewSession,
        last_seen_at: DateTime<Utc>,
        revoked: bool,
    }

    #[derive(Default)]
    pub struct MemoryNativeAuthStore {
        users: Mutex<HashMap<String, UserId>>,
        identities: Mutex<Vec<LinkedIdentity>>,
        sessions: Mutex<Vec<StoredSession>>,
    }

    impl MemoryNativeAuthStore {
        pub fn with_users(users: &[(&str, UserId)]) -> Self {
            let store = Self::default();
            store
                .users
                .lock()
                .unwrap()
                .extend(users.iter().map(|(name, id)| (name.to_lowercase(), *id)));
            store
        }

        fn user(&self, username: &str) -> Result<UserId, NativeAuthStoreError> {
            self.users
                .lock()
                .unwrap()
                .get(&username.to_lowercase())
                .copied()
                .ok_or(NativeAuthStoreError::UserNotFound)
        }
    }

    pub fn memory_service(
        store: std::sync::Arc<MemoryNativeAuthStore>,
    ) -> super::NativeAuthService {
        super::NativeAuthService::new(
            store,
            crate::platform::clock::Clock::system(),
            super::SessionPolicy::default(),
        )
    }

    #[async_trait]
    impl NativeAuthStore for MemoryNativeAuthStore {
        async fn link(
            &self,
            username: &str,
            issuer: &str,
            subject: &str,
        ) -> Result<LinkedIdentity, NativeAuthStoreError> {
            let user_id = self.user(username)?;
            let mut identities = self.identities.lock().unwrap();
            if identities
                .iter()
                .any(|identity| identity.issuer == issuer && identity.subject == subject)
            {
                return Err(NativeAuthStoreError::AlreadyLinked);
            }
            let identity = LinkedIdentity {
                id: Uuid::now_v7(),
                user_id,
                issuer: issuer.to_owned(),
                subject: subject.to_owned(),
            };
            identities.push(identity.clone());
            Ok(identity)
        }

        async fn unlink(&self, issuer: &str, subject: &str) -> Result<bool, NativeAuthStoreError> {
            let mut identities = self.identities.lock().unwrap();
            let before = identities.len();
            let removed: Vec<Uuid> = identities
                .iter()
                .filter(|identity| identity.issuer == issuer && identity.subject == subject)
                .map(|identity| identity.id)
                .collect();
            identities.retain(|identity| !removed.contains(&identity.id));
            self.sessions.lock().unwrap().retain(|stored| {
                stored
                    .session
                    .identity_id
                    .is_none_or(|id| !removed.contains(&id))
            });
            Ok(identities.len() < before)
        }

        async fn identities(
            &self,
            username: &str,
        ) -> Result<Vec<LinkedIdentity>, NativeAuthStoreError> {
            let user_id = self.user(username)?;
            Ok(self
                .identities
                .lock()
                .unwrap()
                .iter()
                .filter(|identity| identity.user_id == user_id)
                .cloned()
                .collect())
        }

        async fn sign_in(
            &self,
            issuer: &str,
            subject: &str,
            _now: DateTime<Utc>,
        ) -> Result<Option<LinkedIdentity>, NativeAuthStoreError> {
            Ok(self
                .identities
                .lock()
                .unwrap()
                .iter()
                .find(|identity| identity.issuer == issuer && identity.subject == subject)
                .cloned())
        }

        async fn insert_session(&self, session: NewSession) -> Result<(), NativeAuthStoreError> {
            let last_seen_at = session.now;
            self.sessions.lock().unwrap().push(StoredSession {
                session,
                last_seen_at,
                revoked: false,
            });
            Ok(())
        }

        async fn active_session(
            &self,
            digest: &[u8; 32],
            now: DateTime<Utc>,
            idle_cutoff: DateTime<Utc>,
        ) -> Result<Option<ActiveSession>, NativeAuthStoreError> {
            Ok(self
                .sessions
                .lock()
                .unwrap()
                .iter()
                .find(|stored| {
                    stored.session.digest == *digest
                        && !stored.revoked
                        && stored.session.expires_at > now
                        && stored.last_seen_at >= idle_cutoff
                })
                .map(|stored| ActiveSession {
                    id: stored.session.id,
                    user_id: stored.session.user_id,
                    last_seen_at: stored.last_seen_at,
                }))
        }

        async fn touch_session(
            &self,
            id: Uuid,
            now: DateTime<Utc>,
        ) -> Result<(), NativeAuthStoreError> {
            for stored in self.sessions.lock().unwrap().iter_mut() {
                if stored.session.id == id {
                    stored.last_seen_at = now;
                }
            }
            Ok(())
        }

        async fn revoke_session(
            &self,
            digest: &[u8; 32],
            _now: DateTime<Utc>,
        ) -> Result<bool, NativeAuthStoreError> {
            let mut revoked = false;
            for stored in self.sessions.lock().unwrap().iter_mut() {
                if stored.session.digest == *digest && !stored.revoked {
                    stored.revoked = true;
                    revoked = true;
                }
            }
            Ok(revoked)
        }

        async fn revoke_user_sessions(
            &self,
            username: &str,
            _now: DateTime<Utc>,
        ) -> Result<u64, NativeAuthStoreError> {
            let user_id = self.user(username)?;
            let mut count = 0;
            for stored in self.sessions.lock().unwrap().iter_mut() {
                if stored.session.user_id == user_id && !stored.revoked {
                    stored.revoked = true;
                    count += 1;
                }
            }
            Ok(count)
        }

        async fn user_sessions(
            &self,
            user_id: UserId,
            now: DateTime<Utc>,
            idle_cutoff: DateTime<Utc>,
        ) -> Result<Vec<SessionRow>, NativeAuthStoreError> {
            Ok(self
                .sessions
                .lock()
                .unwrap()
                .iter()
                .filter(|stored| {
                    stored.session.user_id == user_id
                        && !stored.revoked
                        && stored.session.expires_at > now
                        && stored.last_seen_at >= idle_cutoff
                })
                .map(|stored| SessionRow {
                    id: stored.session.id,
                    created_at: stored.session.now,
                    last_seen_at: stored.last_seen_at,
                    expires_at: stored.session.expires_at,
                })
                .collect())
        }

        async fn revoke_session_of(
            &self,
            user_id: UserId,
            id: Uuid,
            _now: DateTime<Utc>,
        ) -> Result<bool, NativeAuthStoreError> {
            let mut revoked = false;
            for stored in self.sessions.lock().unwrap().iter_mut() {
                if stored.session.id == id && stored.session.user_id == user_id && !stored.revoked {
                    stored.revoked = true;
                    revoked = true;
                }
            }
            Ok(revoked)
        }

        async fn revoke_other_sessions(
            &self,
            user_id: UserId,
            keep: Uuid,
            _now: DateTime<Utc>,
        ) -> Result<u64, NativeAuthStoreError> {
            let mut count = 0;
            for stored in self.sessions.lock().unwrap().iter_mut() {
                if stored.session.user_id == user_id && stored.session.id != keep && !stored.revoked
                {
                    stored.revoked = true;
                    count += 1;
                }
            }
            Ok(count)
        }

        async fn delete_expired_sessions(
            &self,
            now: DateTime<Utc>,
            idle_cutoff: DateTime<Utc>,
        ) -> Result<u64, NativeAuthStoreError> {
            let mut sessions = self.sessions.lock().unwrap();
            let before = sessions.len();
            sessions.retain(|stored| {
                !stored.revoked
                    && stored.session.expires_at > now
                    && stored.last_seen_at >= idle_cutoff
            });
            Ok((before - sessions.len()) as u64)
        }
    }
}

#[cfg(test)]
mod service_tests;

#[cfg(all(test, feature = "postgres-integration"))]
mod storage_tests;
