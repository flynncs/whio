use std::sync::Arc;

use md5::{Digest, Md5};
use subtle::ConstantTimeEq;
use tracing::warn;
use uuid::Uuid;

use crate::features::auth::users::secrets::{CredentialKey, decrypt_secret, lookup_digest};
use crate::features::auth::users::service::AuthError;
use crate::features::auth::users::throttle::{LoginThrottle, LoginThrottleConfig};
use crate::platform::{clock::Clock, request::RequestContext};

use super::domain::{Facade, FacadeAccount, FacadePrincipal, PresentedAuth};
use super::storage::repository::FacadeAccountRepository;

/// Authenticates facade clients against facade accounts bound to one facade.
/// It never produces a native principal.
pub struct FacadeCredentialService {
    repository: Arc<dyn FacadeAccountRepository>,
    key: Arc<CredentialKey>,
    throttle: LoginThrottle,
}

impl FacadeCredentialService {
    pub fn new(
        repository: Arc<dyn FacadeAccountRepository>,
        key: CredentialKey,
        throttle_config: LoginThrottleConfig,
    ) -> Self {
        Self::new_with_clock(repository, key, throttle_config, Clock::system())
    }

    pub(crate) fn new_with_clock(
        repository: Arc<dyn FacadeAccountRepository>,
        key: CredentialKey,
        throttle_config: LoginThrottleConfig,
        clock: Clock,
    ) -> Self {
        Self {
            repository,
            key: Arc::new(key),
            throttle: LoginThrottle::new(throttle_config, clock),
        }
    }

    /// Authenticates one request's credentials for `facade`.
    pub async fn authenticate(
        &self,
        facade: Facade,
        presented: &PresentedAuth,
        context: &RequestContext,
    ) -> Result<FacadePrincipal, AuthError> {
        let account = match presented {
            PresentedAuth::ApiKey { .. } => None,
            PresentedAuth::Token { username, .. } | PresentedAuth::Password { username, .. } => {
                Some(throttle_account(facade, username))
            }
        };
        self.throttled(account.as_deref(), context, async {
            match presented {
                PresentedAuth::ApiKey { secret } => self.authenticate_api_key(facade, secret).await,
                PresentedAuth::Token {
                    username,
                    token,
                    salt,
                } => self
                    .authenticate_app_password(facade, username, &|candidate| {
                        token_matches(candidate, salt, token)
                    })
                    .await
                    .map(|(principal, _)| principal),
                PresentedAuth::Password { username, password } => self
                    .authenticate_app_password(facade, username, &|candidate| {
                        constant_time_eq(candidate.as_bytes(), password.as_bytes())
                    })
                    .await
                    .map(|(principal, _)| principal),
            }
        })
        .await
    }

    /// Authenticates a plaintext login and names the credential that matched,
    /// for facades that mint their own session tokens.
    pub async fn authenticate_password(
        &self,
        facade: Facade,
        username: &str,
        password: &str,
        context: &RequestContext,
    ) -> Result<(FacadePrincipal, Uuid), AuthError> {
        self.throttled(Some(&throttle_account(facade, username)), context, async {
            self.authenticate_app_password(facade, username, &|candidate| {
                constant_time_eq(candidate.as_bytes(), password.as_bytes())
            })
            .await
        })
        .await
    }

    /// The principal behind a still-active credential of `facade`, used to
    /// re-check facade session tokens on every request.
    pub async fn active_credential(
        &self,
        facade: Facade,
        credential_id: Uuid,
    ) -> Result<Option<FacadePrincipal>, AuthError> {
        let account = self
            .repository
            .find_account_by_app_password(credential_id)
            .await?;
        Ok(account
            .filter(|account| account.facade == facade)
            .map(|account| FacadePrincipal::of(&account)))
    }

    pub(crate) fn key(&self) -> &CredentialKey {
        &self.key
    }

    async fn authenticate_api_key(
        &self,
        facade: Facade,
        secret: &str,
    ) -> Result<FacadePrincipal, AuthError> {
        match self
            .repository
            .find_account_by_api_key(lookup_digest(secret))
            .await?
        {
            Some(account) if account.facade == facade => Ok(FacadePrincipal::of(&account)),
            _ => Err(AuthError::InvalidCredentials),
        }
    }

    async fn authenticate_app_password(
        &self,
        facade: Facade,
        username: &str,
        matches: &(dyn Fn(&str) -> bool + Send + Sync),
    ) -> Result<(FacadePrincipal, Uuid), AuthError> {
        let Some(account) = self
            .repository
            .find_active_account(facade, username)
            .await?
        else {
            return Err(AuthError::InvalidCredentials);
        };

        for credential in self
            .repository
            .list_active_app_passwords(account.id)
            .await?
        {
            let Ok(recovered) = decrypt_secret(
                &self.key,
                &credential.encrypted_secret,
                credential.secret_context.as_bytes(),
            ) else {
                warn!(credential = %credential.id, "undecryptable stored app password");
                continue;
            };
            let Ok(candidate) = String::from_utf8(recovered) else {
                warn!(credential = %credential.id, "stored app password is not valid utf8");
                continue;
            };
            if matches(&candidate) {
                return Ok((principal(&account), credential.id));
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
            result => result,
        }
    }
}

fn principal(account: &FacadeAccount) -> FacadePrincipal {
    FacadePrincipal::of(account)
}

// facades are throttled apart: failures against one never lock out the other
fn throttle_account(facade: Facade, username: &str) -> String {
    format!("{}:{}", facade.as_str(), username.to_lowercase())
}

fn token_matches(password: &str, salt: &str, token_hex: &str) -> bool {
    let Ok(expected) = hex::decode(token_hex) else {
        return false;
    };

    let mut hasher = Md5::new();
    hasher.update(password.as_bytes());
    hasher.update(salt.as_bytes());

    constant_time_eq(hasher.finalize().as_slice(), &expected)
}

fn constant_time_eq(a: &[u8], b: &[u8]) -> bool {
    a.ct_eq(b).into()
}

#[cfg(test)]
#[path = "service_tests.rs"]
mod tests;
