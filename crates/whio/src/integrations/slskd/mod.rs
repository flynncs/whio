pub mod api;
pub mod config;

use std::time::Duration;

use reqwest::Url;
use uuid::Uuid;

use crate::acquisition::ports::{
    CandidateLimit, ReleaseCandidate, SearchText, Slot, TransferError, TransferHandle,
    TransferProgress, TransferRequest,
};

const REQUEST_TIMEOUT: Duration = Duration::from_secs(30);
const POLL_INTERVAL: Duration = Duration::from_secs(1);
const SEARCH_GRACE: Duration = Duration::from_secs(5);

pub struct Slskd {
    pub(super) client: reqwest::Client,
    pub(super) base: Url,
    pub(super) api_key: String,
    pub(super) search_timeout: Duration,
    pub(super) poll_interval: Duration,
    pub(super) search_grace: Duration,
}

impl Slskd {
    pub fn new(config: &config::Config) -> Result<Self, reqwest::Error> {
        let client = reqwest::Client::builder()
            .timeout(REQUEST_TIMEOUT)
            .user_agent(crate::platform::http::USER_AGENT)
            .build()?;

        Ok(Self {
            client,
            base: config.url.clone(),
            api_key: config.api_key.clone(),
            search_timeout: config.search_timeout,
            poll_interval: POLL_INTERVAL,
            search_grace: SEARCH_GRACE,
        })
    }
}

impl Slskd {
    #[tracing::instrument(skip_all, fields(backend = "slskd", limit = limit.get()))]
    pub async fn search(
        &self,
        query: &SearchText,
        limit: CandidateLimit,
    ) -> Result<Vec<ReleaseCandidate>, TransferError> {
        let id = Uuid::now_v7();
        self.create_search(id, query, limit).await?;
        let deadline = tokio::time::Instant::now() + self.search_timeout + self.search_grace;

        let polled = loop {
            match self.search_complete(id).await {
                Ok(true) => break Ok(()),
                Ok(false) => {}
                Err(error) => break Err(error),
            }

            let now = tokio::time::Instant::now();
            if now >= deadline {
                break Ok(());
            }

            let next = now + self.poll_interval;
            tokio::time::sleep_until(next.min(deadline)).await;
        };

        let candidates = match polled {
            Ok(()) => self.search_candidates(id).await,
            Err(error) => Err(error),
        };
        self.delete_search(id).await;

        candidates.map(|candidates| {
            let mut candidates = candidates;
            candidates.truncate(usize::from(limit.get()));

            candidates
        })
    }

    #[tracing::instrument(skip_all, fields(backend = "slskd", count = requests.len()))]
    pub async fn start(
        &self,
        requests: &[TransferRequest],
    ) -> Result<Vec<Slot<TransferHandle>>, TransferError> {
        let mut slots = Vec::with_capacity(requests.len());

        for request in requests {
            slots.push(self.enqueue(request).await?);
        }

        Ok(slots)
    }

    #[tracing::instrument(skip_all, fields(backend = "slskd", count = handles.len()))]
    pub async fn status(
        &self,
        handles: &[TransferHandle],
    ) -> Result<Vec<Slot<TransferProgress>>, TransferError> {
        let mut slots = Vec::with_capacity(handles.len());

        for handle in handles {
            slots.push(self.batch_progress(handle).await?);
        }

        Ok(slots)
    }

    #[tracing::instrument(skip_all, fields(backend = "slskd", remove = remove))]
    pub async fn cancel(&self, handle: &TransferHandle, remove: bool) -> Result<(), TransferError> {
        self.cancel_transfer(handle, remove).await
    }
}
