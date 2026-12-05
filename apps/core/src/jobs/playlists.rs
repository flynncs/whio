//! Managed playlist jobs. A periodic job enqueues one refresh for each
//! playlist that is due; refreshes are coalesced per playlist, so a slow or
//! retrying refresh is never doubled.

use std::sync::Arc;

use awa::{
    ClientBuilder, JobArgs, JobContext, JobError, JobKindDescriptor, JobResult, PeriodicJob,
    QueueDescriptor, Worker,
};
use serde::{Deserialize, Serialize};
use uuid::Uuid;

use super::retry::{RetryPolicy, RetryableWorker};
use crate::{
    app::playlists::PlaylistJobs,
    features::{
        managed_playlists::{RefreshError, RefreshOutcome, refresh::is_editorial},
        music_library::domain::PlaylistId,
    },
    platform::jobs::{self, PendingJob},
};

pub const PLAYLISTS_QUEUE: &str = "whio.jobs.playlists";
pub const SCHEDULE_DUE_KIND: &str = "whio.playlists.schedule_due.v1";
pub const REFRESH_EDITORIAL_KIND: &str = "whio.playlists.refresh_editorial.v1";
pub const SCHEDULE_DUE_CRON: &str = "*/5 * * * *";
pub const REFRESH_MAX_ATTEMPTS: i16 = 6;
const SCHEDULE_BATCH: u32 = 100;
const PRIORITY: i16 = 3;

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ScheduleDueV1 {}

impl JobArgs for ScheduleDueV1 {
    fn kind() -> &'static str {
        SCHEDULE_DUE_KIND
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct RefreshEditorialV1 {
    pub playlist_id: Uuid,
}

impl JobArgs for RefreshEditorialV1 {
    fn kind() -> &'static str {
        REFRESH_EDITORIAL_KIND
    }
}

fn state(ctx: &JobContext) -> Result<Arc<PlaylistJobs>, JobError> {
    ctx.extract::<Arc<PlaylistJobs>>()
        .ok_or_else(|| JobError::terminal("the playlist jobs are not registered"))
}

struct ScheduleDueWorker;

#[async_trait::async_trait]
impl Worker for ScheduleDueWorker {
    fn kind(&self) -> &'static str {
        SCHEDULE_DUE_KIND
    }

    async fn perform(&self, ctx: &JobContext) -> Result<JobResult, JobError> {
        let state = state(ctx)?;
        let due = state
            .refresher
            .playlists()
            .list_due(SCHEDULE_BATCH)
            .await
            .map_err(|error| {
                tracing::warn!(%error, "due playlists could not be listed");
                JobError::retryable_msg("due playlists could not be listed")
            })?;

        for playlist in due
            .into_iter()
            .filter(|playlist| is_editorial(playlist.kind))
        {
            let id = *playlist.playlist_id.as_uuid();
            enqueue_refresh(&state.pool, id).await.map_err(|error| {
                tracing::warn!(%error, "a playlist refresh could not be enqueued");
                JobError::retryable_msg("a playlist refresh could not be enqueued")
            })?;
        }

        Ok(JobResult::Completed)
    }
}

/// Enqueues a refresh of one playlist, coalesced with any refresh of it
/// that has not finished.
pub async fn enqueue_refresh(
    pool: &sqlx::PgPool,
    playlist_id: Uuid,
) -> Result<jobs::Enqueued, jobs::JobsError> {
    jobs::enqueue_coalesced(pool, refresh_job(&RefreshEditorialV1 { playlist_id })).await
}

/// A coalesced refresh job for one playlist.
pub(crate) fn refresh_job(payload: &RefreshEditorialV1) -> PendingJob<'_, RefreshEditorialV1> {
    PendingJob {
        queue: PLAYLISTS_QUEUE,
        payload,
        priority: PRIORITY,
        max_attempts: REFRESH_MAX_ATTEMPTS,
        operation_id: payload.playlist_id,
        coalesce: true,
    }
}

struct RefreshEditorialWorker;

