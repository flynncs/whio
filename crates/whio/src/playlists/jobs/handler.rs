//! Managed playlist jobs. A periodic job enqueues one refresh for each
//! playlist that is due; refreshes are coalesced per playlist, so a slow or
//! retrying refresh is never doubled.

use super::*;
use crate::library::domain::PlaylistId;
use crate::platform::jobs::{
    JobContext, JobHandler, JobOutcome, PeriodicCadence, PeriodicTask, RunnerBuilder,
};
use crate::playlists::{
    curators::is_personalized,
    managed::{ManagedPlaylistKind, RefreshError, RefreshOutcome, refresh::is_editorial},
    taste::{TasteError, UserTasteProfile},
    templates::all_personalized_provisions_for_user,
};
use std::sync::Arc;
use uuid::Uuid;

/// Enqueue at most one due playlist per 5-minute tick so daily and weekly
/// refreshes aligned to midnight stagger smoothly across the hour instead of
/// bursting YouTube Music all at once.
const SCHEDULE_BATCH: u32 = 1;

fn state(ctx: &JobContext) -> Result<Arc<PlaylistJobs>, JobOutcome> {
    ctx.extract::<Arc<PlaylistJobs>>()
        .ok_or_else(|| JobOutcome::Terminal("the playlist jobs are not registered".to_owned()))
}

struct ScheduleDueWorker;

#[async_trait::async_trait]
impl JobHandler for ScheduleDueWorker {
    fn kind(&self) -> &'static str {
        SCHEDULE_DUE_KIND
    }

    async fn perform(&self, ctx: &JobContext) -> JobOutcome {
        let state = match state(ctx) {
            Ok(state) => state,
            Err(outcome) => return outcome,
        };
        let due = match state.refresher.playlists().list_due(SCHEDULE_BATCH).await {
            Ok(due) => due,
            Err(error) => {
                tracing::warn!(%error, "due playlists could not be listed");
                return JobOutcome::Retry("due playlists could not be listed".to_owned());
            }
        };

        for playlist in due {
            let id = *playlist.playlist_id.as_uuid();
            let res = if is_editorial(playlist.kind) {
                enqueue_refresh(&state.pool, id).await
            } else if playlist.kind == ManagedPlaylistKind::Prompt {
                enqueue_generate_prompt(&state.pool, id).await
            } else if is_personalized(playlist.kind) {
                enqueue_personalized_refresh(&state.pool, id).await
            } else {
                continue;
            };
            if let Err(error) = res {
                tracing::warn!(%error, playlist_id = %id, "a playlist refresh could not be enqueued");
                return JobOutcome::Retry("a playlist refresh could not be enqueued".to_owned());
            }
        }

        JobOutcome::Completed
    }
}

struct RefreshEditorialWorker;

#[async_trait::async_trait]
impl JobHandler for RefreshEditorialWorker {
    fn kind(&self) -> &'static str {
        REFRESH_EDITORIAL_KIND
    }

    async fn perform(&self, ctx: &JobContext) -> JobOutcome {
        let args: RefreshEditorialV1 = match serde_json::from_value(ctx.job.args.clone()) {
            Ok(args) => args,
            Err(error) => {
                return JobOutcome::Terminal(format!(
                    "playlist refresh payload is not applicable: {error}"
                ));
            }
        };
        let state = match state(ctx) {
            Ok(state) => state,
            Err(outcome) => return outcome,
        };
        let playlist_id = PlaylistId::from_uuid(args.playlist_id);

        match state.refresher.refresh(&playlist_id).await {
            Ok(RefreshOutcome::Refreshed { tracks, status }) => {
                tracing::info!(
                    playlist_id = %args.playlist_id,
                    tracks,
                    status = status.as_str(),
                    "managed playlist refreshed"
                );
                JobOutcome::Completed
            }
            Ok(RefreshOutcome::Skipped(reason)) => {
                JobOutcome::Cancel(format!("refresh skipped: {reason:?}"))
            }
            Err(RefreshError::NotFound) => {
                JobOutcome::Cancel("the playlist no longer exists".to_owned())
            }
            Err(error) if error.is_retryable() => {
                tracing::warn!(%error, playlist_id = %args.playlist_id, "playlist refresh will retry");
                JobOutcome::Retry("the playlist refresh failed and will retry".to_owned())
            }
            Err(error) => {
                tracing::warn!(%error, playlist_id = %args.playlist_id, "playlist refresh failed");
                JobOutcome::Terminal("the playlist refresh failed".to_owned())
            }
        }
    }
}

async fn run_personalized_job(
    ctx: &JobContext,
    playlist_id_raw: Uuid,
    label: &'static str,
) -> JobOutcome {
    let state = match state(ctx) {
        Ok(state) => state,
        Err(outcome) => return outcome,
    };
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
            JobOutcome::Completed
        }
        Ok(RefreshOutcome::Skipped(reason)) => {
            JobOutcome::Cancel(format!("refresh skipped: {reason:?}"))
        }
        Err(RefreshError::NotFound) => {
            JobOutcome::Cancel("the playlist no longer exists".to_owned())
        }
        Err(error) if error.is_retryable() => {
            tracing::warn!(%error, playlist_id = %playlist_id_raw, "{label} will retry");
            JobOutcome::Retry("the personalized playlist refresh failed and will retry".to_owned())
        }
        Err(error) => {
            tracing::warn!(%error, playlist_id = %playlist_id_raw, "{label} failed");
            JobOutcome::Terminal("the personalized playlist refresh failed".to_owned())
        }
    }
}

