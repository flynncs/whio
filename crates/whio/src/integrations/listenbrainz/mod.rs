use std::{sync::Arc, time::Duration};

use async_trait::async_trait;
use reqwest::{StatusCode, Url, header};
use serde::{Deserialize, Serialize};

use crate::integrations::document_http;
use crate::listens::delivery::{ListenSender, ScrobbleListen, SubmissionError, SubmissionOutcome};
use crate::listens::destinations::{
    DestinationProvider, DestinationValidator, ValidatedDestination, ValidationError,
};
use crate::platform::{http::USER_AGENT, pacing::CallLimiter};

pub mod documents;
pub mod documents_artist {
    pub use super::documents::ListenBrainzDocuments;
}
pub mod documents_config {
    pub(crate) use super::documents::from_vars;
    pub use super::documents::{Config, DEFAULT_ALGORITHM};
}

pub const HOST: &str = "api.listenbrainz.org";
pub const VALIDATE_PATH: &str = "/1/validate-token";
pub const SUBMIT_PATH: &str = "/1/submit-listens";
pub const MINIMUM_INTERVAL: Duration = Duration::from_secs(1);
pub const CONNECT_TIMEOUT: Duration = Duration::from_secs(5);
pub const TOTAL_TIMEOUT: Duration = Duration::from_secs(20);

pub struct ListenBrainzAdapter {
    client: reqwest::Client,
    base_url: Url,
    limiter: Arc<CallLimiter>,
}

impl ListenBrainzAdapter {
    pub fn new() -> Result<Self, AdapterError> {
        Self::with_config(
            Url::parse(&format!("https://{HOST}/")).expect("valid host URL"),
            CONNECT_TIMEOUT,
            TOTAL_TIMEOUT,
            Arc::new(CallLimiter::new(MINIMUM_INTERVAL)),
        )
    }

    pub fn with_config(
        base_url: Url,
        connect_timeout: Duration,
        total_timeout: Duration,
        limiter: Arc<CallLimiter>,
    ) -> Result<Self, AdapterError> {
        let client = reqwest::Client::builder()
            .connect_timeout(connect_timeout)
            .timeout(total_timeout)
            .user_agent(USER_AGENT)
            .build()
            .map_err(AdapterError::Client)?;
        Ok(Self {
            client,
            base_url,
            limiter,
        })
    }

    pub fn limiter(&self) -> &Arc<CallLimiter> {
        &self.limiter
    }

    async fn post<T: Serialize>(
        &self,
        path: &str,
        token: &str,
        body: &T,
    ) -> Result<reqwest::Response, reqwest::Error> {
        self.limiter.acquire().await;
        let url = self
            .base_url
            .join(path)
            .unwrap_or_else(|_| self.base_url.clone());
        self.client
            .post(url)
            .header(header::AUTHORIZATION, format!("Token {token}"))
            .json(body)
            .send()
            .await
    }
}

#[derive(Debug, thiserror::Error)]
pub enum AdapterError {
    #[error("the destination HTTP client could not be built")]
    Client(#[source] reqwest::Error),
}

#[derive(Deserialize)]
struct ValidateResponse {
    valid: bool,
    #[serde(default)]
    user_name: Option<String>,
}

#[derive(Deserialize)]
struct SubmitResponse {
    #[serde(default)]
    status: Option<String>,
    #[serde(default)]
    message: Option<String>,
}

#[async_trait]
impl DestinationValidator for ListenBrainzAdapter {
    async fn validate(
        &self,
        provider_id: &DestinationProvider,
        token: &str,
    ) -> Result<ValidatedDestination, ValidationError> {
        if *provider_id != DestinationProvider::ListenBrainz {
            return Err(ValidationError::InvalidCredential);
        }
        let response = self
            .post(VALIDATE_PATH, token, &serde_json::json!({}))
            .await
            .map_err(|_| ValidationError::Unavailable)?;
        if response.status() == StatusCode::UNAUTHORIZED {
            return Err(ValidationError::InvalidCredential);
        }
        if !response.status().is_success() {
            return Err(ValidationError::Unavailable);
        }
        let body = response
            .json::<ValidateResponse>()
            .await
            .map_err(|_| ValidationError::Unavailable)?;
        if !body.valid {
            return Err(ValidationError::InvalidCredential);
        }
        Ok(ValidatedDestination {
            provider_id: DestinationProvider::ListenBrainz,
            username: body.user_name,
        })
    }
}

#[async_trait]
impl ListenSender for ListenBrainzAdapter {
    async fn submit(
        &self,
        credential: &str,
        listen: &ScrobbleListen,
    ) -> Result<SubmissionOutcome, SubmissionError> {
        let body = serde_json::json!({
            "listen_type": "single",
            "payload": [{
                "listened_at": listen.listened_at,
                "track_metadata": {
                    "artist_name": listen.artist_name,
                    "track_name": listen.track_name,
                    "release_name": listen.release_name,
                    "additional_info": {
                        "recording_mbid": listen.recording_mbid,
                        "release_mbid": listen.release_mbid,
                        "duration_ms": listen.duration_ms,
                        "submission_client": listen.client,
                    }
                }
            }]
        });
        let response = self
            .post(SUBMIT_PATH, credential, &body)
            .await
            .map_err(|_| SubmissionError::Unavailable)?;
        let status = response.status();
        if status == StatusCode::TOO_MANY_REQUESTS {
            return Err(SubmissionError::RateLimited {
                retry_after: document_http::retry_after(&response),
            });
        }
        if status == StatusCode::UNAUTHORIZED {
            return Err(SubmissionError::CredentialRejected);
        }
        if status.is_server_error() {
            return Err(SubmissionError::Unavailable);
        }
        if !status.is_success() {
            return Err(SubmissionError::Rejected {
                message: status.to_string(),
            });
        }
        let body = response
            .json::<SubmitResponse>()
            .await
            .map_err(|_| SubmissionError::Unavailable)?;
        match body.status.as_deref() {
            Some("ok") => Ok(SubmissionOutcome::Accepted),
            Some("filtered") => Ok(SubmissionOutcome::Filtered {
                message: body
                    .message
                    .unwrap_or_else(|| "the destination filtered the listen".to_owned()),
            }),
            _ => Err(SubmissionError::Unavailable),
        }
    }
}

#[async_trait]
impl crate::metadata::DocumentProvider for documents::ListenBrainzDocuments {
    fn provider_id(&self) -> &str {
        "listenbrainz"
    }

    async fn advertised(&self) -> Result<bool, crate::metadata::CapabilityError> {
        Ok(true)
    }

    async fn fetch(
        &self,
        source: &crate::library::domain::SourceIdentity,
        _profile: &crate::metadata::MetadataProfile,
        _language: &str,
        fields: &[crate::metadata::domain::FieldId],
    ) -> Result<crate::metadata::DocumentOutcome, crate::metadata::DocumentError> {
        self.fetch_document(source, fields).await
    }
}

#[cfg(test)]
mod tests;
