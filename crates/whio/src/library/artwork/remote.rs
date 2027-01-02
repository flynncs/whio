use std::{
    collections::HashMap,
    path::{Path, PathBuf},
    sync::Arc,
};

use bytes::Bytes;
use parking_lot::Mutex;
use reqwest::header::CONTENT_TYPE;
use sha2::{Digest, Sha256};
use tokio::sync::OnceCell;
use uuid::Uuid;

use crate::platform::http::FetchError;

/// Images are bounded well below the audio spool budget.
pub(crate) const MAX_ARTWORK_BYTES: u64 = 8 * 1024 * 1024;

/// Coalesces concurrent fetches for the same remote URL so a page of 50 tracks
/// sharing an album cover hits upstream once, and caches fetched & resized
/// images on disk under `<artwork_cache_dir>/remote/`.
type CachedEntry = (String, Bytes);
type InflightMap = HashMap<String, Arc<OnceCell<CachedEntry>>>;

#[derive(Default)]
pub(crate) struct RemoteCache {
    inflight: Mutex<InflightMap>,
}

impl RemoteCache {
    pub(crate) async fn get_or_fetch(
        &self,
        client: &reqwest::Client,
        url: &reqwest::Url,
        cache_root: Option<&Path>,
        size: Option<u32>,
    ) -> Result<(String, Bytes), FetchError> {
        let key = cache_key(url.as_str(), size);
        if let Some(root) = cache_root
            && let Some(hit) = read_cached(root, &key).await
        {
            return Ok(hit);
        }

        let cell = {
            let mut map = self.inflight.lock();
            Arc::clone(map.entry(key.clone()).or_default())
        };

        let result = cell
            .get_or_try_init(|| async {
                let (content_type, raw) = match cache_root {
                    Some(root) => {
                        let raw_key = cache_key(url.as_str(), None);
                        if let Some(hit) = read_cached(root, &raw_key).await {
                            hit
                        } else {
                            let fetched = fetch_artwork(client, url).await?;
                            write_cached(root, &raw_key, &fetched.0, &fetched.1).await;
                            fetched
                        }
                    }
                    None => fetch_artwork(client, url).await?,
                };

                let (content_type, bytes) = if let Some(size) = size {
                    let resized = tokio::task::spawn_blocking({
                        let ct = content_type.clone();
                        let b = raw.clone();
                        move || match super::thumbnail::fit(&b, size) {
                            Some(thumb) => ("image/jpeg".to_owned(), thumb),
                            None => (ct, b),
                        }
                    })
                    .await
                    .unwrap_or((content_type, raw));
                    if let Some(root) = cache_root {
                        write_cached(root, &key, &resized.0, &resized.1).await;
                    }
                    resized
                } else {
                    (content_type, raw)
                };

                Ok::<_, FetchError>((content_type, bytes))
            })
            .await
            .cloned();

        {
            let mut map = self.inflight.lock();
            if map.get(&key).is_some_and(|entry| Arc::ptr_eq(entry, &cell)) {
                map.remove(&key);
            }
        }

        result
    }
}

/// The caller validates the initial destination; the HTTP client enforces redirects.
#[tracing::instrument(skip_all)]
pub(crate) async fn fetch_artwork(
    client: &reqwest::Client,
    url: &reqwest::Url,
) -> Result<(String, Bytes), FetchError> {
    let response = client
        .get(url.clone())
        .send()
        .await
        .map_err(FetchError::Request)?;

    if !response.status().is_success() {
        return Err(FetchError::UnexpectedStatus(response.status()));
    }

    if response
        .content_length()
        .is_some_and(|length| length > MAX_ARTWORK_BYTES)
    {
        return Err(FetchError::ResponseTooLarge);
    }

    let content_type = response
        .headers()
        .get(CONTENT_TYPE)
        .and_then(|value| value.to_str().ok())
        .unwrap_or("application/octet-stream")
        .to_owned();

    let bytes = response.bytes().await.map_err(FetchError::Request)?;
    if bytes.len() as u64 > MAX_ARTWORK_BYTES {
        return Err(FetchError::ResponseTooLarge);
    }
    Ok((content_type, bytes))
}

fn cache_key(url: &str, size: Option<u32>) -> String {
    let digest = hex::encode(Sha256::digest(url.as_bytes()));
    match size {
        Some(size) => format!("{digest}-w{size}"),
        None => digest,
    }
}

fn cache_path(root: &Path, key: &str) -> PathBuf {
    let shard = &key[..2.min(key.len())];
    root.join("remote").join(shard).join(format!("{key}.bin"))
}

async fn read_cached(root: &Path, key: &str) -> Option<(String, Bytes)> {
    let data = tokio::fs::read(cache_path(root, key)).await.ok()?;
    let newline = data.iter().position(|&b| b == b'\n')?;
    let content_type = std::str::from_utf8(&data[..newline]).ok()?.to_owned();
    let payload = Bytes::copy_from_slice(&data[newline + 1..]);
    Some((content_type, payload))
}

async fn write_cached(root: &Path, key: &str, content_type: &str, bytes: &[u8]) {
    let path = cache_path(root, key);
    let Some(parent) = path.parent() else {
        return;
    };
    if tokio::fs::create_dir_all(parent).await.is_err() {
        return;
    }
    let tmp = parent.join(format!(".{key}-{}.tmp", Uuid::now_v7()));
    let mut buf = Vec::with_capacity(content_type.len() + 1 + bytes.len());
    buf.extend_from_slice(content_type.as_bytes());
    buf.push(b'\n');
    buf.extend_from_slice(bytes);
    if tokio::fs::write(&tmp, &buf).await.is_ok() {
        let _ = tokio::fs::rename(&tmp, &path).await;
    } else {
        let _ = tokio::fs::remove_file(&tmp).await;
    }
}
