use std::{
    path::{Path, PathBuf},
    time::Duration,
};

use chrono::Utc;
use reqwest::{Response, StatusCode, Url};
use serde::{Deserialize, Serialize};
use uuid::Uuid;

use crate::acquisition::ports::{
    CandidateFile, CandidateLimit, FileFacts, PeerFacts, Rejection, ReleaseCandidate, SearchText,
    Slot, TransferError, TransferHandle, TransferInput, TransferPhase, TransferProgress,
    TransferRequest,
};

pub mod config {
    use std::time::Duration;

    use reqwest::Url;

    use crate::integrations::document_http::enabled_flag;
    use crate::platform::config::{ConfigError, Vars, invalid, parse_timeout, secret};

    #[derive(Debug, Clone)]
    pub struct Config {
        pub url: Url,
        pub api_key: String,
        pub search_timeout: Duration,
    }

    pub(crate) fn from_vars(vars: &Vars) -> Result<Option<Config>, ConfigError> {
        if !enabled_flag(vars, "WHIO_SLSKD_ENABLED")? {
            return Ok(None);
        }
        let raw = vars.get("WHIO_SLSKD_URL").ok_or(ConfigError::Missing {
            name: "WHIO_SLSKD_URL",
        })?;
        let url = raw
            .parse::<Url>()
            .ok()
            .filter(|u| matches!(u.scheme(), "http" | "https") && u.host_str().is_some())
            .ok_or_else(|| invalid("WHIO_SLSKD_URL", raw, "must be an absolute HTTP(S) URL"))?;
        let api_key = secret(vars, "WHIO_SLSKD_API_KEY", "WHIO_SLSKD_API_KEY_FILE")?.ok_or(
            ConfigError::Missing {
                name: "WHIO_SLSKD_API_KEY",
            },
        )?;
        let search_timeout = parse_timeout(vars, "WHIO_SLSKD_SEARCH_TIMEOUT_SECONDS", 15)?;
        if !(1..=120).contains(&search_timeout.as_secs()) {
            return Err(invalid(
                "WHIO_SLSKD_SEARCH_TIMEOUT_SECONDS",
                &search_timeout.as_secs().to_string(),
                "must be between 1 and 120 seconds",
            ));
        }
        Ok(Some(Config {
            url,
            api_key,
            search_timeout,
        }))
    }
}

pub struct Slskd {
    client: reqwest::Client,
    base: Url,
    api_key: String,
    search_timeout: Duration,
}

impl Slskd {
    pub fn new(config: &config::Config) -> Result<Self, reqwest::Error> {
        let mut base = config.url.clone();
        if !base.path().ends_with('/') {
            base.set_path(&format!("{}/", base.path()));
        }
        Ok(Self {
            client: reqwest::Client::builder()
                .timeout(Duration::from_secs(30))
                .build()?,
            base,
            api_key: config.api_key.clone(),
            search_timeout: config.search_timeout,
        })
    }

