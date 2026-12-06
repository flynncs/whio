use std::{
    collections::HashMap,
    sync::{Arc, Mutex},
};

use super::*;
use crate::features::{
    music_library::domain::{ProviderId, SourceIdentity},
    playback::PlaybackSource,
};

#[derive(Default)]
struct MemoryStore {
    rows: Mutex<HashMap<(String, String), CachedMedia>>,
    touches: Mutex<usize>,
    fail_record: bool,
}

#[async_trait]
impl PlaybackCacheStore for MemoryStore {
    async fn find(
        &self,
        provider_id: &str,
        external_id: &str,
    ) -> Result<Option<CachedMedia>, CacheStoreError> {
        Ok(self
            .rows
            .lock()
            .unwrap()
            .get(&(provider_id.to_owned(), external_id.to_owned()))
            .cloned())
    }

    async fn record(
        &self,
        provider_id: &str,
        external_id: &str,
        media: &CachedMedia,
    ) -> Result<(), CacheStoreError> {
        if self.fail_record {
            return Err(CacheStoreError::InvalidData);
        }
        self.rows.lock().unwrap().insert(
            (provider_id.to_owned(), external_id.to_owned()),
            media.clone(),
        );
        Ok(())
    }

    async fn touch(&self, _provider_id: &str, _external_id: &str) -> Result<(), CacheStoreError> {
        *self.touches.lock().unwrap() += 1;
        Ok(())
    }

    async fn remove(&self, provider_id: &str, external_id: &str) -> Result<(), CacheStoreError> {
        self.rows
            .lock()
            .unwrap()
            .remove(&(provider_id.to_owned(), external_id.to_owned()));
        Ok(())
    }
}

fn key(provider: &str, scope: SourceScope, external_id: &str) -> SourceKey {
    let identity = SourceIdentity::new(
        ProviderId::new(provider.to_owned()).unwrap(),
        scope,
        external_id.to_owned(),
    )
    .unwrap();
    SourceKey::new(&PlaybackSource::from_identity(identity).unwrap())
}

fn youtube(external_id: &str) -> SourceKey {
    key("youtube_music", SourceScope::Global, external_id)
}

async fn temp_root() -> PathBuf {
    let root = std::env::temp_dir().join(format!("whio-cache-test-{}", uuid::Uuid::now_v7()));
    tokio::fs::create_dir_all(&root).await.unwrap();
    root
}

async fn source_file(root: &Path, bytes: &[u8]) -> PathBuf {
    let spool = root.join("spool");
    tokio::fs::create_dir_all(&spool).await.unwrap();
    let path = spool.join(format!("whio-{}.part", uuid::Uuid::now_v7()));
    tokio::fs::write(&path, bytes).await.unwrap();
    path
}

fn audio() -> PromotedAudio {
    PromotedAudio {
        codec: Some("mp4a.40.2".to_owned()),
        bitrate_kbps: Some(129.557),
        sample_rate_hz: None,
        channels: None,
        duration_ms: Some(180_000),
    }
}

#[tokio::test]
async fn a_promoted_file_is_served_as_local_media() {
    let root = temp_root().await;
    let store = Arc::new(MemoryStore::default());
    let cache = MediaCache::new(root.join("cache"), store.clone());
    let source = source_file(&root, b"faststart-m4a").await;

    assert!(
        cache
            .promote(&youtube("dJOtB4lZzMc"), &source, 13, audio())
            .await
            .unwrap()
    );

    let media = cache.lookup(&youtube("dJOtB4lZzMc")).await.unwrap();
    assert_eq!(media.content_length(), 13);
    assert_eq!(media.content_type(), Some("audio/mp4"));
    assert_eq!(media.container(), Some("mp4"));
    assert_eq!(media.codec(), Some("mp4a.40.2"));
    assert_eq!(media.bitrate_kbps(), Some(130.0));
    assert!(media.path().starts_with(root.join("cache")));
    assert_eq!(
        tokio::fs::read(media.path()).await.unwrap(),
        b"faststart-m4a"
    );

    // the source spool can go away; the cached copy stays.
    tokio::fs::remove_file(&source).await.unwrap();
    assert!(cache.lookup(&youtube("dJOtB4lZzMc")).await.is_some());
}

