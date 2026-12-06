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
        managed_playlists::{
            ManagedPlaylistKind, RefreshError, RefreshOutcome, refresh::is_editorial,
        },
        music_library::{
            domain::PlaylistId,
            playlists::{
                curators::is_personalized, templates::all_personalized_provisions_for_user,
            },
            taste::{TasteError, UserTasteProfile},
        },
    },
    platform::jobs::{self, PendingJob},
};

pub const PLAYLISTS_QUEUE: &str = "whio.jobs.playlists";
pub const SCHEDULE_DUE_KIND: &str = "whio.playlists.schedule_due.v1";
pub const REFRESH_EDITORIAL_KIND: &str = "whio.playlists.refresh_editorial.v1";
pub const REFRESH_PERSONALIZED_KIND: &str = "whio.playlists.refresh_personalized.v1";
pub const GENERATE_PROMPT_KIND: &str = "whio.playlists.generate_prompt.v1";
pub const RECOMPUTE_TASTE_PROFILE_KIND: &str = "whio.playlists.recompute_taste_profile.v1";
pub const SCHEDULE_DUE_CRON: &str = "*/5 * * * *";
pub const RECOMPUTE_TASTE_CRON: &str = "0 3 * * *";
pub const REFRESH_MAX_ATTEMPTS: i16 = 6;
const SCHEDULE_BATCH: u32 = 100;
const PRIORITY: i16 = 3;
const ALL_USERS_TASTE_OP_ID: Uuid = Uuid::nil();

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

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct RefreshPersonalizedV1 {
    pub playlist_id: Uuid,
}

impl JobArgs for RefreshPersonalizedV1 {
    fn kind() -> &'static str {
        REFRESH_PERSONALIZED_KIND
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct GeneratePromptV1 {
    pub playlist_id: Uuid,
}

impl JobArgs for GeneratePromptV1 {
    fn kind() -> &'static str {
        GENERATE_PROMPT_KIND
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct RecomputeTasteProfileV1 {
    #[serde(default)]
    pub user_id: Option<Uuid>,
}

impl JobArgs for RecomputeTasteProfileV1 {
    fn kind() -> &'static str {
        RECOMPUTE_TASTE_PROFILE_KIND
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

