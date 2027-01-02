use chrono::{DateTime, Utc};
use sqlx::{PgConnection, PgPool};
use uuid::Uuid;

use crate::library::domain::{PlaylistId, TrackId};
use crate::playlists::CommentPatch;

use super::domain::{
    ArtworkSourceUrl, ManagedPlaylist, ManagedPlaylistKind, ManagedPlaylistProvision,
    ManagedPlaylistRefresh, ManagedRefreshOutcome, ManagedTags, NamingGroup, RefreshCadence,
    RefreshRunFinish, RefreshRunRecord, RefreshRunStatus, RefreshStrategy,
    SYSTEM_CURATOR_DISPLAY_NAME, SYSTEM_CURATOR_USERNAME, TemplateKey, bounded_error_message,
};

const MANAGED_PLAYLIST_COLUMNS: &str = "m.playlist_id, m.owner_id, p.name, p.comment, p.public, \
     p.revision, \
     (SELECT count(*) FROM playlist_entries AS e WHERE e.playlist_id = p.id)::BIGINT AS track_count, \
     (SELECT COALESCE(SUM(t.duration_ms), 0)::BIGINT FROM playlist_entries AS e \
      JOIN tracks AS t ON t.id = e.track_id WHERE e.playlist_id = p.id) AS duration_ms, \
     m.template_key, m.kind, m.naming_group, m.tags, m.source_spec, \
     m.refresh_cadence_seconds, m.next_refresh_at, m.last_refreshed_at, m.readonly, \
     m.artwork_source_url, m.artwork_revision, m.enabled, m.last_error";

const MANAGED_PLAYLIST_SOURCE: &str = "FROM managed_playlists AS m \
     JOIN playlists AS p ON p.id = m.playlist_id";

pub struct PostgresManagedPlaylistStore {
    pool: PgPool,
}

impl PostgresManagedPlaylistStore {
    pub fn new(pool: PgPool) -> Self {
        Self { pool }
    }
}

#[derive(sqlx::FromRow)]
struct ManagedPlaylistRow {
    playlist_id: Uuid,
    owner_id: Uuid,
    name: String,
    comment: Option<String>,
    public: bool,
    revision: i64,
    track_count: i64,
    duration_ms: i64,
    template_key: String,
    kind: String,
    naming_group: Option<String>,
    tags: Vec<String>,
    source_spec: serde_json::Value,
    refresh_cadence_seconds: i64,
    next_refresh_at: DateTime<Utc>,
    last_refreshed_at: Option<DateTime<Utc>>,
    readonly: bool,
    artwork_source_url: Option<String>,
    artwork_revision: i64,
    enabled: bool,
    last_error: Option<String>,
}

#[derive(sqlx::FromRow)]
struct RefreshRunRow {
    id: Uuid,
    playlist_id: Uuid,
    started_at: DateTime<Utc>,
    finished_at: Option<DateTime<Utc>>,
    status: String,
    strategy: String,
    tracks_written: Option<i32>,
    tracks_retained: Option<i32>,
    llm_model: Option<String>,
    llm_tokens_in: Option<i32>,
    llm_tokens_out: Option<i32>,
    tool_calls_count: Option<i32>,
    summary_json: Option<serde_json::Value>,
    error_message: Option<String>,
}

impl PostgresManagedPlaylistStore {
    pub async fn ensure_system_curator(&self) -> Result<Uuid, ManagedPlaylistStoreError> {
        sqlx::query(
            "INSERT INTO users (id, username, display_name, role) \
             VALUES ($1, $2, $3, 'member') \
             ON CONFLICT (lower(username)) DO NOTHING",
        )
        .bind(Uuid::now_v7())
        .bind(SYSTEM_CURATOR_USERNAME)
        .bind(SYSTEM_CURATOR_DISPLAY_NAME)
        .execute(&self.pool)
        .await
        .map_err(store_error)?;

        sqlx::query_scalar::<_, Uuid>("SELECT id FROM users WHERE lower(username) = lower($1)")
            .bind(SYSTEM_CURATOR_USERNAME)
            .fetch_one(&self.pool)
            .await
            .map_err(store_error)
    }

