//! Per-user saved play queue (restore queue), backed directly by PostgreSQL.

use sqlx::{PgConnection, PgPool};
use thiserror::Error;
use uuid::Uuid;

use crate::library::{
    TrackRepositoryError, domain::TrackId, storage::postgres::decode::repository_error,
};

pub const MAX_RESTORE_QUEUE_ENTRIES: usize = 1000;

#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct RestoreQueueEntryId(Uuid);

impl RestoreQueueEntryId {
    pub fn new() -> Self {
        Self(Uuid::now_v7())
    }
    pub fn from_uuid(value: Uuid) -> Self {
        Self(value)
    }
    pub fn as_uuid(&self) -> &Uuid {
        &self.0
    }
}

impl Default for RestoreQueueEntryId {
    fn default() -> Self {
        Self::new()
    }
}

impl std::fmt::Display for RestoreQueueEntryId {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "{}", self.0)
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RestoreQueueEntry {
    entry_id: RestoreQueueEntryId,
    position: u32,
    track_id: TrackId,
}

impl RestoreQueueEntry {
    pub fn new(entry_id: RestoreQueueEntryId, position: u32, track_id: TrackId) -> Self {
        Self {
            entry_id,
            position,
            track_id,
        }
    }
    pub fn entry_id(&self) -> &RestoreQueueEntryId {
        &self.entry_id
    }
    pub fn position(&self) -> u32 {
        self.position
    }
    pub fn track_id(&self) -> &TrackId {
        &self.track_id
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RestoreQueueSnapshot {
    user_id: Uuid,
    changed_by: Uuid,
    changed_by_username: String,
    current_index: Option<u32>,
    position_ms: u64,
    revision: i64,
    changed_at: chrono::DateTime<chrono::Utc>,
    entries: Vec<RestoreQueueEntry>,
}

impl RestoreQueueSnapshot {
    #[expect(clippy::too_many_arguments)]
    pub fn new(
        user_id: Uuid,
        changed_by: Uuid,
        changed_by_username: String,
        current_index: Option<u32>,
        position_ms: u64,
        revision: i64,
        changed_at: chrono::DateTime<chrono::Utc>,
        entries: Vec<RestoreQueueEntry>,
    ) -> Self {
        Self {
            user_id,
            changed_by,
            changed_by_username,
            current_index,
            position_ms,
            revision,
            changed_at,
            entries,
        }
    }
    pub fn user_id(&self) -> Uuid {
        self.user_id
    }
    pub fn changed_by(&self) -> Uuid {
        self.changed_by
    }
    pub fn changed_by_username(&self) -> &str {
        &self.changed_by_username
    }
    pub fn current_index(&self) -> Option<u32> {
        self.current_index
    }
    pub fn position_ms(&self) -> u64 {
        self.position_ms
    }
    pub fn revision(&self) -> i64 {
        self.revision
    }
    pub fn changed_at(&self) -> chrono::DateTime<chrono::Utc> {
        self.changed_at
    }
    pub fn entries(&self) -> &[RestoreQueueEntry] {
        &self.entries
    }
    pub fn is_empty(&self) -> bool {
        self.entries.is_empty()
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RestoreQueueSave {
    pub entries: Vec<TrackId>,
    pub current_index: Option<u32>,
    pub position_ms: u64,
}

#[derive(Debug, Clone, PartialEq, Eq, Error)]
pub enum RestoreQueueValidationError {
    #[error("restore queue holds at most {max_entries} entries")]
    TooManyEntries { max_entries: usize },
    #[error("track {track_id} is not in the library")]
    UnknownTrack { track_id: TrackId },
    #[error("current index {index} is not within {entry_count} entries")]
    CurrentIndexOutOfRange { index: u32, entry_count: usize },
    #[error("a restore queue with {entry_count} entries must name a current index")]
    CurrentIndexMissing { entry_count: usize },
}

#[derive(Debug, Error)]
pub enum RestoreQueueError {
    #[error("the restore queue is not configured")]
    Disabled,
    #[error("restore queue repository failed")]
    Repository(#[source] TrackRepositoryError),
    #[error("restore queue has revision {current_revision}, not the requested revision")]
    Conflict { current_revision: i64 },
    #[error(transparent)]
    Invalid(#[from] RestoreQueueValidationError),
}

#[derive(sqlx::FromRow)]
struct QueueRow {
    current_index: Option<i32>,
    position_ms: i64,
    revision: i64,
    changed_by: Uuid,
    username: String,
    changed_at: chrono::DateTime<chrono::Utc>,
    entry_id: Option<Uuid>,
    position: Option<i32>,
    track_id: Option<Uuid>,
}

pub struct RestoreQueueService {
    pool: Option<PgPool>,
}

impl RestoreQueueService {
    pub fn new(pool: PgPool) -> Self {
        Self { pool: Some(pool) }
    }

    pub fn disabled() -> Self {
        Self { pool: None }
    }

    fn pool(&self) -> Result<&PgPool, RestoreQueueError> {
        self.pool.as_ref().ok_or(RestoreQueueError::Disabled)
    }

    pub async fn read(
        &self,
        user: Uuid,
    ) -> Result<Option<RestoreQueueSnapshot>, RestoreQueueError> {
        let rows = sqlx::query_as::<_, QueueRow>(
            "SELECT q.current_index, q.position_ms, q.revision, q.changed_by, u.username, \
             q.changed_at, e.entry_id, e.position, e.track_id \
             FROM restore_queues AS q JOIN users AS u ON u.id = q.changed_by \
             LEFT JOIN restore_queue_entries AS e ON e.queue_user_id = q.user_id \
             WHERE q.user_id = $1 ORDER BY e.position",
        )
        .bind(user)
        .fetch_all(self.pool()?)
        .await
        .map_err(|e| RestoreQueueError::Repository(repository_error(e)))?;

        let Some(head) = rows.first() else {
            return Ok(None);
        };
        let current_index = head
            .current_index
            .map(u32::try_from)
            .transpose()
            .map_err(|_| RestoreQueueError::Repository(TrackRepositoryError::InvalidData))?;
        let position_ms = u64::try_from(head.position_ms)
            .map_err(|_| RestoreQueueError::Repository(TrackRepositoryError::InvalidData))?;
        let (revision, changed_by, changed_at, username) = (
            head.revision,
            head.changed_by,
            head.changed_at,
            head.username.clone(),
        );
        let mut entries = Vec::with_capacity(rows.len());
        for row in rows {
            if let (Some(eid), Some(pos), Some(tid)) = (row.entry_id, row.position, row.track_id) {
                entries.push(decode_entry((eid, pos, tid)).map_err(RestoreQueueError::Repository)?);
            }
        }
        Ok(Some(RestoreQueueSnapshot::new(
            user,
            changed_by,
            username,
            current_index,
            position_ms,
            revision,
            changed_at,
            entries,
        )))
    }

    pub async fn save(
        &self,
        user: Uuid,
        save: RestoreQueueSave,
    ) -> Result<RestoreQueueSnapshot, RestoreQueueError> {
        self.save_at_revision(user, save, None).await
    }

    pub async fn save_at_revision(
        &self,
        user: Uuid,
        save: RestoreQueueSave,
        expected_revision: Option<i64>,
    ) -> Result<RestoreQueueSnapshot, RestoreQueueError> {
        let pool = self.pool()?;
        let entry_count = save.entries.len();
        if entry_count > MAX_RESTORE_QUEUE_ENTRIES {
            return Err(RestoreQueueValidationError::TooManyEntries {
                max_entries: MAX_RESTORE_QUEUE_ENTRIES,
            }
            .into());
        }
        match save.current_index {
            None if entry_count > 0 => {
                return Err(
                    RestoreQueueValidationError::CurrentIndexMissing { entry_count }.into(),
                );
            }
            Some(index) if usize::try_from(index).unwrap_or(usize::MAX) >= entry_count => {
                return Err(RestoreQueueValidationError::CurrentIndexOutOfRange {
                    index,
                    entry_count,
                }
                .into());
            }
            _ => {}
        }
        let current_index = save
            .current_index
            .map(i32::try_from)
            .transpose()
            .map_err(|_| RestoreQueueError::Repository(TrackRepositoryError::InvalidData))?;
        let position_ms = i64::try_from(save.position_ms)
            .map_err(|_| RestoreQueueError::Repository(TrackRepositoryError::InvalidData))?;

        let mut tx = pool
            .begin()
            .await
            .map_err(|e| RestoreQueueError::Repository(repository_error(e)))?;
        let current_revision = sqlx::query_scalar::<_, i64>(
            "SELECT revision FROM restore_queues WHERE user_id = $1 FOR UPDATE",
        )
        .bind(user)
        .fetch_optional(&mut *tx)
        .await
        .map_err(|e| RestoreQueueError::Repository(repository_error(e)))?
        .unwrap_or(0);
        if let Some(expected) = expected_revision
            && expected != current_revision
        {
            let _ = tx.rollback().await;
            return Err(RestoreQueueError::Conflict { current_revision });
        }

        let (revision, changed_at, username) = sqlx::query_as::<
            _,
            (i64, chrono::DateTime<chrono::Utc>, String),
        >(
            "INSERT INTO restore_queues (user_id, current_index, position_ms, revision, changed_by) \
             VALUES ($1, $2, $3, 1, $1) \
             ON CONFLICT (user_id) DO UPDATE SET current_index = EXCLUDED.current_index, \
                 position_ms = EXCLUDED.position_ms, changed_by = EXCLUDED.changed_by, \
                 changed_at = CURRENT_TIMESTAMP, revision = restore_queues.revision + 1 \
             RETURNING revision, changed_at, (SELECT username FROM users WHERE id = $1)",
        )
        .bind(user)
        .bind(current_index)
        .bind(position_ms)
        .fetch_one(&mut *tx)
        .await
        .map_err(|e| RestoreQueueError::Repository(repository_error(e)))?;

        sqlx::query("DELETE FROM restore_queue_entries WHERE queue_user_id = $1")
            .bind(user)
            .execute(&mut *tx)
            .await
            .map_err(|e| RestoreQueueError::Repository(repository_error(e)))?;

        if let Err(err) = insert_entries(&mut tx, user, &save.entries).await {
            if matches!(&err, sqlx::Error::Database(db) if db.is_foreign_key_violation()) {
                let _ = tx.rollback().await;
                let ids: Vec<Uuid> = save.entries.iter().map(|t| *t.as_uuid()).collect();
                if let Some(unknown) = sqlx::query_scalar::<_, Uuid>(
                    "SELECT c.id FROM unnest($1::uuid[]) AS c(id) \
                     WHERE NOT EXISTS (SELECT 1 FROM tracks WHERE tracks.id = c.id) LIMIT 1",
                )
                .bind(ids)
                .fetch_optional(pool)
                .await
                .map_err(|e| RestoreQueueError::Repository(repository_error(e)))?
                {
                    return Err(RestoreQueueValidationError::UnknownTrack {
                        track_id: TrackId::from_uuid(unknown),
                    }
                    .into());
                }
            }
            return Err(RestoreQueueError::Repository(repository_error(err)));
        }

        let rows = sqlx::query_as::<_, (Uuid, i32, Uuid)>(
            "SELECT entry_id, position, track_id FROM restore_queue_entries \
             WHERE queue_user_id = $1 ORDER BY position",
        )
        .bind(user)
        .fetch_all(&mut *tx)
        .await
        .map_err(|e| RestoreQueueError::Repository(repository_error(e)))?;
        let entries = rows
            .into_iter()
            .map(decode_entry)
            .collect::<Result<Vec<_>, _>>()
            .map_err(RestoreQueueError::Repository)?;
        tx.commit()
            .await
            .map_err(|e| RestoreQueueError::Repository(repository_error(e)))?;

        Ok(RestoreQueueSnapshot::new(
            user,
            user,
            username,
            save.current_index,
            save.position_ms,
            revision,
            changed_at,
            entries,
        ))
    }

    pub async fn clear(&self, user: Uuid) -> Result<bool, RestoreQueueError> {
        let rows = sqlx::query("DELETE FROM restore_queues WHERE user_id = $1")
            .bind(user)
            .execute(self.pool()?)
            .await
            .map_err(|e| RestoreQueueError::Repository(repository_error(e)))?
            .rows_affected();
        Ok(rows > 0)
    }
}

fn decode_entry(
    (eid, pos, tid): (Uuid, i32, Uuid),
) -> Result<RestoreQueueEntry, TrackRepositoryError> {
    let position = u32::try_from(pos).map_err(|_| TrackRepositoryError::InvalidData)?;
    Ok(RestoreQueueEntry::new(
        RestoreQueueEntryId::from_uuid(eid),
        position,
        TrackId::from_uuid(tid),
    ))
}

async fn insert_entries(
    conn: &mut PgConnection,
    user: Uuid,
    tracks: &[TrackId],
) -> Result<(), sqlx::Error> {
    if tracks.is_empty() {
        return Ok(());
    }
    let ids: Vec<Uuid> = tracks.iter().map(|t| *t.as_uuid()).collect();
    sqlx::query(
        "INSERT INTO restore_queue_entries (queue_user_id, position, track_id) \
         SELECT $1, c.ordinality::int - 1, c.track_id \
         FROM unnest($2::uuid[]) WITH ORDINALITY AS c(track_id, ordinality)",
    )
    .bind(user)
    .bind(ids)
    .execute(&mut *conn)
    .await?;
    Ok(())
}