#[async_trait::async_trait]
impl Worker for RefreshEditorialWorker {
    fn kind(&self) -> &'static str {
        REFRESH_EDITORIAL_KIND
    }

    async fn perform(&self, ctx: &JobContext) -> Result<JobResult, JobError> {
        let args: RefreshEditorialV1 =
            serde_json::from_value(ctx.job.args.clone()).map_err(|error| {
                JobError::Terminal(format!(
                    "playlist refresh payload is not applicable: {error}"
                ))
            })?;
        let state = state(ctx)?;
        let playlist_id = PlaylistId::from_uuid(args.playlist_id);

        match state.refresher.refresh(&playlist_id).await {
            Ok(RefreshOutcome::Refreshed { tracks, status }) => {
                tracing::info!(
                    playlist_id = %args.playlist_id,
                    tracks,
                    status = status.as_str(),
                    "managed playlist refreshed"
                );
                Ok(JobResult::Completed)
            }
            Ok(RefreshOutcome::Skipped(reason)) => {
                Ok(JobResult::Cancel(format!("refresh skipped: {reason:?}")))
            }
            Err(RefreshError::NotFound) => Ok(JobResult::Cancel(
                "the playlist no longer exists".to_owned(),
            )),
            Err(error) if error.is_retryable() => {
                tracing::warn!(%error, playlist_id = %args.playlist_id, "playlist refresh will retry");
                Err(JobError::retryable_msg(
                    "the playlist refresh failed and will retry",
                ))
            }
            Err(error) => {
                tracing::warn!(%error, playlist_id = %args.playlist_id, "playlist refresh failed");
                Err(JobError::terminal("the playlist refresh failed"))
            }
        }
    }
}

pub(crate) fn schedule() -> PeriodicJob {
    PeriodicJob::builder(SCHEDULE_DUE_KIND, SCHEDULE_DUE_CRON)
        .queue(PLAYLISTS_QUEUE)
        .priority(PRIORITY)
        .max_attempts(3)
        .build(&ScheduleDueV1 {})
        .expect("the playlist schedule is a valid cron job")
}

pub(crate) fn register(builder: ClientBuilder, retry_policy: RetryPolicy) -> ClientBuilder {
    let descriptor = |kind: &str| JobKindDescriptor {
        display_name: Some(kind.to_owned()),
        owner: Some("whio-core".to_owned()),
        tags: vec!["playlists".to_owned()],
        ..JobKindDescriptor::default()
    };
    builder
        .queue_descriptor(
            PLAYLISTS_QUEUE,
            QueueDescriptor {
                display_name: Some(PLAYLISTS_QUEUE.to_owned()),
                owner: Some("whio-core".to_owned()),
                tags: vec!["playlists".to_owned()],
                ..QueueDescriptor::default()
            },
        )
        .job_kind_descriptor_kind(SCHEDULE_DUE_KIND, descriptor(SCHEDULE_DUE_KIND))
        .job_kind_descriptor_kind(REFRESH_EDITORIAL_KIND, descriptor(REFRESH_EDITORIAL_KIND))
        .register_worker(RetryableWorker::new(ScheduleDueWorker, retry_policy))
        .register_worker(RetryableWorker::new(RefreshEditorialWorker, retry_policy))
        .periodic(schedule())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_schedule_runs_every_five_minutes_on_the_playlist_queue() {
        let job = schedule();

        assert_eq!(job.queue, PLAYLISTS_QUEUE);
        assert_eq!(job.kind, SCHEDULE_DUE_KIND);
        let now = chrono::DateTime::from_timestamp(1_700_000_100, 0).unwrap();
        assert!(job.latest_fire_time(now, None).is_some());
    }

    #[test]
    fn refresh_jobs_coalesce_per_playlist() {
        let payload = RefreshEditorialV1 {
            playlist_id: Uuid::now_v7(),
        };
        let job = refresh_job(&payload);

        assert!(job.coalesce);
        assert_eq!(job.queue, PLAYLISTS_QUEUE);
        assert_eq!(job.operation_id, payload.playlist_id);
        assert_eq!(
            serde_json::to_value(&payload).unwrap(),
            serde_json::json!({"playlist_id": payload.playlist_id})
        );
    }
}
