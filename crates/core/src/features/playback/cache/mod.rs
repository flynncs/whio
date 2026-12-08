//! persistent playback cache: completed, repaired remote media kept on disk
//! so a replay is served like a local file, without the provider or ffmpeg.
//!
//! files live under their own root, never under a media root or the spool
//! directory. a row in `playback_cache_entries` is written only after the
//! file has been renamed into place, and the worker sweep deletes the row
//! before the file, so a row always names a complete file.

mod postgres;
mod sweep;

use std::{
    collections::{HashMap, HashSet},
    path::{Path, PathBuf},
    sync::{Arc, Mutex},
    time::{Duration, Instant},
};

use async_trait::async_trait;
use sha2::{Digest, Sha256};

use crate::features::{
    music_library::domain::{SourceScope, YOUTUBE_MUSIC_PROVIDER_ID},
    playback::{LocalMedia, SourceKey},
};

pub use postgres::PgPlaybackCacheStore;
pub use sweep::{ORPHAN_GRACE, SweepConfig, SweepReport, sweep};

/// how long a hit waits before it writes `last_accessed_at` again.
pub const TOUCH_INTERVAL: Duration = Duration::from_secs(10 * 60);
/// temp files live here, beside the cached files, so the final rename stays
/// on one filesystem.
pub(crate) const TEMP_DIRECTORY: &str = ".tmp";

pub const CACHED_CONTENT_TYPE: &str = "audio/mp4";
pub const CACHED_CONTAINER: &str = "mp4";
pub const CACHED_SUFFIX: &str = "m4a";

/// one cached file, as recorded in the store.
#[derive(Debug, Clone, PartialEq)]
pub struct CachedMedia {
    pub relative_path: String,
    pub size_bytes: u64,
    pub content_type: String,
    pub container: String,
    pub codec: String,
    pub bitrate_kbps: Option<u32>,
    pub sample_rate_hz: Option<u32>,
    pub channels: Option<u8>,
    pub duration_ms: Option<u64>,
}

/// audio facts known about a file when it is promoted.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct PromotedAudio {
    pub codec: Option<String>,
    pub bitrate_kbps: Option<f64>,
    pub sample_rate_hz: Option<u32>,
    pub channels: Option<u8>,
    pub duration_ms: Option<u64>,
}