        for playlist in due {
            let id = *playlist.playlist_id.as_uuid();
            if is_editorial(playlist.kind) {
                enqueue_refresh(&state.pool, id).await.map_err(|error| {
                    tracing::warn!(%error, "a playlist refresh could not be enqueued");
                    JobError::retryable_msg("a playlist refresh could not be enqueued")
                })?;
            } else if playlist.kind == ManagedPlaylistKind::Prompt {
                enqueue_generate_prompt(&state.pool, id).await.map_err(|error| {
                    tracing::warn!(%error, "a prompt playlist generation could not be enqueued");
                    JobError::retryable_msg("a prompt playlist generation could not be enqueued")
                })?;
            } else if is_personalized(playlist.kind) {
                enqueue_personalized_refresh(&state.pool, id)
                    .await
                    .map_err(|error| {
                        tracing::warn!(%error, "a personalized playlist refresh could not be enqueued");
                        JobError::retryable_msg("a personalized playlist refresh could not be enqueued")
                    })?;
            }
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

/// Enqueues a personalized playlist refresh, coalesced per playlist.
pub async fn enqueue_personalized_refresh(
    pool: &sqlx::PgPool,
    playlist_id: Uuid,
) -> Result<jobs::Enqueued, jobs::JobsError> {
    jobs::enqueue_coalesced(
        pool,
        personalized_refresh_job(&RefreshPersonalizedV1 { playlist_id }),
    )
    .await
}

pub(crate) fn personalized_refresh_job(
    payload: &RefreshPersonalizedV1,
) -> PendingJob<'_, RefreshPersonalizedV1> {
    PendingJob {
        queue: PLAYLISTS_QUEUE,
        payload,
        priority: PRIORITY,
        max_attempts: REFRESH_MAX_ATTEMPTS,
        operation_id: payload.playlist_id,
        coalesce: true,
    }
}

/// Enqueues generation/refresh of a user prompt playlist, coalesced per playlist.
pub async fn enqueue_generate_prompt(
    pool: &sqlx::PgPool,
    playlist_id: Uuid,
) -> Result<jobs::Enqueued, jobs::JobsError> {
    jobs::enqueue_coalesced(pool, generate_prompt_job(&GeneratePromptV1 { playlist_id })).await
}

/// Enqueues generation/refresh of a user prompt playlist within an open transaction.
pub async fn enqueue_generate_prompt_in_tx(
    tx: &mut sqlx::PgConnection,
    playlist_id: Uuid,
) -> Result<jobs::Enqueued, jobs::JobsError> {
    jobs::enqueue(tx, generate_prompt_job(&GeneratePromptV1 { playlist_id })).await
}

pub(crate) fn generate_prompt_job(payload: &GeneratePromptV1) -> PendingJob<'_, GeneratePromptV1> {
    PendingJob {
        queue: PLAYLISTS_QUEUE,
        payload,
        priority: PRIORITY,
        max_attempts: REFRESH_MAX_ATTEMPTS,
        operation_id: payload.playlist_id,
        coalesce: true,
    }
}

/// Enqueues a taste profile recomputation (`None` recomputes all non-system users),
/// coalesced per target user.
pub async fn enqueue_taste_recompute(
    pool: &sqlx::PgPool,
    user_id: Option<Uuid>,
) -> Result<jobs::Enqueued, jobs::JobsError> {
    jobs::enqueue_coalesced(
        pool,
        taste_recompute_job(&RecomputeTasteProfileV1 { user_id }),
    )
    .await
}

pub(crate) fn taste_recompute_job(
    payload: &RecomputeTasteProfileV1,
) -> PendingJob<'_, RecomputeTasteProfileV1> {
    PendingJob {
        queue: PLAYLISTS_QUEUE,
        payload,
        priority: PRIORITY,
        max_attempts: 4,
        operation_id: payload.user_id.unwrap_or(ALL_USERS_TASTE_OP_ID),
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

async fn run_personalized_job(
    ctx: &JobContext,
    playlist_id_raw: Uuid,
    label: &'static str,
) -> Result<JobResult, JobError> {
    let state = state(ctx)?;
    let playlist_id = PlaylistId::from_uuid(playlist_id_raw);

    match state.personalized.refresh(&playlist_id).await {
        Ok(RefreshOutcome::Refreshed { tracks, status }) => {
            let latest = state
                .personalized
                .playlists()
                .list_runs(&playlist_id, 1)
                .await
                .ok()
                .and_then(|runs| runs.into_iter().next());
            tracing::info!(
                playlist_id = %playlist_id_raw,
                tracks,
                status = status.as_str(),
                llm_model = latest.as_ref().and_then(|r| r.llm_model.as_deref()),
                llm_tokens_in = latest.as_ref().and_then(|r| r.llm_tokens_in),
                llm_tokens_out = latest.as_ref().and_then(|r| r.llm_tokens_out),
                tool_calls_count = latest.as_ref().and_then(|r| r.tool_calls_count),
                summary = latest
                    .as_ref()
                    .and_then(|r| r.summary_json.as_ref())
                    .map(|v| v.to_string()),
                "{label} finished"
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
            tracing::warn!(%error, playlist_id = %playlist_id_raw, "{label} will retry");
            Err(JobError::retryable_msg(
                "the personalized playlist refresh failed and will retry",
            ))
        }
        Err(error) => {
            tracing::warn!(%error, playlist_id = %playlist_id_raw, "{label} failed");
            Err(JobError::terminal(
                "the personalized playlist refresh failed",
            ))
        }
    }
}

struct RefreshPersonalizedWorker;

#[async_trait::async_trait]
impl Worker for RefreshPersonalizedWorker {
    fn kind(&self) -> &'static str {
        REFRESH_PERSONALIZED_KIND
    }

    async fn perform(&self, ctx: &JobContext) -> Result<JobResult, JobError> {
        let args: RefreshPersonalizedV1 =
            serde_json::from_value(ctx.job.args.clone()).map_err(|error| {
                JobError::Terminal(format!(
                    "personalized playlist refresh payload is not applicable: {error}"
                ))
            })?;
        run_personalized_job(ctx, args.playlist_id, "personalized playlist refreshed").await
    }
}

struct GeneratePromptWorker;

#[async_trait::async_trait]
impl Worker for GeneratePromptWorker {
    fn kind(&self) -> &'static str {
        GENERATE_PROMPT_KIND
    }

    async fn perform(&self, ctx: &JobContext) -> Result<JobResult, JobError> {
        let args: GeneratePromptV1 =
            serde_json::from_value(ctx.job.args.clone()).map_err(|error| {
                JobError::Terminal(format!(
                    "prompt playlist generation payload is not applicable: {error}"
                ))
            })?;
        run_personalized_job(ctx, args.playlist_id, "prompt playlist generated").await
    }
}

async fn provision_personalized_for_profile(
    playlists: &crate::features::managed_playlists::ManagedPlaylistService,
    profile: &UserTasteProfile,
) {
    let provisions = match all_personalized_provisions_for_user(
        profile.user_id,
        Some(profile),
        profile.computed_at,
    ) {
        Ok(list) => list,
        Err(error) => {
            tracing::warn!(%error, user_id = %profile.user_id, "failed to build personalized playlist provisions");
            return;
        }
    };

    let daily_mix_count = provisions
        .iter()
        .filter(|p| p.kind == ManagedPlaylistKind::DailyMix)
        .count();

    for provision in provisions {
        if let Err(error) = playlists.provision(&provision).await {
            tracing::warn!(
                %error,
                user_id = %profile.user_id,
                template_key = provision.template_key.as_str(),
                "failed to provision personalized playlist"
            );
        }
    }

    if let Err(error) = playlists
        .disable_excess_daily_mixes(profile.user_id, daily_mix_count)
        .await
    {
        tracing::warn!(
            %error,
            user_id = %profile.user_id,
            daily_mix_count,
            "failed to disable excess daily mix playlists"
        );
    }
}

struct RecomputeTasteProfileWorker;

#[async_trait::async_trait]
impl Worker for RecomputeTasteProfileWorker {
    fn kind(&self) -> &'static str {
        RECOMPUTE_TASTE_PROFILE_KIND
    }

