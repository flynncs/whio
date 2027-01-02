use std::{
    collections::hash_map::RandomState,
    hash::{BuildHasher, Hasher},
    sync::Arc,
    time::Duration,
};

use tokio::sync::Mutex;
use tokio::time::Instant;
use whio_resolver_api::apis::{Error as TransportError, configuration::Configuration};

use crate::library::domain::YOUTUBE_MUSIC_PROVIDER_ID;
use crate::playback::providers::ProviderError;

/// Base minimum spacing between background YouTube Music resolver calls (e.g.
/// scheduled playlist refreshes) so nightly jobs look like normal traffic.
pub const DEFAULT_BACKGROUND_YTM_INTERVAL: Duration = Duration::from_millis(1500);

/// Maximum random jitter added on top of [`DEFAULT_BACKGROUND_YTM_INTERVAL`]
/// (producing a 1.5s–3.5s randomized gap between background YouTube calls).
pub const DEFAULT_BACKGROUND_YTM_JITTER: Duration = Duration::from_millis(2000);

/// Cooperative jittered spacing gate shared by background YTM adapters.
/// Interactive API paths leave this unset so search and streaming stay fast.
pub struct YtmPacer {
    min_interval: Duration,
    max_jitter: Duration,
    next_allowed: Mutex<Option<Instant>>,
}

impl YtmPacer {
    pub fn new(min_interval: Duration, max_jitter: Duration) -> Self {
        Self {
            min_interval,
            max_jitter,
            next_allowed: Mutex::new(None),
        }
    }

    pub fn background() -> Self {
        Self::new(
            DEFAULT_BACKGROUND_YTM_INTERVAL,
            DEFAULT_BACKGROUND_YTM_JITTER,
        )
    }

    fn sample_delay(&self) -> Duration {
        let jitter_ms = u64::try_from(self.max_jitter.as_millis()).unwrap_or(u64::MAX);
        if jitter_ms == 0 {
            return self.min_interval;
        }
        let random = RandomState::new().build_hasher().finish();
        let offset = random % (jitter_ms.saturating_add(1));
        self.min_interval + Duration::from_millis(offset)
    }

    pub async fn pace(&self) {
        if self.min_interval.is_zero() && self.max_jitter.is_zero() {
            return;
        }
        let mut next_allowed = self.next_allowed.lock().await;
        if let Some(deadline) = *next_allowed {
            let now = Instant::now();
            if deadline > now {
                tokio::time::sleep(deadline - now).await;
            }
        }
        *next_allowed = Some(Instant::now() + self.sample_delay());
    }
}

pub fn resolver_client(
    base_url: reqwest::Url,
    connect_timeout: Duration,
    total_timeout: Duration,
) -> Result<Arc<Configuration>, ProviderError> {
    let http = reqwest::Client::builder()
        .connect_timeout(connect_timeout)
        .timeout(total_timeout)
        .build()
        .map_err(ProviderError::request)?;
    Ok(Arc::new(Configuration {
        base_path: base_url.as_str().trim_end_matches('/').to_owned(),
        client: http,
        ..Configuration::default()
    }))
}

pub(super) async fn advertises(
    transport: &Configuration,
    capability: &str,
) -> Result<bool, crate::library::catalogue::ProviderError> {
    let response = whio_resolver_api::apis::default_api::get_capabilities(transport, None)
        .await
        .map_err(map_catalogue_error)?;
    Ok(response.providers.iter().any(|p| {
        p.provider_id == YOUTUBE_MUSIC_PROVIDER_ID && p.capabilities.iter().any(|c| c == capability)
    }))
}

pub(super) fn map_catalogue_error<T>(
    error: TransportError<T>,
) -> crate::library::catalogue::ProviderError {
    use crate::library::catalogue::ProviderError as E;
    match error {
        TransportError::Reqwest(e) => E::request(e),
        TransportError::Serde(e) => E::malformed(e),
        TransportError::SerdePathToError(e) => E::malformed(e),
        TransportError::Io(e) => E::request(e),
        TransportError::ResponseError(res) => match res.status {
            reqwest::StatusCode::BAD_REQUEST => E::InvalidRequest,
            reqwest::StatusCode::NOT_FOUND => E::SourceNotFound,
            reqwest::StatusCode::UNPROCESSABLE_ENTITY => E::UnsupportedProvider,
            reqwest::StatusCode::INTERNAL_SERVER_ERROR => E::Internal,
            _ => E::ProviderUnavailable,
        },
    }
}

pub(super) fn map_playback_error<T>(error: TransportError<T>) -> ProviderError {
    match error {
        TransportError::Reqwest(e) => ProviderError::request(e),
        TransportError::Serde(e) => ProviderError::malformed(e),
        TransportError::SerdePathToError(e) => ProviderError::malformed(e),
        TransportError::Io(e) => ProviderError::request(e),
        TransportError::ResponseError(res) => match res.status {
            reqwest::StatusCode::BAD_REQUEST => ProviderError::InvalidRequest,
            reqwest::StatusCode::NOT_FOUND => ProviderError::SourceNotFound,
            reqwest::StatusCode::UNPROCESSABLE_ENTITY => ProviderError::UnsupportedProvider,
            reqwest::StatusCode::INTERNAL_SERVER_ERROR => ProviderError::Internal,
            reqwest::StatusCode::BAD_GATEWAY => ProviderError::ResolutionFailed,
            _ => ProviderError::ProviderUnavailable,
        },
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn pacer_spaces_consecutive_calls_by_at_least_min_interval() {
        let pacer = YtmPacer::new(Duration::from_millis(30), Duration::from_millis(20));
        let start = Instant::now();
        pacer.pace().await;
        pacer.pace().await;
        assert!(start.elapsed() >= Duration::from_millis(25));
    }

    #[tokio::test]
    async fn zero_interval_and_jitter_pacer_does_not_delay() {
        let pacer = YtmPacer::new(Duration::ZERO, Duration::ZERO);
        let start = Instant::now();
        pacer.pace().await;
        pacer.pace().await;
        assert!(start.elapsed() < Duration::from_millis(20));
    }
}