    pub async fn provision(
        &self,
        spec: &ManagedPlaylistProvision,
    ) -> Result<ManagedPlaylist, ManagedPlaylistStoreError> {
        let mut transaction = self.pool.begin().await.map_err(store_error)?;
        if let Some(existing_id) =
            find_by_template(&mut transaction, spec.owner_id, spec.template_key.as_str()).await?
        {
            if spec.kind == ManagedPlaylistKind::DailyMix {
                sqlx::query(
                    "UPDATE playlists \
                     SET comment = COALESCE($2, comment), updated_at = CURRENT_TIMESTAMP \
                     WHERE id = $1",
                )
                .bind(existing_id)
                .bind(&spec.comment)
                .execute(&mut *transaction)
                .await
                .map_err(store_error)?;

                sqlx::query(
                    "UPDATE managed_playlists \
                     SET tags = $2, source_spec = $3, enabled = TRUE \
                     WHERE playlist_id = $1",
                )
                .bind(existing_id)
                .bind(spec.tags.as_slice())
                .bind(&spec.source_spec)
                .execute(&mut *transaction)
                .await
                .map_err(store_error)?;
            }
            let row = fetch_one_conn(&mut transaction, &existing_id).await?;
            transaction.commit().await.map_err(store_error)?;
            return decode_managed_playlist(row);
        }

        let playlist_id = Uuid::now_v7();
        sqlx::query(
            "INSERT INTO playlists (id, user_id, name, comment, public) \
             VALUES ($1, $2, $3, $4, $5)",
        )
        .bind(playlist_id)
        .bind(spec.owner_id)
        .bind(&spec.name)
        .bind(&spec.comment)
        .bind(spec.public)
        .execute(&mut *transaction)
        .await
        .map_err(store_error)?;

        let inserted = sqlx::query_scalar::<_, Uuid>(
            "INSERT INTO managed_playlists \
             (playlist_id, owner_id, template_key, kind, naming_group, tags, source_spec, \
              refresh_cadence_seconds, next_refresh_at, readonly) \
             VALUES ($1, $2, $3, $4, $5, $6, $7, $8, $9, $10) \
             ON CONFLICT (owner_id, template_key) DO NOTHING \
             RETURNING playlist_id",
        )
        .bind(playlist_id)
        .bind(spec.owner_id)
        .bind(spec.template_key.as_str())
        .bind(spec.kind.as_str())
        .bind(spec.naming_group.as_ref().map(NamingGroup::as_str))
        .bind(spec.tags.as_slice())
        .bind(&spec.source_spec)
        .bind(spec.cadence.as_i64())
        .bind(spec.next_refresh_at)
        .bind(spec.readonly)
        .fetch_optional(&mut *transaction)
        .await
        .map_err(store_error)?;

        if let Some(id) = inserted {
            let row = fetch_one_conn(&mut transaction, &id).await?;
            transaction.commit().await.map_err(store_error)?;
            return decode_managed_playlist(row);
        }

        // Another concurrent transaction won the (owner_id, template_key) insert.
        // Roll back our orphan `playlists` row and read the winner.
        transaction.rollback().await.map_err(store_error)?;
        let existing_id = sqlx::query_scalar::<_, Uuid>(
            "SELECT playlist_id FROM managed_playlists WHERE owner_id = $1 AND template_key = $2",
        )
        .bind(spec.owner_id)
        .bind(spec.template_key.as_str())
        .fetch_one(&self.pool)
        .await
        .map_err(store_error)?;
        let row = fetch_one_pool(&self.pool, &existing_id).await?;
        decode_managed_playlist(row)
    }

    pub async fn disable_excess_daily_mixes(
        &self,
        owner_id: Uuid,
        keep_count: usize,
    ) -> Result<u64, ManagedPlaylistStoreError> {
        let keep_keys: Vec<String> = (1..=keep_count).map(|i| format!("daily_mix_{i}")).collect();
        let result = sqlx::query(
            "UPDATE managed_playlists \
             SET enabled = FALSE \
             WHERE owner_id = $1 \
               AND kind = 'daily_mix' \
               AND enabled = TRUE \
               AND NOT (template_key = ANY($2))",
        )
        .bind(owner_id)
        .bind(&keep_keys)
        .execute(&self.pool)
        .await
        .map_err(store_error)?;

        Ok(result.rows_affected())
    }