    #[tracing::instrument(skip_all, fields(backend = "slskd", limit = limit.get()))]
    pub async fn search(
        &self,
        query: &SearchText,
        limit: CandidateLimit,
    ) -> Result<Vec<ReleaseCandidate>, TransferError> {
        let id = Uuid::now_v7();
        let body = serde_json::json!({
            "id": id,
            "searchText": query.as_str(),
            "searchTimeout": u64::try_from(self.search_timeout.as_millis()).unwrap_or(u64::MAX),
            "fileLimit": limit.get(),
        });
        let res = self
            .send(self.client.post(self.url("api/v0/searches")?).json(&body))
            .await?;
        match res.status() {
            StatusCode::OK | StatusCode::CREATED => {}
            StatusCode::BAD_REQUEST => return Err(TransferError::InvalidRequest),
            _ => return Err(TransferError::Internal),
        }

        let deadline = tokio::time::Instant::now() + self.search_timeout + Duration::from_secs(5);
        let polled = loop {
            let res = self
                .send(self.client.get(self.url(&format!("api/v0/searches/{id}"))?))
                .await;
            match res {
                Ok(r) if r.status() == StatusCode::OK => {
                    let s: SearchState = r.json().await.map_err(|_| TransferError::Malformed)?;
                    if s.is_complete {
                        break Ok(());
                    }
                }
                Ok(_) => break Err(TransferError::Internal),
                Err(e) => break Err(e),
            }
            let now = tokio::time::Instant::now();
            if now >= deadline {
                break Ok(());
            }
            tokio::time::sleep_until((now + Duration::from_secs(1)).min(deadline)).await;
        };

        let result = match polled {
            Ok(()) => {
                let res = self
                    .send(
                        self.client
                            .get(self.url(&format!("api/v0/searches/{id}/responses"))?),
                    )
                    .await?;
                if res.status() != StatusCode::OK {
                    Err(TransferError::Malformed)
                } else {
                    let peers: Vec<PeerResponse> =
                        res.json().await.map_err(|_| TransferError::Malformed)?;
                    let mut cands = group_candidates(peers);
                    cands.truncate(usize::from(limit.get()));
                    Ok(cands)
                }
            }
            Err(e) => Err(e),
        };
        if let Ok(url) = self.url(&format!("api/v0/searches/{id}")) {
            let _ = self.send(self.client.delete(url)).await;
        }
        result
    }

    #[tracing::instrument(skip_all, fields(backend = "slskd", count = requests.len()))]
    pub async fn start(
        &self,
        requests: &[TransferRequest],
    ) -> Result<Vec<Slot<TransferHandle>>, TransferError> {
        let mut slots = Vec::with_capacity(requests.len());
        for req in requests {
            let TransferInput::SoulseekFile {
                peer,
                path,
                size_bytes,
            } = &req.input;
            let body = serde_json::json!({
                "id": req.key,
                "username": peer,
                "files": [{ "filename": path, "size": size_bytes }],
            });
            let res = self
                .send(
                    self.client
                        .post(self.url("api/v0/transfers/downloads/batches")?)
                        .json(&body),
                )
                .await?;
            let slot = match res.status() {
                StatusCode::OK | StatusCode::CREATED => {
                    Slot::Accepted(make_handle(req.key, peer, path))
                }
                StatusCode::MULTI_STATUS => {
                    let b: BatchResponse =
                        res.json().await.map_err(|_| TransferError::Malformed)?;
                    if b.failures.iter().any(|f| f.filename == *path) {
                        Slot::Rejected(Rejection::Refused)
                    } else {
                        Slot::Accepted(make_handle(req.key, peer, path))
                    }
                }
                StatusCode::BAD_REQUEST => Slot::Rejected(Rejection::Invalid),
                StatusCode::CONFLICT => match self.batch(req.key).await? {
                    Some(batch) => {
                        matched_transfer(&batch, peer, path)?;
                        Slot::Accepted(make_handle(req.key, peer, path))
                    }
                    None => Slot::Rejected(Rejection::Conflict),
                },
                _ => return Err(TransferError::Internal),
            };
            slots.push(slot);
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
            let Some((id, peer, path)) = parse_handle(handle) else {
                slots.push(Slot::Rejected(Rejection::Invalid));
                continue;
            };
            let Some(batch) = self.batch(id).await? else {
                slots.push(Slot::Missing);
                continue;
            };
            let t = matched_transfer(&batch, &peer, &path)?;
            let phase = parse_phase(&t.state);
            slots.push(Slot::Accepted(TransferProgress {
                phase,
                bytes_done: t.bytes_transferred,
                bytes_total: t.size,
                observed_at: Utc::now(),
                delivered: (phase == TransferPhase::ReportedComplete)
                    .then(|| delivered_path(&t.filename)),
            }));
        }
        Ok(slots)
    }