struct RefreshPersonalizedWorker;

#[async_trait::async_trait]
impl JobHandler for RefreshPersonalizedWorker {
    fn kind(&self) -> &'static str {
        REFRESH_PERSONALIZED_KIND
    }

    async fn perform(&self, ctx: &JobContext) -> JobOutcome {
        let args: RefreshPersonalizedV1 = match serde_json::from_value(ctx.job.args.clone()) {
            Ok(args) => args,
            Err(error) => {
                return JobOutcome::Terminal(format!(
                    "personalized playlist refresh payload is not applicable: {error}"
                ));
            }
        };
        run_personalized_job(ctx, args.playlist_id, "personalized playlist refreshed").await
    }
}

struct GeneratePromptWorker;

#[async_trait::async_trait]
impl JobHandler for GeneratePromptWorker {
    fn kind(&self) -> &'static str {
        GENERATE_PROMPT_KIND
    }

    async fn perform(&self, ctx: &JobContext) -> JobOutcome {
        let args: GeneratePromptV1 = match serde_json::from_value(ctx.job.args.clone()) {
            Ok(args) => args,
            Err(error) => {
                return JobOutcome::Terminal(format!(
                    "prompt playlist generation payload is not applicable: {error}"
                ));
            }
        };
        run_personalized_job(ctx, args.playlist_id, "prompt playlist generated").await
    }
}

async fn provision_personalized_for_profile(
    playlists: &crate::playlists::managed::ManagedPlaylistService,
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
impl JobHandler for RecomputeTasteProfileWorker {
    fn kind(&self) -> &'static str {
        RECOMPUTE_TASTE_PROFILE_KIND
    }

    async fn perform(&self, ctx: &JobContext) -> JobOutcome {
        let args: RecomputeTasteProfileV1 = match serde_json::from_value(ctx.job.args.clone()) {
            Ok(args) => args,
            Err(error) => {
                return JobOutcome::Terminal(format!(
                    "taste profile job payload is not applicable: {error}"
                ));
            }
        };
        let state = match state(ctx) {
            Ok(state) => state,
            Err(outcome) => return outcome,
        };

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
                    JobOutcome::Completed
                }
                Err(TasteError::UserNotFound(_)) => {
                    JobOutcome::Cancel("user no longer exists".to_owned())
                }
                Err(error) => {
                    tracing::warn!(%error, %user_id, "taste profile recomputation will retry");
                    JobOutcome::Retry(
                        "user taste profile recomputation failed and will retry".to_owned(),
                    )
                }
            },
            None => match state.taste.recompute_all().await {
                Ok(profiles) => {
                    for profile in &profiles {
                        provision_personalized_for_profile(state.personalized.playlists(), profile)
                            .await;
                    }
                    tracing::info!(users = profiles.len(), "nightly taste profiles recomputed");
                    JobOutcome::Completed
                }
                Err(error) => {
                    tracing::warn!(%error, "nightly taste profile recomputation will retry");
                    JobOutcome::Retry(
                        "nightly taste profile recomputation failed and will retry".to_owned(),
                    )
                }
            },
        }
    }
}

pub(crate) fn schedule() -> PeriodicTask {
    PeriodicTask {
        name: "schedule_due",
        queue: PLAYLISTS_QUEUE,
        kind: SCHEDULE_DUE_KIND,
        args: serde_json::json!({}),
        priority: PRIORITY,
        max_attempts: 3,
        cadence: PeriodicCadence::EverySeconds(300),
    }
}

pub(crate) fn taste_schedule() -> PeriodicTask {
    PeriodicTask {
        name: "recompute_taste",
        queue: PLAYLISTS_QUEUE,
        kind: RECOMPUTE_TASTE_PROFILE_KIND,
        args: serde_json::json!({ "user_id": null }),
        priority: PRIORITY,
        max_attempts: 3,
        cadence: PeriodicCadence::DailyUtc { hour: 3, minute: 0 },
    }
}

pub fn register(builder: RunnerBuilder) -> RunnerBuilder {
    builder
        .handler(ScheduleDueWorker)
        .handler(RefreshEditorialWorker)
        .handler(RefreshPersonalizedWorker)
        .handler(GeneratePromptWorker)
        .handler(RecomputeTasteProfileWorker)
        .periodic(schedule())
        .periodic(taste_schedule())
}

#[cfg(test)]
mod tests {
    use super::*;
    use uuid::Uuid;

    #[test]
    fn the_schedule_runs_every_five_minutes_on_the_playlist_queue() {
        let job = schedule();
        assert_eq!(job.queue, PLAYLISTS_QUEUE);
        assert_eq!(job.kind, SCHEDULE_DUE_KIND);
        let now = chrono::DateTime::from_timestamp(1_700_000_100, 0).unwrap();
        assert!(job.slot_key(now).is_some());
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
        let at_3am = chrono::DateTime::parse_from_rfc3339("2026-01-01T03:00:30Z")
            .unwrap()
            .to_utc();
        assert!(job.slot_key(at_3am).is_some());
    }

    #[test]
    fn taste_recompute_jobs_coalesce_per_user_or_all() {
        let uid = Uuid::now_v7();
        let single = RecomputeTasteProfileV1 { user_id: Some(uid) };
        let single_job = taste_recompute_job(&single);
        assert!(single_job.coalesce);
        assert_eq!(single_job.operation_id, uid);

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
    }
}
