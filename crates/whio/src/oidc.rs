//! OpenID Connect authorization code + PKCE client for native sign-in.

use std::{
    future::Future,
    pin::Pin,
    time::{Duration, Instant},
};

use openidconnect::{
    AuthorizationCode, ClientId, ClientSecret, CsrfToken, HttpRequest, HttpResponse, IssuerUrl,
    Nonce, PkceCodeChallenge, PkceCodeVerifier, RedirectUrl, Scope, TokenResponse,
    core::{CoreAuthenticationFlow, CoreClient, CoreProviderMetadata},
};
use reqwest::Url;
use tokio::sync::RwLock;

use crate::platform::config::{ConfigError, Vars, invalid, secret};

const METADATA_TTL: Duration = Duration::from_secs(3600);
const REQUEST_TIMEOUT: Duration = Duration::from_secs(10);

#[derive(Clone)]
pub struct Config {
    pub issuer_url: String,
    pub client_id: String,
    pub client_secret: String,
    pub public_url: Url,
}

impl std::fmt::Debug for Config {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Config")
            .field("issuer_url", &self.issuer_url)
            .field("client_id", &self.client_id)
            .field("client_secret", &"<redacted>")
            .field("public_url", &self.public_url.as_str())
            .finish()
    }
}

impl Config {
    pub fn redirect_url(&self) -> Url {
        self.public_url
            .join("auth/callback")
            .expect("callback path joins a base URL")
    }
    pub fn secure_cookies(&self) -> bool {
        self.public_url.scheme() == "https"
    }
}

pub fn from_vars(vars: &Vars) -> Result<Option<Config>, ConfigError> {
    let Some(raw_issuer) = vars
        .get("WHIO_OIDC_ISSUER_URL")
        .filter(|raw| !raw.trim().is_empty())
    else {
        return Ok(None);
    };
    http_url("WHIO_OIDC_ISSUER_URL", raw_issuer)?;
    let client_id = vars
        .get("WHIO_OIDC_CLIENT_ID")
        .map(|s| s.trim())
        .filter(|s| !s.is_empty())
        .ok_or(ConfigError::Missing {
            name: "WHIO_OIDC_CLIENT_ID",
        })?
        .to_owned();
    let client_secret = secret(
        vars,
        "WHIO_OIDC_CLIENT_SECRET",
        "WHIO_OIDC_CLIENT_SECRET_FILE",
    )?
    .ok_or(ConfigError::Missing {
        name: "WHIO_OIDC_CLIENT_SECRET",
    })?;
    let raw_public = vars.get("WHIO_PUBLIC_URL").ok_or(ConfigError::Missing {
        name: "WHIO_PUBLIC_URL",
    })?;
    let mut public_url = http_url("WHIO_PUBLIC_URL", raw_public)?;
    if public_url.query().is_some() || public_url.fragment().is_some() {
        return Err(invalid(
            "WHIO_PUBLIC_URL",
            raw_public,
            "must not carry a query or fragment",
        ));
    }
    if !public_url.path().ends_with('/') {
        public_url.set_path(&format!("{}/", public_url.path()));
    }
    Ok(Some(Config {
        issuer_url: raw_issuer.trim().to_owned(),
        client_id,
        client_secret,
        public_url,
    }))
}

fn http_url(name: &'static str, raw: &str) -> Result<Url, ConfigError> {
    let url = raw
        .trim()
        .parse::<Url>()
        .map_err(|_| invalid(name, raw, "must be an absolute HTTP(S) URL"))?;
    if !matches!(url.scheme(), "http" | "https") || url.host_str().is_none() {
        return Err(invalid(name, raw, "must be an absolute HTTP(S) URL"));
    }
    Ok(url)
}

#[derive(Debug, thiserror::Error)]
pub enum OidcError {
    #[error("provider discovery failed: {0}")]
    Discovery(String),
    #[error("the provider could not be reached: {0}")]
    Unreachable(String),
    #[error("code exchange failed: {0}")]
    Exchange(String),
    #[error("the provider returned no ID token")]
    MissingIdToken,
    #[error("the ID token is invalid: {0}")]
    InvalidIdToken(String),
}

pub struct AuthorizationRequest {
    pub url: Url,
    pub state: String,
    pub nonce: String,
    pub pkce_verifier: String,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct VerifiedIdentity {
    pub issuer: String,
    pub subject: String,
    pub preferred_username: Option<String>,
}

pub struct OidcClient {
    config: Config,
    http: reqwest::Client,
    metadata: RwLock<Option<(Instant, CoreProviderMetadata)>>,
}

impl OidcClient {
    pub fn new(config: Config) -> Self {
        let http = reqwest::Client::builder()
            .connect_timeout(crate::platform::http::CONNECT_TIMEOUT)
            .timeout(REQUEST_TIMEOUT)
            .redirect(reqwest::redirect::Policy::none())
            .user_agent(crate::platform::http::USER_AGENT)
            .build()
            .expect("oidc client builds");
        Self {
            config,
            http,
            metadata: RwLock::new(None),
        }
    }

    pub fn config(&self) -> &Config {
        &self.config
    }