    #[tracing::instrument(skip_all, fields(backend = "slskd", remove = remove))]
    pub async fn cancel(&self, handle: &TransferHandle, remove: bool) -> Result<(), TransferError> {
        let Some((id, peer, path)) = parse_handle(handle) else {
            return Err(TransferError::InvalidRequest);
        };
        let Some(batch) = self.batch(id).await? else {
            return Ok(());
        };
        let t = matched_transfer(&batch, &peer, &path)?;
        let mut url = self.url("api/v0/transfers/downloads")?;
        url.path_segments_mut()
            .map_err(|_| TransferError::Malformed)?
            .extend([peer.as_str(), &t.id.to_string()]);
        url.query_pairs_mut()
            .append_pair("remove", if remove { "true" } else { "false" });
        match self.send(self.client.delete(url)).await?.status() {
            StatusCode::NO_CONTENT | StatusCode::NOT_FOUND => Ok(()),
            _ => Err(TransferError::Internal),
        }
    }

    async fn batch(&self, id: Uuid) -> Result<Option<Batch>, TransferError> {
        let res = self
            .send(
                self.client
                    .get(self.url(&format!("api/v0/transfers/downloads/batches/{id}"))?),
            )
            .await?;
        match res.status() {
            StatusCode::OK => Ok(Some(
                res.json().await.map_err(|_| TransferError::Malformed)?,
            )),
            StatusCode::NOT_FOUND => Ok(None),
            _ => Err(TransferError::Internal),
        }
    }

    async fn send(&self, req: reqwest::RequestBuilder) -> Result<Response, TransferError> {
        let res = req
            .header("X-API-Key", &self.api_key)
            .send()
            .await
            .map_err(|_| TransferError::Unavailable)?;
        let s = res.status();
        if s == StatusCode::UNAUTHORIZED || s == StatusCode::FORBIDDEN {
            return Err(TransferError::CredentialsRejected);
        }
        if s == StatusCode::TOO_MANY_REQUESTS || s.is_server_error() {
            return Err(TransferError::Unavailable);
        }
        Ok(res)
    }

