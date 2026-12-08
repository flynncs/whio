//! The OIDC sign-in flow: redirect to the provider, then turn a verified
//! callback into a web session for the linked user.

use std::sync::Arc;

use base64::Engine;
use base64::engine::general_purpose::URL_SAFE_NO_PAD;
use reqwest::Url;
use serde::{Deserialize, Serialize};

use super::domain::SessionToken;
use super::service::NativeAuthService;
use super::storage::NativeAuthStoreError;
use crate::features::auth::users::secrets::{CredentialKey, decrypt_secret, encrypt_secret};
use crate::integrations::oidc::{OidcClient, OidcError};
use crate::platform::clock::Clock;

const STATE_AAD: &[u8] = b"oidc-login";
/// How long the provider round trip may take.
pub(crate) const STATE_TTL_SECS: i64 = 600;

#[derive(Debug, thiserror::Error)]
pub enum LoginError {
    #[error("the identity provider is unreachable: {0}")]
    ProviderUnavailable(OidcError),
    #[error("the sign-in attempt is missing, expired or forged")]
    InvalidState,
    #[error("the provider rejected the sign-in: {0}")]
    Rejected(OidcError),
    #[error("identity {subject} at {issuer} is not linked to a whio user")]
    NotLinked {
        issuer: String,
        subject: String,
        preferred_username: Option<String>,
    },
    #[error(transparent)]
    Storage(#[from] NativeAuthStoreError),
}

pub struct LoginRedirect {
    pub location: Url,
    pub state_cookie_name: String,
    /// Sealed flow state for the short-lived login cookie.
    pub state_cookie: String,
}

pub struct CompletedLogin {
    pub token: SessionToken,
    pub return_to: String,
}

#[derive(Serialize, Deserialize)]
struct FlowState {
    state: String,
    nonce: String,
    verifier: String,
    return_to: String,
    expires: i64,
}

pub struct OidcLogin {
    client: OidcClient,
    key: CredentialKey,
    auth: Arc<NativeAuthService>,
    clock: Clock,
}

impl OidcLogin {
    pub fn new(
        client: OidcClient,
        key: CredentialKey,
        auth: Arc<NativeAuthService>,
        clock: Clock,
    ) -> Self {
        Self {
            client,
            key,
            auth,
            clock,
        }
    }

    pub fn secure_cookies(&self) -> bool {
        self.client.config().secure_cookies()
    }

    /// The name of the cookie carrying one sign-in attempt's state. Keyed by
    /// the attempt, so sign-ins started in two tabs do not clobber each other.
    pub fn state_cookie_name(state: &str) -> String {
        let key: String = state
            .chars()
            .filter(|c| c.is_ascii_alphanumeric())
            .take(12)
            .collect();
        format!("whio_oidc_{key}")
    }

    pub async fn begin(&self, return_to: Option<&str>) -> Result<LoginRedirect, LoginError> {
        let request = self
            .client
            .authorize()
            .await
            .map_err(LoginError::ProviderUnavailable)?;
        let flow = FlowState {
            state: request.state,
            nonce: request.nonce,
            verifier: request.pkce_verifier,
            return_to: safe_return_to(return_to, self.client.config().public_url.path()),
            expires: self.clock.now().timestamp() + STATE_TTL_SECS,
        };
        let plain = serde_json::to_vec(&flow).expect("flow state serialises");
        let sealed = encrypt_secret(&self.key, &plain, STATE_AAD).expect("flow state seals");
        Ok(LoginRedirect {
            location: request.url,
            state_cookie_name: Self::state_cookie_name(&flow.state),
            state_cookie: URL_SAFE_NO_PAD.encode(sealed),
        })
    }

    pub async fn complete(
        &self,
        code: &str,
        state: &str,
        state_cookie: Option<&str>,
    ) -> Result<CompletedLogin, LoginError> {
        let flow = state_cookie
            .and_then(|cookie| self.open(cookie))
            .ok_or(LoginError::InvalidState)?;
        if flow.expires <= self.clock.now().timestamp()
            || !constant_time_eq(flow.state.as_bytes(), state.as_bytes())
        {
            return Err(LoginError::InvalidState);
        }
        let identity = self
            .client
            .exchange(code, &flow.verifier, &flow.nonce)
            .await
            .map_err(|error| match error {
                OidcError::Discovery(_) | OidcError::Unreachable(_) => {
                    LoginError::ProviderUnavailable(error)
                }
                other => LoginError::Rejected(other),
            })?;
        let Some(linked) = self
            .auth
            .identity_sign_in(&identity.issuer, &identity.subject)
            .await?
        else {
            return Err(LoginError::NotLinked {
                issuer: identity.issuer,
                subject: identity.subject,
                preferred_username: identity.preferred_username,
            });
        };
        let token = self
            .auth
            .start_session(linked.user_id, Some(linked.id))
            .await?;
        Ok(CompletedLogin {
            token,
            return_to: flow.return_to,
        })
    }

    fn open(&self, cookie: &str) -> Option<FlowState> {
        let sealed = URL_SAFE_NO_PAD.decode(cookie).ok()?;
        let plain = decrypt_secret(&self.key, &sealed, STATE_AAD).ok()?;
        serde_json::from_slice(&plain).ok()
    }
}

/// Only same-site absolute paths of visible ASCII (they become a Location
/// header); anything else lands on `home`, whio's own base path.
pub(crate) fn safe_return_to(raw: Option<&str>, home: &str) -> String {
    match raw {
        Some(path)
            if path.starts_with('/')
                && !path.starts_with("//")
                && !path.starts_with("/\\")
                && path.bytes().all(|b| b.is_ascii_graphic()) =>
        {
            path.to_owned()
        }
        _ => home.to_owned(),
    }
}

fn constant_time_eq(a: &[u8], b: &[u8]) -> bool {
    a.len() == b.len() && a.iter().zip(b).fold(0u8, |acc, (x, y)| acc | (x ^ y)) == 0
}

#[cfg(test)]
mod tests {
    use super::safe_return_to;

    #[test]
    fn return_to_only_accepts_local_paths() {
        assert_eq!(safe_return_to(Some("/albums/1?x=2"), "/"), "/albums/1?x=2");
        assert_eq!(
            safe_return_to(Some("/artists/Bj%C3%B6rk"), "/"),
            "/artists/Bj%C3%B6rk"
        );
        for hostile in [
            "https://evil.test/",
            "//evil.test",
            "/\\evil.test",
            "albums",
            "/a\nb",
            "/a b",
            "/é",
            "",
        ] {
            assert_eq!(safe_return_to(Some(hostile), "/"), "/", "{hostile:?}");
        }
        assert_eq!(safe_return_to(None, "/"), "/");
        assert_eq!(safe_return_to(None, "/whio/"), "/whio/");
    }
}