#[derive(Debug, thiserror::Error)]
pub enum CacheStoreError {
    #[error("playback cache store failed")]
    Database(#[source] sqlx::Error),

    #[error("playback cache row was invalid")]
    InvalidData,
}

#[derive(Debug, thiserror::Error)]
pub enum CacheError {
    #[error("playback cache file operation failed")]
    Io(#[from] std::io::Error),

    #[error(transparent)]
    Store(#[from] CacheStoreError),

    #[error("the promoted file did not have the expected length")]
    Length,
}

#[async_trait]
pub trait PlaybackCacheStore: Send + Sync {
    async fn find(
        &self,
        provider_id: &str,
        external_id: &str,
    ) -> Result<Option<CachedMedia>, CacheStoreError>;

    /// upsert the entry and copy its facts onto the matching source row.
    async fn record(
        &self,
        provider_id: &str,
        external_id: &str,
        media: &CachedMedia,
    ) -> Result<(), CacheStoreError>;

    async fn touch(&self, provider_id: &str, external_id: &str) -> Result<(), CacheStoreError>;

    async fn remove(&self, provider_id: &str, external_id: &str) -> Result<(), CacheStoreError>;
}

type EntryKey = (String, String);

pub struct MediaCache {
    root: PathBuf,
    store: Arc<dyn PlaybackCacheStore>,
    touched: Mutex<HashMap<EntryKey, Instant>>,
    promoting: Mutex<HashSet<EntryKey>>,
    touch_interval: Duration,
}

impl MediaCache {
    /// `root` must be absolute; served files are handed out as local media.
    pub fn new(root: PathBuf, store: Arc<dyn PlaybackCacheStore>) -> Self {
        Self {
            root,
            store,
            touched: Mutex::new(HashMap::new()),
            promoting: Mutex::new(HashSet::new()),
            touch_interval: TOUCH_INTERVAL,
        }
    }

    pub fn with_touch_interval(mut self, interval: Duration) -> Self {
        self.touch_interval = interval;
        self
    }

    pub fn root(&self) -> &Path {
        &self.root
    }

    /// only global YouTube Music sources are cached.
    pub fn caches(key: &SourceKey) -> bool {
        key.provider_id() == YOUTUBE_MUSIC_PROVIDER_ID
            && matches!(key.source_scope(), SourceScope::Global)
            && safe_external_id(key.external_id())
    }

    /// the cached file for a source, if one is recorded and still on disk.
    pub async fn lookup(&self, key: &SourceKey) -> Option<LocalMedia> {
        if !Self::caches(key) {
            return None;
        }
        let provider_id = key.provider_id();
        let external_id = key.external_id();
        let entry = match self.store.find(provider_id, external_id).await {
            Ok(Some(entry)) => entry,
            Ok(None) => return None,
            Err(error) => {
                tracing::warn!(%error, "playback cache lookup failed");
                return None;
            }
        };
        let path = self.root.join(&entry.relative_path);
        let on_disk = tokio::fs::metadata(&path)
            .await
            .ok()
            .filter(|metadata| metadata.is_file() && metadata.len() == entry.size_bytes);
        if on_disk.is_none() {
            tracing::warn!(
                path = %path.display(),
                "playback cache entry has no matching file; dropping it"
            );
            if let Err(error) = self.store.remove(provider_id, external_id).await {
                tracing::warn!(%error, "playback cache entry could not be dropped");
            }
            return None;
        }

        self.touch(provider_id, external_id);

        let media = LocalMedia::new(path, entry.size_bytes, Some(entry.content_type.clone()))
            .ok()?
            .with_audio(Some(entry.codec.clone()), entry.bitrate_kbps.map(f64::from))
            .with_stream_facts(
                Some(entry.container.clone()),
                entry.sample_rate_hz,
                None,
                entry.channels,
            );
        Some(media)
    }

    fn touch(&self, provider_id: &str, external_id: &str) {
        let key = (provider_id.to_owned(), external_id.to_owned());
        let now = Instant::now();
        {
            let mut touched = self.touched.lock().expect("touch map poisoned");
            if touched
                .get(&key)
                .is_some_and(|last| now.duration_since(*last) < self.touch_interval)
            {
                return;
            }
            touched.insert(key.clone(), now);
            if touched.len() > 10_000 {
                let interval = self.touch_interval;
                touched.retain(|_, last| now.duration_since(*last) < interval);
            }
        }
        let store = Arc::clone(&self.store);
        tokio::spawn(async move {
            if let Err(error) = store.touch(&key.0, &key.1).await {
                tracing::warn!(%error, "playback cache touch failed");
            }
        });
    }

    /// copy a completed, repaired file into the cache. `source` must not
    /// change after this is called. a file already cached is left alone.
    pub async fn promote(
        &self,
        key: &SourceKey,
        source: &Path,
        expected_bytes: u64,
        audio: PromotedAudio,
    ) -> Result<bool, CacheError> {
        if !Self::caches(key) || expected_bytes == 0 {
            return Ok(false);
        }
        let entry_key = (key.provider_id().to_owned(), key.external_id().to_owned());
        if !self
            .promoting
            .lock()
            .expect("promote set poisoned")
            .insert(entry_key.clone())
        {
            return Ok(false);
        }
        let result = self.promote_inner(key, source, expected_bytes, audio).await;
        self.promoting
            .lock()
            .expect("promote set poisoned")
            .remove(&entry_key);
        result
    }

    async fn promote_inner(
        &self,
        key: &SourceKey,
        source: &Path,
        expected_bytes: u64,
        audio: PromotedAudio,
    ) -> Result<bool, CacheError> {
        let provider_id = key.provider_id();
        let external_id = key.external_id();
        if let Some(existing) = self.store.find(provider_id, external_id).await? {
            let present = tokio::fs::metadata(self.root.join(&existing.relative_path))
                .await
                .is_ok_and(|metadata| metadata.len() == existing.size_bytes);
            if present {
                return Ok(false);
            }
        }

        let relative_path = relative_path(provider_id, external_id);
        let final_path = self.root.join(&relative_path);
        let temp_dir = self.root.join(TEMP_DIRECTORY);
        tokio::fs::create_dir_all(&temp_dir).await?;
        if let Some(parent) = final_path.parent() {
            tokio::fs::create_dir_all(parent).await?;
        }
        let temp_path = temp_dir.join(format!("{}.part", uuid::Uuid::now_v7()));

        let written = place_temp(source, &temp_path).await;
        let length = match written {
            Ok(length) => length,
            Err(error) => {
                let _ = tokio::fs::remove_file(&temp_path).await;
                return Err(error.into());
            }
        };
        if length != expected_bytes {
            let _ = tokio::fs::remove_file(&temp_path).await;
            return Err(CacheError::Length);
        }
        if let Err(error) = tokio::fs::rename(&temp_path, &final_path).await {
            let _ = tokio::fs::remove_file(&temp_path).await;
            return Err(error.into());
        }

        let media = CachedMedia {
            relative_path,
            size_bytes: expected_bytes,
            content_type: CACHED_CONTENT_TYPE.to_owned(),
            container: CACHED_CONTAINER.to_owned(),
            codec: audio
                .codec
                .filter(|codec| !codec.is_empty())
                .unwrap_or_else(|| "aac".to_owned()),
            bitrate_kbps: audio
                .bitrate_kbps
                .filter(|kbps| kbps.is_finite() && *kbps >= 1.0)
                .map(|kbps| kbps.round() as u32),
            sample_rate_hz: audio.sample_rate_hz.filter(|rate| *rate > 0),
            channels: audio.channels.filter(|channels| *channels > 0),
            duration_ms: audio.duration_ms.filter(|ms| *ms > 0),
        };
        if let Err(error) = self.store.record(provider_id, external_id, &media).await {
            let _ = tokio::fs::remove_file(&final_path).await;
            return Err(error.into());
        }
        tracing::info!(
            provider_id,
            bytes = expected_bytes,
            path = %media.relative_path,
            "playback cache entry stored"
        );
        Ok(true)
    }
}

/// hard-link the source into place when it shares the filesystem, otherwise
/// copy it; then flush it to disk. returns the placed length.
async fn place_temp(source: &Path, temp: &Path) -> std::io::Result<u64> {
    if tokio::fs::hard_link(source, temp).await.is_err() {
        tokio::fs::copy(source, temp).await?;
    }
    let file = tokio::fs::OpenOptions::new()
        .read(true)
        .write(true)
        .open(temp)
        .await?;
    file.sync_all().await?;
    Ok(file.metadata().await?.len())
}

fn safe_external_id(external_id: &str) -> bool {
    !external_id.is_empty()
        && external_id.len() <= 128
        && external_id
            .bytes()
            .all(|byte| byte.is_ascii_alphanumeric() || byte == b'-' || byte == b'_')
}

/// `<provider>/<two hex chars>/<external id>.m4a`, sharded by a hash so no
/// single directory grows large.
pub(crate) fn relative_path(provider_id: &str, external_id: &str) -> String {
    let digest = Sha256::digest(external_id.as_bytes());
    format!(
        "{provider_id}/{shard}/{external_id}.{CACHED_SUFFIX}",
        shard = hex::encode(&digest[..1])
    )
}

#[cfg(test)]
mod tests;

#[cfg(all(test, feature = "postgres-integration"))]
mod postgres_tests;
