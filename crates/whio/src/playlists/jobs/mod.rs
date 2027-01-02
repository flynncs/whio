//! the playlist jobs this feature enqueues: queue, kinds and payloads.
//! the worker that runs them lives in `crate::playlists::jobs`.

//! Managed playlist jobs. A periodic job enqueues one refresh for each
//! playlist that is due; refreshes are coalesced per playlist, so a slow or
//! retrying refresh is never doubled.

use crate::platform::jobs::{self, JobArgs, PendingJob};
use serde::{Deserialize, Serialize};
use uuid::Uuid;

pub const PLAYLISTS_QUEUE: &str = "whio.jobs.playlists";

pub const SCHEDULE_DUE_KIND: &str = "whio.playlists.schedule_due.v1";

pub const REFRESH_EDITORIAL_KIND: &str = "whio.playlists.refresh_editorial.v1";

pub const REFRESH_PERSONALIZED_KIND: &str = "whio.playlists.refresh_personalized.v1";

pub const GENERATE_PROMPT_KIND: &str = "whio.playlists.generate_prompt.v1";

pub const RECOMPUTE_TASTE_PROFILE_KIND: &str = "whio.playlists.recompute_taste_profile.v1";

pub const SCHEDULE_DUE_CRON: &str = "*/5 * * * *";

pub const RECOMPUTE_TASTE_CRON: &str = "0 3 * * *";

pub const REFRESH_MAX_ATTEMPTS: i16 = 6;

pub(crate) const PRIORITY: i16 = 3;

pub(crate) const ALL_USERS_TASTE_OP_ID: Uuid = Uuid::nil();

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

/// Enqueues a refresh of one playlist, coalesced with any refresh of it
/// that has not finished.
pub async fn enqueue_refresh(
    pool: &sqlx::PgPool,
    playlist_id: Uuid,
) -> Result<jobs::Enqueued, jobs::JobsError> {
    jobs::enqueue_coalesced(pool, refresh_job(&RefreshEditorialV1 { playlist_id })).await
}

/// Enqueues a refresh of one playlist within an open transaction.
pub async fn enqueue_refresh_in_tx(
    tx: &mut sqlx::PgConnection,
    playlist_id: Uuid,
) -> Result<jobs::Enqueued, jobs::JobsError> {
    jobs::enqueue(tx, refresh_job(&RefreshEditorialV1 { playlist_id })).await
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

pub mod handler;

/// What the playlist jobs need: the editorial & personalized refreshers, the
/// taste service, and the pool they enqueue on.
pub struct PlaylistJobs {
    pub refresher: std::sync::Arc<crate::playlists::managed::EditorialRefresher>,
    pub personalized: std::sync::Arc<crate::playlists::curators::PersonalizedRefresher>,
    pub taste: std::sync::Arc<crate::playlists::taste::TasteProfileService>,
    pub pool: sqlx::PgPool,
}