    pub async fn find(
        &self,
        playlist_id: &PlaylistId,
    ) -> Result<Option<ManagedPlaylist>, ManagedPlaylistStoreError> {
        let row = sqlx::query_as::<_, ManagedPlaylistRow>(&format!(
            "SELECT {MANAGED_PLAYLIST_COLUMNS} {MANAGED_PLAYLIST_SOURCE} WHERE m.playlist_id = $1"
        ))
        .bind(playlist_id.as_uuid())
        .fetch_optional(&self.pool)
        .await
        .map_err(store_error)?;

        row.map(decode_managed_playlist).transpose()
    }

    pub async fn apply_refresh(
        &self,
        playlist_id: &PlaylistId,
        refresh: &ManagedPlaylistRefresh,
    ) -> Result<ManagedRefreshOutcome, ManagedPlaylistStoreError> {
        let mut transaction = self.pool.begin().await.map_err(store_error)?;
        let locked = sqlx::query_scalar::<_, i64>(
            "SELECT p.revision FROM playlists AS p \
             JOIN managed_playlists AS m ON m.playlist_id = p.id \
             WHERE p.id = $1 FOR UPDATE",
        )
        .bind(playlist_id.as_uuid())
        .fetch_optional(&mut *transaction)
        .await
        .map_err(store_error)?;

        if locked.is_none() {
            transaction.rollback().await.map_err(store_error)?;
            return Ok(ManagedRefreshOutcome::Missing);
        }

        if let Some(unknown_track) = first_unknown_track(&mut transaction, &refresh.tracks).await? {
            transaction.rollback().await.map_err(store_error)?;
            return Ok(ManagedRefreshOutcome::UnknownTrack {
                track_id: unknown_track,
            });
        }

        sqlx::query("DELETE FROM playlist_entries WHERE playlist_id = $1")
            .bind(playlist_id.as_uuid())
            .execute(&mut *transaction)
            .await
            .map_err(store_error)?;

        insert_entries(&mut transaction, playlist_id, &refresh.tracks).await?;

        let (comment_set, comment) = match &refresh.comment {
            CommentPatch::Keep => (false, None),
            CommentPatch::Set(comment) => (true, comment.as_deref()),
        };

        sqlx::query(
            "UPDATE playlists \
             SET name = COALESCE($2, name), \
                 comment = CASE WHEN $3 THEN $4 ELSE comment END, \
                 revision = revision + 1, \
                 updated_at = CURRENT_TIMESTAMP \
             WHERE id = $1",
        )
        .bind(playlist_id.as_uuid())
        .bind(refresh.name.as_deref())
        .bind(comment_set)
        .bind(comment)
        .execute(&mut *transaction)
        .await
        .map_err(store_error)?;

        let (artwork_set, artwork_url) = match &refresh.artwork_source_url {
            None => (false, None),
            Some(url) => (true, url.as_ref().map(ArtworkSourceUrl::as_str)),
        };

        sqlx::query(
            "UPDATE managed_playlists \
             SET last_refreshed_at = $2, \
                 next_refresh_at = $3, \
                 artwork_source_url = CASE WHEN $4 THEN $5 ELSE artwork_source_url END, \
                 artwork_revision = artwork_revision + CASE WHEN $6 THEN 1 ELSE 0 END, \
                 last_error = NULL \
             WHERE playlist_id = $1",
        )
        .bind(playlist_id.as_uuid())
        .bind(refresh.refreshed_at)
        .bind(refresh.next_refresh_at)
        .bind(artwork_set)
        .bind(artwork_url)
        .bind(refresh.bump_artwork_revision)
        .execute(&mut *transaction)
        .await
        .map_err(store_error)?;

        let row = fetch_one_conn(&mut transaction, playlist_id.as_uuid()).await?;
        let playlist = decode_managed_playlist(row)?;
        transaction.commit().await.map_err(store_error)?;

        Ok(ManagedRefreshOutcome::Applied(Box::new(playlist)))
    }

    pub async fn record_refresh_error(
        &self,
        playlist_id: &PlaylistId,
        error: Option<&str>,
    ) -> Result<bool, ManagedPlaylistStoreError> {
        let bounded = bounded_error_message(error);
        let affected =
            sqlx::query("UPDATE managed_playlists SET last_error = $2 WHERE playlist_id = $1")
                .bind(playlist_id.as_uuid())
                .bind(&bounded)
                .execute(&self.pool)
                .await
                .map_err(store_error)?
                .rows_affected();

        Ok(affected > 0)
    }