    pub async fn authorize(&self) -> Result<AuthorizationRequest, OidcError> {
        let client = self.client(false).await?;
        let (challenge, verifier) = PkceCodeChallenge::new_random_sha256();
        let (url, state, nonce) = client
            .authorize_url(
                CoreAuthenticationFlow::AuthorizationCode,
                CsrfToken::new_random,
                Nonce::new_random,
            )
            .add_scope(Scope::new("profile".to_owned()))
            .set_pkce_challenge(challenge)
            .url();
        Ok(AuthorizationRequest {
            url,
            state: state.secret().to_owned(),
            nonce: nonce.secret().to_owned(),
            pkce_verifier: verifier.secret().to_owned(),
        })
    }

    pub async fn exchange(
        &self,
        code: &str,
        pkce_verifier: &str,
        nonce: &str,
    ) -> Result<VerifiedIdentity, OidcError> {
        let client = self.client(false).await?;
        let http = OidcHttp(self.http.clone());
        let response = client
            .exchange_code(AuthorizationCode::new(code.to_owned()))
            .map_err(|e| OidcError::Exchange(e.to_string()))?
            .set_pkce_verifier(PkceCodeVerifier::new(pkce_verifier.to_owned()))
            .request_async(&http)
            .await
            .map_err(|e| match e {
                openidconnect::RequestTokenError::Request(t) => {
                    OidcError::Unreachable(t.to_string())
                }
                other => OidcError::Exchange(other.to_string()),
            })?;
        let id_token = response.id_token().ok_or(OidcError::MissingIdToken)?;
        let nonce = Nonce::new(nonce.to_owned());
        let verify = |c: &ProviderClient| {
            id_token
                .claims(&c.id_token_verifier(), &nonce)
                .map(|claims| VerifiedIdentity {
                    issuer: claims.issuer().as_str().to_owned(),
                    subject: claims.subject().as_str().to_owned(),
                    preferred_username: claims
                        .preferred_username()
                        .map(|name| name.as_str().to_owned()),
                })
                .map_err(|e| OidcError::InvalidIdToken(e.to_string()))
        };
        match verify(&client) {
            Ok(id) => Ok(id),
            Err(_) => verify(&self.client(true).await?),
        }
    }

    async fn client(&self, refresh: bool) -> Result<ProviderClient, OidcError> {
        let metadata = self.metadata(refresh).await?;
        Ok(CoreClient::from_provider_metadata(
            metadata,
            ClientId::new(self.config.client_id.clone()),
            Some(ClientSecret::new(self.config.client_secret.clone())),
        )
        .set_redirect_uri(RedirectUrl::from_url(self.config.redirect_url())))
    }

    async fn metadata(&self, refresh: bool) -> Result<CoreProviderMetadata, OidcError> {
        if !refresh
            && let Some((fetched, metadata)) = self.metadata.read().await.as_ref()
            && fetched.elapsed() < METADATA_TTL
        {
            return Ok(metadata.clone());
        }
        let issuer = IssuerUrl::new(self.config.issuer_url.clone())
            .map_err(|e| OidcError::Discovery(e.to_string()))?;
        let metadata = CoreProviderMetadata::discover_async(issuer, &OidcHttp(self.http.clone()))
            .await
            .map_err(|e| OidcError::Discovery(e.to_string()))?;
        *self.metadata.write().await = Some((Instant::now(), metadata.clone()));
        Ok(metadata)
    }
}

type ProviderClient = openidconnect::Client<
    openidconnect::EmptyAdditionalClaims,
    openidconnect::core::CoreAuthDisplay,
    openidconnect::core::CoreGenderClaim,
    openidconnect::core::CoreJweContentEncryptionAlgorithm,
    openidconnect::core::CoreJsonWebKey,
    openidconnect::core::CoreAuthPrompt,
    openidconnect::StandardErrorResponse<openidconnect::core::CoreErrorResponseType>,
    openidconnect::core::CoreTokenResponse,
    openidconnect::core::CoreTokenIntrospectionResponse,
    openidconnect::core::CoreRevocableToken,
    openidconnect::core::CoreRevocationErrorResponse,
    openidconnect::EndpointSet,
    openidconnect::EndpointNotSet,
    openidconnect::EndpointNotSet,
    openidconnect::EndpointNotSet,
    openidconnect::EndpointMaybeSet,
    openidconnect::EndpointMaybeSet,
>;

struct OidcHttp(reqwest::Client);

#[derive(Debug, thiserror::Error)]
#[error("{0}")]
struct OidcHttpError(String);

impl<'c> openidconnect::AsyncHttpClient<'c> for OidcHttp {
    type Error = OidcHttpError;
    type Future = Pin<Box<dyn Future<Output = Result<HttpResponse, Self::Error>> + Send + 'c>>;

    fn call(&'c self, request: HttpRequest) -> Self::Future {
        Box::pin(async move {
            let (parts, body) = request.into_parts();
            let resp = self
                .0
                .request(parts.method, parts.uri.to_string())
                .headers(parts.headers)
                .body(body)
                .send()
                .await
                .map_err(|e| OidcHttpError(e.without_url().to_string()))?;
            let mut builder = openidconnect::http::Response::builder().status(resp.status());
            if let Some(h) = builder.headers_mut() {
                h.extend(resp.headers().iter().map(|(k, v)| (k.clone(), v.clone())));
            }
            let bytes = resp
                .bytes()
                .await
                .map_err(|e| OidcHttpError(e.without_url().to_string()))?;
            builder
                .body(bytes.to_vec())
                .map_err(|e| OidcHttpError(e.to_string()))
        })
    }
}
