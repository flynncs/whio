use async_trait::async_trait;
use sqlx::PgPool;

use super::{CACHED_SUFFIX, CacheStoreError, CachedMedia, PlaybackCacheStore};

/// cache rows in `playback_cache_entries`. recording an entry also copies
/// its facts onto the global source row, so catalogue responses can report
/// the format and bitrate the track is actually served in.
#[derive(Clone)]
pub struct PgPlaybackCacheStore {
    pool: PgPool,
}

type EntryRow = (
    String,
    i64,
    String,
    String,
    String,
    Option<i32>,
    Option<i32>,
    Option<i16>,
    Option<i64>,
);

impl PgPlaybackCacheStore {
    pub fn new(pool: PgPool) -> Self {
        Self { pool }
    }

    pub(crate) fn pool(&self) -> &PgPool {
        &self.pool
    }
}

fn decode(row: EntryRow) -> Result<CachedMedia, CacheStoreError> {
    let positive_u32 = |value: Option<i32>| -> Result<Option<u32>, CacheStoreError> {
        value
            .map(|value| u32::try_from(value).map_err(|_| CacheStoreError::InvalidData))
            .transpose()
    };
    Ok(CachedMedia {
        relative_path: row.0,
        size_bytes: u64::try_from(row.1).map_err(|_| CacheStoreError::InvalidData)?,
        content_type: row.2,
        container: row.3,
        codec: row.4,
        bitrate_kbps: positive_u32(row.5)?,
        sample_rate_hz: positive_u32(row.6)?,
        channels: row
            .7
            .map(|value| u8::try_from(value).map_err(|_| CacheStoreError::InvalidData))
            .transpose()?,
        duration_ms: row
            .8
            .map(|value| u64::try_from(value).map_err(|_| CacheStoreError::InvalidData))
            .transpose()?,
    })
}

fn to_i32(value: Option<u32>) -> Option<i32> {
    value.and_then(|value| i32::try_from(value).ok())
}

#[async_trait]
impl PlaybackCacheStore for PgPlaybackCacheStore {
    async fn find(
        &self,
        provider_id: &str,
        external_id: &str,
    ) -> Result<Option<CachedMedia>, CacheStoreError> {
        let row = sqlx::query_as::<_, EntryRow>(
            "SELECT relative_path, size_bytes, content_type, container, codec, \
                    bitrate_kbps, sample_rate_hz, channels, duration_ms \
             FROM playback_cache_entries \
             WHERE provider_id = $1 AND external_id = $2",
        )
        .bind(provider_id)
        .bind(external_id)
        .fetch_optional(&self.pool)
        .await
        .map_err(CacheStoreError::Database)?;
        row.map(decode).transpose()
    }

    async fn record(
        &self,
        provider_id: &str,
        external_id: &str,
        media: &CachedMedia,
    ) -> Result<(), CacheStoreError> {
        let size = i64::try_from(media.size_bytes).map_err(|_| CacheStoreError::InvalidData)?;
        let bitrate = to_i32(media.bitrate_kbps);
        let sample_rate = to_i32(media.sample_rate_hz);
        let channels = media.channels.map(i16::from);
        let duration = media
            .duration_ms
            .and_then(|duration| i64::try_from(duration).ok());

        let mut tx = self.pool.begin().await.map_err(CacheStoreError::Database)?;
        sqlx::query(
            "INSERT INTO playback_cache_entries \
                (provider_id, external_id, relative_path, size_bytes, content_type, container, \
                 codec, bitrate_kbps, sample_rate_hz, channels, duration_ms) \
             VALUES ($1, $2, $3, $4, $5, $6, $7, $8, $9, $10, $11) \
             ON CONFLICT (provider_id, external_id) DO UPDATE SET \
                relative_path = EXCLUDED.relative_path, \
                size_bytes = EXCLUDED.size_bytes, \
                content_type = EXCLUDED.content_type, \
                container = EXCLUDED.container, \
                codec = EXCLUDED.codec, \
                bitrate_kbps = EXCLUDED.bitrate_kbps, \
                sample_rate_hz = EXCLUDED.sample_rate_hz, \
                channels = EXCLUDED.channels, \
                duration_ms = EXCLUDED.duration_ms, \
                last_accessed_at = now()",
        )
        .bind(provider_id)
        .bind(external_id)
        .bind(&media.relative_path)
        .bind(size)
        .bind(&media.content_type)
        .bind(&media.container)
        .bind(&media.codec)
        .bind(bitrate)
        .bind(sample_rate)
        .bind(channels)
        .bind(duration)
        .execute(&mut *tx)
        .await
        .map_err(CacheStoreError::Database)?;

        sqlx::query(
            "UPDATE track_sources SET \
                content_type = $3, suffix = $4, container = $5, codec = $6, \
                size_bytes = $7, \
                bitrate_kbps = COALESCE($8, bitrate_kbps), \
                sample_rate_hz = COALESCE($9, sample_rate_hz), \
                channels = COALESCE($10, channels) \
             WHERE provider_id = $1 AND source_scope = 'global' AND external_id = $2",
        )
        .bind(provider_id)
        .bind(external_id)
        .bind(&media.content_type)
        .bind(CACHED_SUFFIX)
        .bind(&media.container)
        .bind(&media.codec)
        .bind(size)
        .bind(bitrate)
        .bind(sample_rate)
        .bind(channels)
        .execute(&mut *tx)
        .await
        .map_err(CacheStoreError::Database)?;

        tx.commit().await.map_err(CacheStoreError::Database)
    }

    async fn touch(&self, provider_id: &str, external_id: &str) -> Result<(), CacheStoreError> {
        sqlx::query(
            "UPDATE playback_cache_entries \
             SET last_accessed_at = now(), hit_count = hit_count + 1 \
             WHERE provider_id = $1 AND external_id = $2",
        )
        .bind(provider_id)
        .bind(external_id)
        .execute(&self.pool)
        .await
        .map_err(CacheStoreError::Database)?;
        Ok(())
    }

    async fn remove(&self, provider_id: &str, external_id: &str) -> Result<(), CacheStoreError> {
        sqlx::query(
            "DELETE FROM playback_cache_entries WHERE provider_id = $1 AND external_id = $2",
        )
        .bind(provider_id)
        .bind(external_id)
        .execute(&self.pool)
        .await
        .map_err(CacheStoreError::Database)?;
        Ok(())
    }
}