    pub async fn list_due(
        &self,
        now: DateTime<Utc>,
        limit: u32,
    ) -> Result<Vec<ManagedPlaylist>, ManagedPlaylistStoreError> {
        let rows = sqlx::query_as::<_, ManagedPlaylistRow>(&format!(
            "SELECT {MANAGED_PLAYLIST_COLUMNS} {MANAGED_PLAYLIST_SOURCE} \
             WHERE m.enabled AND m.next_refresh_at <= $1 \
             ORDER BY m.next_refresh_at ASC, m.playlist_id ASC \
             LIMIT $2"
        ))
        .bind(now)
        .bind(i64::from(limit))
        .fetch_all(&self.pool)
        .await
        .map_err(store_error)?;

        rows.into_iter().map(decode_managed_playlist).collect()
    }

    pub async fn start_run(
        &self,
        playlist_id: &PlaylistId,
        strategy: RefreshStrategy,
        started_at: DateTime<Utc>,
    ) -> Result<Uuid, ManagedPlaylistStoreError> {
        let id = Uuid::now_v7();
        sqlx::query(
            "INSERT INTO playlist_refresh_runs (id, playlist_id, started_at, status, strategy) \
             VALUES ($1, $2, $3, $4, $5)",
        )
        .bind(id)
        .bind(playlist_id.as_uuid())
        .bind(started_at)
        .bind(RefreshRunStatus::Running.as_str())
        .bind(strategy.as_str())
        .execute(&self.pool)
        .await
        .map_err(store_error)?;

        Ok(id)
    }

    pub async fn finish_run(
        &self,
        run_id: Uuid,
        finish: &RefreshRunFinish,
    ) -> Result<(), ManagedPlaylistStoreError> {
        let tracks_written = encode_nonnegative_u32(finish.tracks_written)?;
        let tracks_retained = encode_nonnegative_u32(finish.tracks_retained)?;
        let llm_tokens_in = encode_nonnegative_u32(finish.llm_tokens_in)?;
        let llm_tokens_out = encode_nonnegative_u32(finish.llm_tokens_out)?;
        let tool_calls_count = encode_nonnegative_u32(finish.tool_calls_count)?;
        let error_message = bounded_error_message(finish.error_message.as_deref());

        let updated = sqlx::query(
            "UPDATE playlist_refresh_runs \
             SET finished_at = $2, \
                 status = $3, \
                 strategy = $4, \
                 tracks_written = $5, \
                 tracks_retained = $6, \
                 llm_model = $7, \
                 llm_tokens_in = $8, \
                 llm_tokens_out = $9, \
                 tool_calls_count = $10, \
                 summary_json = $11, \
                 error_message = $12 \
             WHERE id = $1",
        )
        .bind(run_id)
        .bind(finish.finished_at)
        .bind(finish.status.as_str())
        .bind(finish.strategy.as_str())
        .bind(tracks_written)
        .bind(tracks_retained)
        .bind(&finish.llm_model)
        .bind(llm_tokens_in)
        .bind(llm_tokens_out)
        .bind(tool_calls_count)
        .bind(&finish.summary_json)
        .bind(&error_message)
        .execute(&self.pool)
        .await
        .map_err(store_error)?;

        if updated.rows_affected() == 0 {
            return Err(ManagedPlaylistStoreError::InvalidData);
        }

        Ok(())
    }

    pub async fn list_runs(
        &self,
        playlist_id: &PlaylistId,
        limit: u32,
    ) -> Result<Vec<RefreshRunRecord>, ManagedPlaylistStoreError> {
        let rows = sqlx::query_as::<_, RefreshRunRow>(
            "SELECT id, playlist_id, started_at, finished_at, status, strategy, \
                    tracks_written, tracks_retained, llm_model, llm_tokens_in, llm_tokens_out, \
                    tool_calls_count, summary_json, error_message \
             FROM playlist_refresh_runs \
             WHERE playlist_id = $1 \
             ORDER BY started_at DESC, id DESC \
             LIMIT $2",
        )
        .bind(playlist_id.as_uuid())
        .bind(i64::from(limit))
        .fetch_all(&self.pool)
        .await
        .map_err(store_error)?;

        rows.into_iter().map(decode_refresh_run).collect()
    }

