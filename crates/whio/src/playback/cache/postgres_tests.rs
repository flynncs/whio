use std::{path::PathBuf, time::Duration};

use sqlx::PgPool;
use uuid::Uuid;

use super::{
    CachedMedia, PgPlaybackCacheStore, PlaybackCacheStore, SweepConfig, relative_path, sweep,
};

fn media(external_id: &str, size: u64) -> CachedMedia {
    CachedMedia {
        relative_path: relative_path("youtube_music", external_id),
        size_bytes: size,
        content_type: "audio/mp4".to_owned(),
        container: "mp4".to_owned(),
        codec: "mp4a.40.2".to_owned(),
        bitrate_kbps: Some(130),
        sample_rate_hz: None,
        channels: None,
        duration_ms: Some(180_000),
    }
}

async fn temp_root() -> PathBuf {
    let root = std::env::temp_dir().join(format!("whio-sweep-test-{}", Uuid::now_v7()));
    tokio::fs::create_dir_all(&root).await.unwrap();
    root
}

async fn write_entry(root: &std::path::Path, media: &CachedMedia) -> PathBuf {
    let path = root.join(&media.relative_path);
    tokio::fs::create_dir_all(path.parent().unwrap())
        .await
        .unwrap();
    tokio::fs::write(&path, vec![0u8; media.size_bytes as usize])
        .await
        .unwrap();
    path
}

async fn age(pool: &PgPool, external_id: &str, days: i32) {
    sqlx::query(
        "UPDATE playback_cache_entries \
         SET last_accessed_at = now() - make_interval(days => $2) \
         WHERE external_id = $1",
    )
    .bind(external_id)
    .bind(days)
    .execute(pool)
    .await
    .unwrap();
}

fn config(root: PathBuf, max_bytes: u64) -> SweepConfig {
    SweepConfig {
        root,
        ttl: Duration::from_secs(30 * 24 * 60 * 60),
        max_bytes,
        orphan_grace: Duration::ZERO,
    }
}

#[sqlx::test(migrator = "crate::db::MIGRATOR")]
async fn recording_an_entry_copies_its_facts_to_the_source_row(pool: PgPool) {
    let track = Uuid::now_v7();
    sqlx::query("INSERT INTO tracks (id, title) VALUES ($1, 'Track')")
        .bind(track)
        .execute(&pool)
        .await
        .unwrap();
    sqlx::query(
        "INSERT INTO track_sources (id, track_id, provider_id, source_scope, external_id) \
         VALUES ($1, $2, 'youtube_music', 'global', 'dJOtB4lZzMc')",
    )
    .bind(Uuid::now_v7())
    .bind(track)
    .execute(&pool)
    .await
    .unwrap();
    let store = PgPlaybackCacheStore::new(pool.clone());

    store
        .record(
            "youtube_music",
            "dJOtB4lZzMc",
            &media("dJOtB4lZzMc", 3_500_000),
        )
        .await
        .unwrap();

    let found = store
        .find("youtube_music", "dJOtB4lZzMc")
        .await
        .unwrap()
        .unwrap();
    assert_eq!(found, media("dJOtB4lZzMc", 3_500_000));

    type TrackSourceFacts = (
        Option<String>,
        Option<String>,
        Option<String>,
        Option<i32>,
        Option<i64>,
    );
    let facts: TrackSourceFacts = sqlx::query_as(
        "SELECT content_type, suffix, codec, bitrate_kbps, size_bytes FROM track_sources \
             WHERE external_id = 'dJOtB4lZzMc'",
    )
    .fetch_one(&pool)
    .await
    .unwrap();
    assert_eq!(
        facts,
        (
            Some("audio/mp4".to_owned()),
            Some("m4a".to_owned()),
            Some("mp4a.40.2".to_owned()),
            Some(130),
            Some(3_500_000)
        )
    );
}

#[sqlx::test(migrator = "crate::db::MIGRATOR")]
async fn touching_counts_hits_and_removing_forgets_the_entry(pool: PgPool) {
    let store = PgPlaybackCacheStore::new(pool.clone());
    store
        .record("youtube_music", "video-1", &media("video-1", 10))
        .await
        .unwrap();
    age(&pool, "video-1", 3).await;

    store.touch("youtube_music", "video-1").await.unwrap();

    let (hits, recent): (i64, bool) = sqlx::query_as(
        "SELECT hit_count, last_accessed_at > now() - interval '1 minute' \
         FROM playback_cache_entries WHERE external_id = 'video-1'",
    )
    .fetch_one(&pool)
    .await
    .unwrap();
    assert_eq!((hits, recent), (1, true));

    store.remove("youtube_music", "video-1").await.unwrap();
    assert!(
        store
            .find("youtube_music", "video-1")
            .await
            .unwrap()
            .is_none()
    );
}

#[sqlx::test(migrator = "crate::db::MIGRATOR")]
async fn the_sweep_drops_expired_then_least_recent_then_orphans(pool: PgPool) {
    let root = temp_root().await;
    let store = PgPlaybackCacheStore::new(pool.clone());
    let mut paths = Vec::new();
    for (id, days) in [("old", 40), ("stale", 20), ("warm", 5), ("fresh", 0)] {
        let entry = media(id, 100);
        store.record("youtube_music", id, &entry).await.unwrap();
        age(&pool, id, days).await;
        paths.push((id, write_entry(&root, &entry).await));
    }
    let orphan = root.join("youtube_music").join("ab").join("orphan.m4a");
    tokio::fs::create_dir_all(orphan.parent().unwrap())
        .await
        .unwrap();
    tokio::fs::write(&orphan, b"orphan").await.unwrap();

    let report = sweep(&store, &config(root.clone(), 250)).await.unwrap();

    assert!(!report.skipped);
    assert_eq!(report.expired, 1, "only `old` is past the 30 day ttl");
    assert_eq!(
        report.evicted, 1,
        "`stale` is the least recent over 250 bytes"
    );
    assert_eq!(report.orphans, 1);
    assert_eq!(report.remaining_bytes, 200);
    for (id, path) in paths {
        let kept = matches!(id, "warm" | "fresh");
        assert_eq!(path.exists(), kept, "{id}");
        assert_eq!(
            store.find("youtube_music", id).await.unwrap().is_some(),
            kept,
            "{id}"
        );
    }
    assert!(!orphan.exists());
}

#[sqlx::test(migrator = "crate::db::MIGRATOR")]
async fn young_unrecorded_files_survive_the_sweep(pool: PgPool) {
    let root = temp_root().await;
    let store = PgPlaybackCacheStore::new(pool.clone());
    let pending = root.join(".tmp").join("in-flight.part");
    tokio::fs::create_dir_all(pending.parent().unwrap())
        .await
        .unwrap();
    tokio::fs::write(&pending, b"half").await.unwrap();

    let mut config = config(root, 1024);
    config.orphan_grace = Duration::from_secs(60 * 60);
    let report = sweep(&store, &config).await.unwrap();

    assert_eq!(report.orphans, 0);
    assert!(pending.exists());
}

#[sqlx::test(migrator = "crate::db::MIGRATOR")]
async fn a_held_lock_skips_the_sweep(pool: PgPool) {
    let root = temp_root().await;
    let store = PgPlaybackCacheStore::new(pool.clone());
    let mut holder = pool.acquire().await.unwrap();
    sqlx::query("SELECT pg_advisory_lock($1)")
        .bind(0x7768_696f_6361_6368_i64)
        .execute(&mut *holder)
        .await
        .unwrap();

    let report = sweep(&store, &config(root, 1024)).await.unwrap();

    assert!(report.skipped);
}
