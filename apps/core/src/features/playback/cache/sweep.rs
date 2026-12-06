use std::{
    collections::HashSet,
    path::{Path, PathBuf},
    time::{Duration, SystemTime},
};

use super::{CacheStoreError, PgPlaybackCacheStore};

/// one advisory lock id for the sweep, so two workers sharing the cache
/// directory never clean it at the same time.
const SWEEP_LOCK_ID: i64 = 0x7768_696f_6361_6368; // "whiocach"

/// files younger than this are never treated as orphans or stale temps: a
/// promote renames its file into place just before it writes the row.
pub const ORPHAN_GRACE: Duration = Duration::from_secs(60 * 60);

#[derive(Debug, Clone)]
pub struct SweepConfig {
    pub root: PathBuf,
    pub ttl: Duration,
    pub max_bytes: u64,
    pub orphan_grace: Duration,
}

#[derive(Debug, Default, Clone, PartialEq, Eq)]
pub struct SweepReport {
    pub skipped: bool,
    pub expired: u64,
    pub evicted: u64,
    pub orphans: u64,
    pub removed_bytes: u64,
    pub remaining_bytes: u64,
}

/// drop entries unplayed for longer than the ttl, then the least recently
/// played entries until the total fits the budget, then files with no row.
/// rows go before files, so the api never serves a row whose file is gone.
pub async fn sweep(
    store: &PgPlaybackCacheStore,
    config: &SweepConfig,
) -> Result<SweepReport, CacheStoreError> {
    let mut lock = store
        .pool()
        .acquire()
        .await
        .map_err(CacheStoreError::Database)?;
    let locked: bool = sqlx::query_scalar("SELECT pg_try_advisory_lock($1)")
        .bind(SWEEP_LOCK_ID)
        .fetch_one(&mut *lock)
        .await
        .map_err(CacheStoreError::Database)?;
    if !locked {
        return Ok(SweepReport {
            skipped: true,
            ..SweepReport::default()
        });
    }

    let result = sweep_locked(store, config).await;

    let _ = sqlx::query("SELECT pg_advisory_unlock($1)")
        .bind(SWEEP_LOCK_ID)
        .execute(&mut *lock)
        .await;
    result
}

async fn sweep_locked(
    store: &PgPlaybackCacheStore,
    config: &SweepConfig,
) -> Result<SweepReport, CacheStoreError> {
    let mut report = SweepReport::default();
    let ttl_seconds = i64::try_from(config.ttl.as_secs()).unwrap_or(i64::MAX);

    let expired: Vec<(String, i64)> = sqlx::query_as(
        "DELETE FROM playback_cache_entries \
         WHERE last_accessed_at < now() - make_interval(secs => $1) \
         RETURNING relative_path, size_bytes",
    )
    .bind(ttl_seconds as f64)
    .fetch_all(store.pool())
    .await
    .map_err(CacheStoreError::Database)?;
    report.expired = expired.len() as u64;
    report.removed_bytes += remove_files(&config.root, &expired).await;

    let budget = i64::try_from(config.max_bytes).unwrap_or(i64::MAX);
    let evicted: Vec<(String, i64)> = sqlx::query_as(
        "DELETE FROM playback_cache_entries AS entry \
         USING ( \
             SELECT provider_id, external_id FROM ( \
                 SELECT provider_id, external_id, \
                        SUM(size_bytes) OVER ( \
                            ORDER BY last_accessed_at DESC, provider_id, external_id \
                        ) AS running \
                 FROM playback_cache_entries \
             ) AS ranked \
             WHERE running > $1 \
         ) AS victim \
         WHERE entry.provider_id = victim.provider_id \
           AND entry.external_id = victim.external_id \
         RETURNING entry.relative_path, entry.size_bytes",
    )
    .bind(budget)
    .fetch_all(store.pool())
    .await
    .map_err(CacheStoreError::Database)?;
    report.evicted = evicted.len() as u64;
    report.removed_bytes += remove_files(&config.root, &evicted).await;

    let known: Vec<(String,)> = sqlx::query_as("SELECT relative_path FROM playback_cache_entries")
        .fetch_all(store.pool())
        .await
        .map_err(CacheStoreError::Database)?;
    let known: HashSet<PathBuf> = known
        .into_iter()
        .map(|(path,)| config.root.join(path))
        .collect();
    let (orphans, orphan_bytes) = remove_orphans(&config.root, &known, config.orphan_grace).await;
    report.orphans = orphans;
    report.removed_bytes += orphan_bytes;

    let remaining: Option<i64> =
        sqlx::query_scalar("SELECT SUM(size_bytes)::BIGINT FROM playback_cache_entries")
            .fetch_one(store.pool())
            .await
            .map_err(CacheStoreError::Database)?;
    report.remaining_bytes = remaining
        .and_then(|bytes| u64::try_from(bytes).ok())
        .unwrap_or(0);

    Ok(report)
}

async fn remove_files(root: &Path, rows: &[(String, i64)]) -> u64 {
    let mut bytes = 0;
    for (relative, size) in rows {
        let path = root.join(relative);
        match tokio::fs::remove_file(&path).await {
            Ok(()) => bytes += u64::try_from(*size).unwrap_or(0),
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => {}
            Err(error) => {
                tracing::warn!(%error, path = %path.display(), "playback cache file not removed");
            }
        }
    }
    bytes
}

/// every regular file under the root that no row names and that is older
/// than the grace period, including abandoned temp files.
async fn remove_orphans(root: &Path, known: &HashSet<PathBuf>, grace: Duration) -> (u64, u64) {
    let mut removed = 0;
    let mut bytes = 0;
    let mut pending = vec![root.to_path_buf()];
    let now = SystemTime::now();
    while let Some(directory) = pending.pop() {
        let Ok(mut entries) = tokio::fs::read_dir(&directory).await else {
            continue;
        };
        while let Ok(Some(entry)) = entries.next_entry().await {
            let path = entry.path();
            let Ok(metadata) = entry.metadata().await else {
                continue;
            };
            if metadata.is_dir() {
                pending.push(path);
                continue;
            }
            if !metadata.is_file() || known.contains(&path) {
                continue;
            }
            let old_enough = metadata
                .modified()
                .ok()
                .and_then(|modified| now.duration_since(modified).ok())
                .is_none_or(|age| age >= grace);
            if !old_enough {
                continue;
            }
            match tokio::fs::remove_file(&path).await {
                Ok(()) => {
                    removed += 1;
                    bytes += metadata.len();
                }
                Err(error) => {
                    tracing::warn!(%error, path = %path.display(), "playback cache orphan not removed");
                }
            }
        }
    }
    (removed, bytes)
}