    async fn perform(&self, ctx: &JobContext) -> Result<JobResult, JobError> {
        let args: RecomputeTasteProfileV1 =
            serde_json::from_value(ctx.job.args.clone()).map_err(|error| {
                JobError::Terminal(format!(
                    "taste profile job payload is not applicable: {error}"
                ))
            })?;
        let state = state(ctx)?;

        match args.user_id {
            Some(user_id) => match state.taste.recompute_for_user(user_id).await {
                Ok(profile) => {
                    provision_personalized_for_profile(state.personalized.playlists(), &profile)
                        .await;
                    tracing::info!(
                        user_id = %profile.user_id,
                        short_tracks = profile.short_term.top_tracks.len(),
                        long_tracks = profile.long_term.top_tracks.len(),
                        "user taste profile recomputed"
                    );
                    Ok(JobResult::Completed)
                }
                Err(TasteError::UserNotFound(_)) => {
                    Ok(JobResult::Cancel("user no longer exists".to_owned()))
                }
                Err(error) => {
                    tracing::warn!(%error, %user_id, "taste profile recomputation will retry");
                    Err(JobError::retryable_msg(
                        "user taste profile recomputation failed and will retry",
                    ))
                }
            },
            None => match state.taste.recompute_all().await {
                Ok(profiles) => {
                    for profile in &profiles {
                        provision_personalized_for_profile(state.personalized.playlists(), profile)
                            .await;
                    }
                    tracing::info!(users = profiles.len(), "nightly taste profiles recomputed");
                    Ok(JobResult::Completed)
                }
                Err(error) => {
                    tracing::warn!(%error, "nightly taste profile recomputation will retry");
                    Err(JobError::retryable_msg(
                        "nightly taste profile recomputation failed and will retry",
                    ))
                }
            },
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

pub(crate) fn taste_schedule() -> PeriodicJob {
    PeriodicJob::builder(RECOMPUTE_TASTE_PROFILE_KIND, RECOMPUTE_TASTE_CRON)
        .queue(PLAYLISTS_QUEUE)
        .priority(PRIORITY)
        .max_attempts(3)
        .build(&RecomputeTasteProfileV1 { user_id: None })
        .expect("the taste recompute schedule is a valid cron job")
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
        .job_kind_descriptor_kind(
            REFRESH_PERSONALIZED_KIND,
            descriptor(REFRESH_PERSONALIZED_KIND),
        )
        .job_kind_descriptor_kind(GENERATE_PROMPT_KIND, descriptor(GENERATE_PROMPT_KIND))
        .job_kind_descriptor_kind(
            RECOMPUTE_TASTE_PROFILE_KIND,
            descriptor(RECOMPUTE_TASTE_PROFILE_KIND),
        )
        .register_worker(RetryableWorker::new(ScheduleDueWorker, retry_policy))
        .register_worker(RetryableWorker::new(RefreshEditorialWorker, retry_policy))
        .register_worker(RetryableWorker::new(
            RefreshPersonalizedWorker,
            retry_policy,
        ))
        .register_worker(RetryableWorker::new(GeneratePromptWorker, retry_policy))
        .register_worker(RetryableWorker::new(
            RecomputeTasteProfileWorker,
            retry_policy,
        ))
        .periodic(schedule())
        .periodic(taste_schedule())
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

    #[test]
    fn nightly_taste_schedule_runs_on_the_playlist_queue() {
        let job = taste_schedule();

        assert_eq!(job.queue, PLAYLISTS_QUEUE);
        assert_eq!(job.kind, RECOMPUTE_TASTE_PROFILE_KIND);
        let now = chrono::DateTime::from_timestamp(1_700_000_100, 0).unwrap();
        assert!(job.latest_fire_time(now, None).is_some());
    }

    #[test]
    fn taste_recompute_jobs_coalesce_per_user_or_all() {
        let uid = Uuid::now_v7();
        let single = RecomputeTasteProfileV1 { user_id: Some(uid) };
        let single_job = taste_recompute_job(&single);
        assert!(single_job.coalesce);
        assert_eq!(single_job.operation_id, uid);
        assert_eq!(
            serde_json::to_value(&single).unwrap(),
            serde_json::json!({"user_id": uid})
        );

        let all = RecomputeTasteProfileV1 { user_id: None };
        let all_job = taste_recompute_job(&all);
        assert!(all_job.coalesce);
        assert_eq!(all_job.operation_id, Uuid::nil());
    }

    #[test]
    fn personalized_refresh_jobs_coalesce_per_playlist() {
        let payload = RefreshPersonalizedV1 {
            playlist_id: Uuid::now_v7(),
        };
        let job = personalized_refresh_job(&payload);

        assert!(job.coalesce);
        assert_eq!(job.queue, PLAYLISTS_QUEUE);
        assert_eq!(job.operation_id, payload.playlist_id);
        assert_eq!(
            serde_json::to_value(&payload).unwrap(),
            serde_json::json!({"playlist_id": payload.playlist_id})
        );
    }

    #[test]
    fn prompt_generation_jobs_coalesce_per_playlist() {
        let payload = GeneratePromptV1 {
            playlist_id: Uuid::now_v7(),
        };
        let job = generate_prompt_job(&payload);

        assert!(job.coalesce);
        assert_eq!(job.queue, PLAYLISTS_QUEUE);
        assert_eq!(job.operation_id, payload.playlist_id);
        assert_eq!(
            serde_json::to_value(&payload).unwrap(),
            serde_json::json!({"playlist_id": payload.playlist_id})
        );
    }
}
