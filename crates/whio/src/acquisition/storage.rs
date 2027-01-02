use std::{collections::HashMap, path::PathBuf};

use chrono::{DateTime, Utc};
use serde::{Serialize, de::DeserializeOwned};
use sqlx::PgPool;
use uuid::Uuid;

use crate::acquisition::jobs::{
    ACQUISITION_MAX_ATTEMPTS, ACQUISITION_PRIORITY, ACQUISITION_QUEUE, AcquisitionAdvanceV1,
};
use crate::library::domain::TrackId;
use crate::platform::jobs::{PendingJob, enqueue};

use super::domain::{
    AcquisitionOrigin, Attempt, AttemptFile, AttemptState, OriginKind, Request, RequestState,
};
use super::ports::{AcquisitionTarget, ExpectedTrack, ImportedItem, MbId, ReleaseCandidate};

const REQ_COLS: &str = "id, origin_kind, origin_id, target_kind, target_id, artist, title, \
    expected_tracks, candidates, state, reason, attempts, created_at, updated_at";
const ATT_COLS: &str =
    "request_id, attempt, state, reason, files, handles, delivered, imported, created_at";
const TERMINAL_STATES: &str = "'completed', 'already_owned', 'release_not_found', \
    'release_ambiguous', 'no_candidate', 'exhausted', 'import_mismatch'";