    fn url(&self, path: &str) -> Result<Url, TransferError> {
        self.base.join(path).map_err(|_| TransferError::Malformed)
    }
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct SearchState {
    #[serde(default)]
    is_complete: bool,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct PeerResponse {
    username: String,
    #[serde(default)]
    has_free_upload_slot: Option<bool>,
    #[serde(default)]
    queue_length: Option<u32>,
    #[serde(default)]
    upload_speed: Option<u64>,
    #[serde(default)]
    files: Vec<RemoteFile>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct RemoteFile {
    filename: String,
    #[serde(default)]
    size: Option<u64>,
    #[serde(default)]
    extension: Option<String>,
    #[serde(default)]
    bit_rate: Option<u32>,
    #[serde(default)]
    sample_rate: Option<u32>,
    #[serde(default)]
    bit_depth: Option<u32>,
    #[serde(default)]
    length: Option<u32>,
    #[serde(default)]
    is_locked: bool,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Batch {
    username: String,
    #[serde(default)]
    transfers: Vec<BatchTransfer>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct BatchTransfer {
    id: Uuid,
    filename: String,
    #[serde(default)]
    size: Option<u64>,
    state: String,
    #[serde(default)]
    bytes_transferred: Option<u64>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct BatchResponse {
    #[serde(default)]
    failures: Vec<BatchFailure>,
}

#[derive(Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
struct BatchFailure {
    filename: String,
}

fn make_handle(key: Uuid, peer: &str, path: &str) -> TransferHandle {
    TransferHandle::new(format!("{key}\u{1f}{peer}\u{1f}{path}"))
}

fn parse_handle(handle: &TransferHandle) -> Option<(Uuid, String, String)> {
    let mut parts = handle.as_str().split('\u{1f}');
    let id = Uuid::parse_str(parts.next()?).ok()?;
    let peer = parts.next().filter(|s| !s.is_empty())?;
    let path = parts.next().filter(|s| !s.is_empty())?;
    parts
        .next()
        .is_none()
        .then(|| (id, peer.to_owned(), path.to_owned()))
}

fn matched_transfer<'a>(
    batch: &'a Batch,
    peer: &str,
    path: &str,
) -> Result<&'a BatchTransfer, TransferError> {
    if batch.username == peer && batch.transfers.len() == 1 && batch.transfers[0].filename == path {
        Ok(&batch.transfers[0])
    } else {
        Err(TransferError::Malformed)
    }
}

fn group_candidates(responses: Vec<PeerResponse>) -> Vec<ReleaseCandidate> {
    let mut candidates: Vec<ReleaseCandidate> = Vec::new();
    for res in responses {
        let peer = PeerFacts {
            queue_length: res.queue_length,
            upload_speed: res.upload_speed,
            has_free_slot: res.has_free_upload_slot,
        };
        for f in res.files.into_iter().filter(|f| !f.is_locked) {
            let (dir, name) = match f.filename.rfind(['\\', '/']) {
                Some(i) => (&f.filename[..i], &f.filename[i + 1..]),
                None => ("", f.filename.as_str()),
            };
            let source = format!("{}:{dir}", res.username);
            let cf = CandidateFile {
                input: TransferInput::SoulseekFile {
                    peer: res.username.clone(),
                    path: f.filename.clone(),
                    size_bytes: f.size.unwrap_or_default(),
                },
                name: name.to_owned(),
                facts: FileFacts {
                    size_bytes: f.size,
                    extension: f.extension,
                    bitrate_kbps: f.bit_rate,
                    sample_rate_hz: f.sample_rate,
                    bit_depth: f.bit_depth,
                    duration_seconds: f.length,
                },
            };
            match candidates.iter_mut().find(|c| c.source == source) {
                Some(c) => c.files.push(cf),
                None => candidates.push(ReleaseCandidate {
                    source,
                    peer: peer.clone(),
                    files: vec![cf],
                }),
            }
        }
    }
    candidates
}

fn parse_phase(state: &str) -> TransferPhase {
    let has = |flag: &str| {
        state
            .split(',')
            .any(|s| s.trim().eq_ignore_ascii_case(flag))
    };
    if has("Succeeded") {
        TransferPhase::ReportedComplete
    } else if has("Cancelled") {
        TransferPhase::Cancelled
    } else if ["TimedOut", "Errored", "Rejected", "Aborted"]
        .iter()
        .any(|f| has(f))
    {
        TransferPhase::Failed
    } else if has("InProgress") {
        TransferPhase::Active
    } else {
        TransferPhase::Queued
    }
}

fn delivered_path(remote_filename: &str) -> PathBuf {
    let loc = remote_filename.replace('\\', "/");
    let b = loc.as_bytes();
    let unrooted = if b.len() >= 2 && b[0].is_ascii_alphabetic() && b[1] == b':' {
        loc[2..].strip_prefix('/').unwrap_or(&loc[2..])
    } else if let Some(rest) = loc
        .strip_prefix("//")
        .and_then(|r| r.split_once('/'))
        .map(|(_, r)| r)
    {
        rest
    } else if let Some(rest) = loc.strip_prefix("@@") {
        let len = rest
            .chars()
            .take_while(|c| c.is_ascii_alphanumeric())
            .count();
        if len >= 5 {
            rest[len..].strip_prefix('/').unwrap_or(&rest[len..])
        } else {
            loc.as_str()
        }
    } else {
        loc.as_str()
    };
    let mut segs: Vec<String> = unrooted
        .split('/')
        .filter(|s| !s.is_empty())
        .map(|s| {
            s.chars()
                .map(|c| {
                    if matches!(c, '\0' | '/' | '\\') {
                        '_'
                    } else {
                        c
                    }
                })
                .collect()
        })
        .collect();
    match segs.pop() {
        Some(file) => segs
            .last()
            .map_or_else(|| PathBuf::from(&file), |dir| Path::new(dir).join(&file)),
        None => PathBuf::new(),
    }
}