#[tokio::test]
async fn a_short_file_is_never_promoted() {
    let root = temp_root().await;
    let store = Arc::new(MemoryStore::default());
    let cache = MediaCache::new(root.join("cache"), store.clone());
    let source = source_file(&root, b"truncated").await;

    let result = cache
        .promote(&youtube("video-1"), &source, 4096, audio())
        .await;

    assert!(matches!(result, Err(CacheError::Length)));
    assert!(store.rows.lock().unwrap().is_empty());
    assert!(cache.lookup(&youtube("video-1")).await.is_none());
    let mut temps = tokio::fs::read_dir(root.join("cache").join(TEMP_DIRECTORY))
        .await
        .unwrap();
    assert!(temps.next_entry().await.unwrap().is_none());
}

#[tokio::test]
async fn a_failed_record_leaves_no_file_behind() {
    let root = temp_root().await;
    let store = Arc::new(MemoryStore {
        fail_record: true,
        ..MemoryStore::default()
    });
    let cache = MediaCache::new(root.join("cache"), store.clone());
    let source = source_file(&root, b"bytes").await;

    assert!(
        cache
            .promote(&youtube("video-2"), &source, 5, audio())
            .await
            .is_err()
    );
    let final_path = root
        .join("cache")
        .join(relative_path("youtube_music", "video-2"));
    assert!(!final_path.exists());
}

#[tokio::test]
async fn a_row_without_its_file_is_dropped_on_lookup() {
    let root = temp_root().await;
    let store = Arc::new(MemoryStore::default());
    let cache = MediaCache::new(root.join("cache"), store.clone());
    let source = source_file(&root, b"bytes").await;
    cache
        .promote(&youtube("video-3"), &source, 5, audio())
        .await
        .unwrap();
    let media = cache.lookup(&youtube("video-3")).await.unwrap();

    tokio::fs::remove_file(media.path()).await.unwrap();

    assert!(cache.lookup(&youtube("video-3")).await.is_none());
    assert!(store.rows.lock().unwrap().is_empty());
}

#[tokio::test]
async fn an_existing_entry_is_not_promoted_again() {
    let root = temp_root().await;
    let store = Arc::new(MemoryStore::default());
    let cache = MediaCache::new(root.join("cache"), store.clone());
    let source = source_file(&root, b"bytes").await;

    assert!(
        cache
            .promote(&youtube("video-4"), &source, 5, audio())
            .await
            .unwrap()
    );
    assert!(
        !cache
            .promote(&youtube("video-4"), &source, 5, audio())
            .await
            .unwrap()
    );
}

#[tokio::test]
async fn local_and_unsafe_sources_are_not_cached() {
    let root = temp_root().await;
    let store = Arc::new(MemoryStore::default());
    let cache = MediaCache::new(root.join("cache"), store.clone());
    let source = source_file(&root, b"bytes").await;
    let local = key(
        "local",
        SourceScope::Named("/music".to_owned()),
        "recording-1",
    );

    assert!(!cache.promote(&local, &source, 5, audio()).await.unwrap());
    assert!(
        !cache
            .promote(&youtube("../escape"), &source, 5, audio())
            .await
            .unwrap()
    );
    assert!(store.rows.lock().unwrap().is_empty());
}

#[tokio::test]
async fn hits_touch_the_store_once_per_interval() {
    let root = temp_root().await;
    let store = Arc::new(MemoryStore::default());
    let cache = MediaCache::new(root.join("cache"), store.clone());
    let source = source_file(&root, b"bytes").await;
    cache
        .promote(&youtube("video-5"), &source, 5, audio())
        .await
        .unwrap();

    for _ in 0..5 {
        cache.lookup(&youtube("video-5")).await.unwrap();
    }
    tokio::task::yield_now().await;
    tokio::time::sleep(Duration::from_millis(20)).await;

    assert_eq!(*store.touches.lock().unwrap(), 1);
}

#[test]
fn cached_paths_are_sharded_by_provider() {
    let path = relative_path("youtube_music", "dJOtB4lZzMc");
    assert!(path.starts_with("youtube_music/"));
    assert!(path.ends_with("/dJOtB4lZzMc.m4a"));
    assert_eq!(path.split('/').count(), 3);
}