#[derive(Debug, thiserror::Error)]
pub enum StorageError {
    #[error("acquisition storage failed")]
    Database(#[source] sqlx::Error),
    #[error("job enqueue failed")]
    Enqueue(#[source] crate::platform::jobs::JobsError),
    #[error("acquisition storage is inconsistent")]
    Inconsistent,
}

#[derive(sqlx::FromRow)]
struct RequestRow {
    id: Uuid,
    origin_kind: String,
    origin_id: String,
    target_kind: Option<String>,
    target_id: Option<String>,
    artist: Option<String>,
    title: Option<String>,
    expected_tracks: String,
    candidates: String,
    state: String,
    reason: Option<String>,
    attempts: i32,
    created_at: DateTime<Utc>,
    updated_at: DateTime<Utc>,
}

#[derive(sqlx::FromRow)]
struct AttemptRow {
    request_id: Uuid,
    attempt: i16,
    state: String,
    reason: Option<String>,
    files: String,
    handles: String,
    delivered: String,
    imported: String,
    created_at: DateTime<Utc>,
}

pub(crate) async fn live_track_origins(pool: &PgPool) -> Result<Vec<TrackId>, StorageError> {
    sqlx::query_scalar::<_, String>(&format!(
        "SELECT DISTINCT origin_id FROM acquisition_requests \
         WHERE origin_kind = 'track' AND state NOT IN ({TERMINAL_STATES}) ORDER BY origin_id"
    ))
    .fetch_all(pool)
    .await
    .map_err(StorageError::Database)?
    .into_iter()
    .map(|id| id.parse().map_err(|_| StorageError::Inconsistent))
    .collect()
}

pub(crate) async fn find_request(pool: &PgPool, id: Uuid) -> Result<Option<Request>, StorageError> {
    sqlx::query_as::<_, RequestRow>(&format!(
        "SELECT {REQ_COLS} FROM acquisition_requests WHERE id = $1"
    ))
    .bind(id)
    .fetch_optional(pool)
    .await
    .map_err(StorageError::Database)?
    .map(decode_request)
    .transpose()
}

pub(crate) async fn find_live_by_origin(
    pool: &PgPool,
    kind: OriginKind,
    id: &str,
) -> Result<Option<Request>, StorageError> {
    sqlx::query_as::<_, RequestRow>(&format!(
        "SELECT {REQ_COLS} FROM acquisition_requests \
         WHERE origin_kind = $1 AND origin_id = $2 AND state NOT IN ({TERMINAL_STATES}) \
         ORDER BY created_at DESC LIMIT 1"
    ))
    .bind(kind.as_str())
    .bind(id)
    .fetch_optional(pool)
    .await
    .map_err(StorageError::Database)?
    .map(decode_request)
    .transpose()
}

pub(crate) async fn list_latest_by_origins(
    pool: &PgPool,
    origin_ids: &[String],
) -> Result<Vec<Request>, StorageError> {
    let rows = sqlx::query_as::<_, RequestRow>(&format!(
        "SELECT {REQ_COLS} FROM acquisition_requests WHERE origin_id = ANY($1) ORDER BY created_at DESC"
    ))
    .bind(origin_ids)
    .fetch_all(pool)
    .await
    .map_err(StorageError::Database)?;
    let mut latest = HashMap::new();
    for row in rows {
        let req = decode_request(row)?;
        latest.entry(req.origin.id()).or_insert(req);
    }
    Ok(origin_ids
        .iter()
        .filter_map(|id| latest.remove(id))
        .collect())
}

pub(crate) async fn insert_request(
    pool: &PgPool,
    id: Uuid,
    origin: &AcquisitionOrigin,
) -> Result<Option<Request>, StorageError> {
    let (kind, origin_id) = origin.key();
    let mut tx = pool.begin().await.map_err(StorageError::Database)?;
    match sqlx::query(
        "INSERT INTO acquisition_requests (id, origin_kind, origin_id, state) \
         VALUES ($1, $2, $3, 'pending') ON CONFLICT DO NOTHING",
    )
    .bind(id)
    .bind(kind.as_str())
    .bind(origin_id)
    .execute(&mut *tx)
    .await
    {
        Ok(res) if res.rows_affected() == 0 => {
            tx.commit().await.map_err(StorageError::Database)?;
            return Ok(None);
        }
        Ok(_) => {}
        Err(sqlx::Error::Database(db)) if db.code().as_deref() == Some("23505") => {
            tx.rollback().await.map_err(StorageError::Database)?;
            return Ok(None);
        }
        Err(e) => return Err(StorageError::Database(e)),
    }
    enqueue(
        &mut tx,
        PendingJob {
            queue: ACQUISITION_QUEUE,
            payload: &AcquisitionAdvanceV1::for_request(id),
            priority: ACQUISITION_PRIORITY,
            max_attempts: ACQUISITION_MAX_ATTEMPTS,
            operation_id: id,
            coalesce: true,
        },
    )
    .await
    .map_err(StorageError::Enqueue)?;
    tx.commit().await.map_err(StorageError::Database)?;
    find_request(pool, id).await
}

pub(crate) async fn start_new_attempt(
    pool: &PgPool,
    id: Uuid,
    number: u16,
    files: &[AttemptFile],
) -> Result<(), StorageError> {
    let mut tx = pool.begin().await.map_err(StorageError::Database)?;
    sqlx::query(
        "INSERT INTO acquisition_attempts (request_id, attempt, state, files) \
         VALUES ($1, $2, 'transferring', $3) ON CONFLICT (request_id, attempt) DO NOTHING",
    )
    .bind(id)
    .bind(i16::try_from(number).map_err(|_| StorageError::Inconsistent)?)
    .bind(json(&files)?)
    .execute(&mut *tx)
    .await
    .map_err(StorageError::Database)?;
    sqlx::query(
        "UPDATE acquisition_requests SET state = 'transferring', reason = NULL, \
         attempts = GREATEST(attempts, $2), updated_at = CURRENT_TIMESTAMP WHERE id = $1",
    )
    .bind(id)
    .bind(i32::from(number))
    .execute(&mut *tx)
    .await
    .map_err(StorageError::Database)?;
    tx.commit().await.map_err(StorageError::Database)
}

#[allow(clippy::too_many_arguments)]
pub(crate) async fn record_attempt(
    pool: &PgPool,
    id: Uuid,
    number: u16,
    state: AttemptState,
    reason: Option<&str>,
    handles: &[Option<String>],
    delivered: &[PathBuf],
    imported: &[ImportedItem],
    request_state: RequestState,
    request_reason: Option<&str>,
) -> Result<(), StorageError> {
    let attempt = i16::try_from(number).unwrap_or(i16::MAX);
    let mut tx = pool.begin().await.map_err(StorageError::Database)?;
    sqlx::query(
        "UPDATE acquisition_attempts SET state = $3, reason = $4, handles = $5, \
         delivered = $6, imported = $7, finish_intent = NULL, updated_at = CURRENT_TIMESTAMP \
         WHERE request_id = $1 AND attempt = $2",
    )
    .bind(id)
    .bind(attempt)
    .bind(state.as_str())
    .bind(reason)
    .bind(json(&handles)?)
    .bind(json(&delivered)?)
    .bind(json(&imported)?)
    .execute(&mut *tx)
    .await
    .map_err(StorageError::Database)?;
    sqlx::query(
        "UPDATE acquisition_requests SET state = $3, reason = $4, \
         attempts = GREATEST(attempts, $2), updated_at = CURRENT_TIMESTAMP WHERE id = $1",
    )
    .bind(id)
    .bind(attempt)
    .bind(request_state.as_str())
    .bind(request_reason)
    .execute(&mut *tx)
    .await
    .map_err(StorageError::Database)?;
    tx.commit().await.map_err(StorageError::Database)
}

pub(crate) async fn set_target(
    pool: &PgPool,
    id: Uuid,
    target: &AcquisitionTarget,
    artist: &str,
    title: &str,
    expected_tracks: &[ExpectedTrack],
) -> Result<(), StorageError> {
    sqlx::query(
        "UPDATE acquisition_requests SET target_kind = $2, target_id = $3, artist = $4, \
         title = $5, expected_tracks = $6, updated_at = CURRENT_TIMESTAMP WHERE id = $1",
    )
    .bind(id)
    .bind(target.kind())
    .bind(target.id().to_string())
    .bind(artist)
    .bind(title)
    .bind(json(&expected_tracks)?)
    .execute(pool)
    .await
    .map_err(StorageError::Database)?;
    Ok(())
}

pub(crate) async fn set_candidates(
    pool: &PgPool,
    id: Uuid,
    candidates: &[ReleaseCandidate],
) -> Result<(), StorageError> {
    sqlx::query("UPDATE acquisition_requests SET candidates = $2, updated_at = CURRENT_TIMESTAMP WHERE id = $1")
        .bind(id)
        .bind(json(&candidates)?)
        .execute(pool)
        .await
        .map_err(StorageError::Database)?;
    Ok(())
}

pub(crate) async fn set_state(
    pool: &PgPool,
    id: Uuid,
    state: RequestState,
    reason: Option<&str>,
) -> Result<(), StorageError> {
    sqlx::query("UPDATE acquisition_requests SET state = $2, reason = $3, updated_at = CURRENT_TIMESTAMP WHERE id = $1")
        .bind(id)
        .bind(state.as_str())
        .bind(reason)
        .execute(pool)
        .await
        .map_err(StorageError::Database)?;
    Ok(())
}

pub(crate) async fn load_attempts(pool: &PgPool, id: Uuid) -> Result<Vec<Attempt>, StorageError> {
    sqlx::query_as::<_, AttemptRow>(&format!(
        "SELECT {ATT_COLS} FROM acquisition_attempts WHERE request_id = $1 ORDER BY attempt"
    ))
    .bind(id)
    .fetch_all(pool)
    .await
    .map_err(StorageError::Database)?
    .into_iter()
    .map(decode_attempt)
    .collect()
}

fn json<T: Serialize>(value: &T) -> Result<String, StorageError> {
    serde_json::to_string(value).map_err(|_| StorageError::Inconsistent)
}

fn parse<T: DeserializeOwned>(value: &str) -> Result<T, StorageError> {
    serde_json::from_str(value).map_err(|_| StorageError::Inconsistent)
}

fn decode_request(row: RequestRow) -> Result<Request, StorageError> {
    let origin = OriginKind::parse(&row.origin_kind)
        .and_then(|k| AcquisitionOrigin::parse(k, &row.origin_id))
        .ok_or(StorageError::Inconsistent)?;
    let target = match row.target_kind.as_deref() {
        Some(kind) => {
            let id = row
                .target_id
                .as_deref()
                .and_then(MbId::parse)
                .ok_or(StorageError::Inconsistent)?;
            Some(match kind {
                "release" => AcquisitionTarget::Release(id),
                "recording" => AcquisitionTarget::Recording(id),
                _ => return Err(StorageError::Inconsistent),
            })
        }
        None => None,
    };
    Ok(Request {
        id: row.id,
        origin,
        target,
        artist: row.artist,
        title: row.title,
        expected_tracks: parse(&row.expected_tracks)?,
        candidates: parse(&row.candidates)?,
        state: RequestState::parse(&row.state).ok_or(StorageError::Inconsistent)?,
        reason: row.reason,
        attempts: u16::try_from(row.attempts).map_err(|_| StorageError::Inconsistent)?,
        created_at: row.created_at,
        updated_at: row.updated_at,
    })
}

fn decode_attempt(row: AttemptRow) -> Result<Attempt, StorageError> {
    Ok(Attempt {
        request_id: row.request_id,
        number: u16::try_from(row.attempt).map_err(|_| StorageError::Inconsistent)?,
        state: AttemptState::parse(&row.state).ok_or(StorageError::Inconsistent)?,
        reason: row.reason,
        files: parse(&row.files)?,
        handles: parse(&row.handles)?,
        delivered: parse(&row.delivered)?,
        imported: parse(&row.imported)?,
        created_at: row.created_at,
    })
}