    pub async fn next_refresh_at(
        &self,
        owner_id: Uuid,
        kind: ManagedPlaylistKind,
        now: DateTime<Utc>,
        cadence_seconds: u64,
    ) -> Result<DateTime<Utc>, ManagedPlaylistStoreError> {
        const DAY_SECONDS: u64 = 24 * 60 * 60;
        const DAYLIST_SLOT_CADENCE_SECONDS: u64 = 12 * 60 * 60;

        if kind == ManagedPlaylistKind::Daylist && cadence_seconds == DAYLIST_SLOT_CADENCE_SECONDS {
            return sqlx::query_scalar::<_, DateTime<Utc>>(
                "WITH tz_cte AS ( \
                     SELECT COALESCE( \
                         (SELECT u.timezone FROM users u \
                          WHERE u.id = $1 \
                            AND EXISTS (SELECT 1 FROM pg_timezone_names p WHERE p.name = u.timezone)), \
                         'UTC' \
                     ) AS tz \
                 ), \
                 local_now AS ( \
                     SELECT ($2 AT TIME ZONE tz) AS ts, tz FROM tz_cte \
                 ) \
                 SELECT ( \
                     CASE \
                         WHEN EXTRACT(HOUR FROM ts) < 6 THEN date_trunc('day', ts) + INTERVAL '6 hours' \
                         WHEN EXTRACT(HOUR FROM ts) < 18 THEN date_trunc('day', ts) + INTERVAL '18 hours' \
                         ELSE date_trunc('day', ts) + INTERVAL '1 day 6 hours' \
                     END \
                 ) AT TIME ZONE tz \
                 FROM local_now",
            )
            .bind(owner_id)
            .bind(now)
            .fetch_one(&self.pool)
            .await
            .map_err(store_error);
        }

        if cadence_seconds >= DAY_SECONDS
            && cadence_seconds.is_multiple_of(DAY_SECONDS)
            && let Ok(days) = i32::try_from(cadence_seconds / DAY_SECONDS)
        {
            return sqlx::query_scalar::<_, DateTime<Utc>>(
                "WITH tz_cte AS ( \
                     SELECT COALESCE( \
                         (SELECT u.timezone FROM users u \
                          WHERE u.id = $1 \
                            AND EXISTS (SELECT 1 FROM pg_timezone_names p WHERE p.name = u.timezone)), \
                         'UTC' \
                     ) AS tz \
                 ) \
                 SELECT ( \
                     date_trunc('day', $2 AT TIME ZONE tz) + make_interval(days => $3) \
                 ) AT TIME ZONE tz \
                 FROM tz_cte",
            )
            .bind(owner_id)
            .bind(now)
            .bind(days)
            .fetch_one(&self.pool)
            .await
            .map_err(store_error);
        }

        Ok(super::domain::next_refresh_at_utc(
            kind,
            now,
            cadence_seconds,
        ))
    }
}

async fn find_by_template(
    connection: &mut PgConnection,
    owner_id: Uuid,
    template_key: &str,
) -> Result<Option<Uuid>, ManagedPlaylistStoreError> {
    sqlx::query_scalar::<_, Uuid>(
        "SELECT playlist_id FROM managed_playlists WHERE owner_id = $1 AND template_key = $2",
    )
    .bind(owner_id)
    .bind(template_key)
    .fetch_optional(&mut *connection)
    .await
    .map_err(store_error)
}

async fn fetch_one_conn(
    connection: &mut PgConnection,
    playlist_id: &Uuid,
) -> Result<ManagedPlaylistRow, ManagedPlaylistStoreError> {
    sqlx::query_as::<_, ManagedPlaylistRow>(&format!(
        "SELECT {MANAGED_PLAYLIST_COLUMNS} {MANAGED_PLAYLIST_SOURCE} WHERE m.playlist_id = $1"
    ))
    .bind(playlist_id)
    .fetch_one(&mut *connection)
    .await
    .map_err(store_error)
}

