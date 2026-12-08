//! Postgres lookup of library tracks a music video may be swapped for.

use async_trait::async_trait;
use sqlx::PgPool;
use uuid::Uuid;

use crate::features::music_library::domain::{LOCAL_PROVIDER_ID, SourceIdentity, TrackId};

use super::ports::{LibraryRecording, ManagedPlaylistStoreError, RecordingLookup};

pub struct PostgresRecordingLookup {
    pool: PgPool,
}

impl PostgresRecordingLookup {
    pub fn new(pool: PgPool) -> Self {
        Self { pool }
    }
}

#[derive(sqlx::FromRow)]
struct RecordingRow {
    id: Uuid,
    title: String,
    duration_ms: Option<i64>,
    owned: bool,
    artists: Vec<String>,
}

#[async_trait]
impl RecordingLookup for PostgresRecordingLookup {
    async fn recordings(
        &self,
        artist: &str,
        title_word: &str,
        video: &SourceIdentity,
        limit: u32,
    ) -> Result<Vec<LibraryRecording>, ManagedPlaylistStoreError> {
        let rows = sqlx::query_as::<_, RecordingRow>(
            "SELECT t.id, t.title, t.duration_ms, \
                    EXISTS (SELECT 1 FROM track_sources AS s \
                            WHERE s.track_id = t.id AND s.provider_id = $1 \
                              AND s.missing_at IS NULL) AS owned, \
                    ARRAY(SELECT c.name FROM track_artist_credits AS c \
                          WHERE c.track_id = t.id ORDER BY c.position) AS artists \
             FROM tracks AS t \
             WHERE EXISTS (SELECT 1 FROM track_artist_credits AS c \
                           WHERE c.track_id = t.id AND lower(c.name) = lower($2)) \
               AND strpos(lower(t.title), lower($3)) > 0 \
               AND EXISTS (SELECT 1 FROM track_sources AS s \
                           WHERE s.track_id = t.id \
                             AND NOT (s.provider_id = $4 AND s.external_id = $5)) \
             ORDER BY owned DESC, t.created_at ASC, t.id ASC \
             LIMIT $6",
        )
        .bind(LOCAL_PROVIDER_ID)
        .bind(artist)
        .bind(title_word)
        .bind(video.provider_id().as_str())
        .bind(video.external_id())
        .bind(i64::from(limit))
        .fetch_all(&self.pool)
        .await
        .map_err(|error| {
            tracing::warn!(%error, "recording lookup failed");
            ManagedPlaylistStoreError::Unavailable
        })?;

        Ok(rows
            .into_iter()
            .map(|row| LibraryRecording {
                track_id: TrackId::from_uuid(row.id),
                title: row.title,
                artists: row.artists,
                duration_ms: row.duration_ms.and_then(|ms| u64::try_from(ms).ok()),
                owned: row.owned,
            })
            .collect())
    }
}