async fn fetch_one_pool(
    pool: &PgPool,
    playlist_id: &Uuid,
) -> Result<ManagedPlaylistRow, ManagedPlaylistStoreError> {
    sqlx::query_as::<_, ManagedPlaylistRow>(&format!(
        "SELECT {MANAGED_PLAYLIST_COLUMNS} {MANAGED_PLAYLIST_SOURCE} WHERE m.playlist_id = $1"
    ))
    .bind(playlist_id)
    .fetch_one(pool)
    .await
    .map_err(store_error)
}

async fn first_unknown_track(
    connection: &mut PgConnection,
    tracks: &[TrackId],
) -> Result<Option<TrackId>, ManagedPlaylistStoreError> {
    if tracks.is_empty() {
        return Ok(None);
    }

    let candidate: Vec<Uuid> = tracks.iter().map(|track| *track.as_uuid()).collect();
    let unknown = sqlx::query_scalar::<_, Uuid>(
        "SELECT candidate.track_id FROM unnest($1::uuid[]) AS candidate(track_id) \
         WHERE NOT EXISTS (SELECT 1 FROM tracks WHERE tracks.id = candidate.track_id) LIMIT 1",
    )
    .bind(candidate)
    .fetch_optional(&mut *connection)
    .await
    .map_err(store_error)?;

    Ok(unknown.map(TrackId::from_uuid))
}

async fn insert_entries(
    connection: &mut PgConnection,
    playlist_id: &PlaylistId,
    tracks: &[TrackId],
) -> Result<(), ManagedPlaylistStoreError> {
    if tracks.is_empty() {
        return Ok(());
    }

    let candidate: Vec<Uuid> = tracks.iter().map(|track| *track.as_uuid()).collect();
    sqlx::query(
        "INSERT INTO playlist_entries (playlist_id, position, track_id) \
         SELECT $1, (candidate.ordinality - 1)::int, candidate.track_id \
         FROM unnest($2::uuid[]) WITH ORDINALITY AS candidate(track_id, ordinality)",
    )
    .bind(playlist_id.as_uuid())
    .bind(candidate)
    .execute(&mut *connection)
    .await
    .map_err(store_error)?;

    Ok(())
}

fn decode_managed_playlist(
    row: ManagedPlaylistRow,
) -> Result<ManagedPlaylist, ManagedPlaylistStoreError> {
    let track_count = u32::try_from(row.track_count.max(0))
        .map_err(|_| ManagedPlaylistStoreError::InvalidData)?;
    let duration_ms = u64::try_from(row.duration_ms.max(0))
        .map_err(|_| ManagedPlaylistStoreError::InvalidData)?;
    let template_key =
        TemplateKey::new(&row.template_key).map_err(|_| ManagedPlaylistStoreError::InvalidData)?;
    let kind =
        ManagedPlaylistKind::parse(&row.kind).ok_or(ManagedPlaylistStoreError::InvalidData)?;
    let naming_group = NamingGroup::optional(row.naming_group.as_deref())
        .map_err(|_| ManagedPlaylistStoreError::InvalidData)?;
    let cadence_seconds = u64::try_from(row.refresh_cadence_seconds)
        .map_err(|_| ManagedPlaylistStoreError::InvalidData)?;
    let cadence = RefreshCadence::from_seconds(cadence_seconds)
        .map_err(|_| ManagedPlaylistStoreError::InvalidData)?;
    let artwork_source_url = ArtworkSourceUrl::optional(row.artwork_source_url.as_deref())
        .map_err(|_| ManagedPlaylistStoreError::InvalidData)?;

    Ok(ManagedPlaylist {
        playlist_id: PlaylistId::from_uuid(row.playlist_id),
        owner_id: row.owner_id,
        name: row.name,
        comment: row.comment,
        public: row.public,
        revision: row.revision,
        track_count,
        duration_ms,
        template_key,
        kind,
        naming_group,
        tags: ManagedTags::from_raw(&row.tags),
        source_spec: row.source_spec,
        cadence,
        next_refresh_at: row.next_refresh_at,
        last_refreshed_at: row.last_refreshed_at,
        readonly: row.readonly,
        artwork_source_url,
        artwork_revision: row.artwork_revision,
        enabled: row.enabled,
        last_error: row.last_error,
    })
}

fn decode_refresh_run(row: RefreshRunRow) -> Result<RefreshRunRecord, ManagedPlaylistStoreError> {
    let status =
        RefreshRunStatus::parse(&row.status).ok_or(ManagedPlaylistStoreError::InvalidData)?;
    let strategy =
        RefreshStrategy::parse(&row.strategy).ok_or(ManagedPlaylistStoreError::InvalidData)?;

    Ok(RefreshRunRecord {
        id: row.id,
        playlist_id: PlaylistId::from_uuid(row.playlist_id),
        started_at: row.started_at,
        finished_at: row.finished_at,
        status,
        strategy,
        tracks_written: decode_nonnegative_i32(row.tracks_written)?,
        tracks_retained: decode_nonnegative_i32(row.tracks_retained)?,
        llm_model: row.llm_model,
        llm_tokens_in: decode_nonnegative_i32(row.llm_tokens_in)?,
        llm_tokens_out: decode_nonnegative_i32(row.llm_tokens_out)?,
        tool_calls_count: decode_nonnegative_i32(row.tool_calls_count)?,
        summary_json: row.summary_json,
        error_message: row.error_message,
    })
}

fn encode_nonnegative_u32(value: Option<u32>) -> Result<Option<i32>, ManagedPlaylistStoreError> {
    value
        .map(i32::try_from)
        .transpose()
        .map_err(|_| ManagedPlaylistStoreError::InvalidData)
}

fn decode_nonnegative_i32(value: Option<i32>) -> Result<Option<u32>, ManagedPlaylistStoreError> {
    value
        .map(u32::try_from)
        .transpose()
        .map_err(|_| ManagedPlaylistStoreError::InvalidData)
}

fn store_error(error: sqlx::Error) -> ManagedPlaylistStoreError {
    if let sqlx::Error::Database(database) = &error
        && (database.is_unique_violation()
            || database.is_check_violation()
            || database.is_foreign_key_violation())
    {
        return ManagedPlaylistStoreError::InvalidData;
    }

    ManagedPlaylistStoreError::Unavailable
}

#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum ManagedPlaylistStoreError {
    #[error("managed playlist data is invalid")]
    InvalidData,
    #[error("managed playlist store is unavailable")]
    Unavailable,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LibraryRecording {
    pub track_id: TrackId,
    pub title: String,
    pub artists: Vec<String>,
    pub duration_ms: Option<u64>,
    pub owned: bool,
}

impl PostgresManagedPlaylistStore {
    pub async fn recordings(
        &self,
        artist: &str,
        title_word: &str,
        video: &crate::library::domain::SourceIdentity,
        limit: u32,
    ) -> Result<Vec<LibraryRecording>, ManagedPlaylistStoreError> {
        #[derive(sqlx::FromRow)]
        struct RecordingRow {
            id: Uuid,
            title: String,
            duration_ms: Option<i64>,
            owned: bool,
            artists: Vec<String>,
        }
        let rows = sqlx::query_as::<_, RecordingRow>(
            "SELECT t.id, t.title, t.duration_ms,                     EXISTS (SELECT 1 FROM track_sources AS s WHERE s.track_id = t.id AND s.provider_id = $1 AND s.missing_at IS NULL) AS owned,                     ARRAY(SELECT c.name FROM track_artist_credits AS c WHERE c.track_id = t.id ORDER BY c.position) AS artists              FROM tracks AS t              WHERE EXISTS (SELECT 1 FROM track_artist_credits AS c WHERE c.track_id = t.id AND lower(c.name) = lower($2))                AND strpos(lower(t.title), lower($3)) > 0                AND EXISTS (SELECT 1 FROM track_sources AS s WHERE s.track_id = t.id AND NOT (s.provider_id = $4 AND s.external_id = $5))              ORDER BY owned DESC, t.created_at ASC, t.id ASC LIMIT $6",
        )
        .bind(crate::library::domain::LOCAL_PROVIDER_ID)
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
            .map(|r| LibraryRecording {
                track_id: TrackId::from_uuid(r.id),
                title: r.title,
                artists: r.artists,
                duration_ms: r.duration_ms.and_then(|ms| u64::try_from(ms).ok()),
                owned: r.owned,
            })
            .collect())
    }
}
