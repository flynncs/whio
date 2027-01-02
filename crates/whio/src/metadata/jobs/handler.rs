use super::*;
use crate::metadata::{
    domain::MetadataEntityKind,
    refresh::{RefreshReport, RefreshRequest},
    service::{MetadataError, MetadataProfile, MetadataService, SubjectSource},
};
use crate::platform::jobs::{JobContext, JobHandler, JobOutcome, RunnerBuilder};
use chrono::Utc;
use std::sync::Arc;

struct MetadataRefreshWorker;

#[async_trait::async_trait]
impl JobHandler for MetadataRefreshWorker {
    fn kind(&self) -> &'static str {
        METADATA_REFRESH_KIND
    }

    async fn perform(&self, ctx: &JobContext) -> JobOutcome {
        let args: MetadataRefreshV1 = match serde_json::from_value(ctx.job.args.clone()) {
            Ok(args) => args,
            Err(error) => {
                return JobOutcome::Terminal(format!(
                    "metadata refresh payload is not applicable: {error}"
                ));
            }
        };
        let Some(service) = ctx.extract::<Arc<MetadataService>>() else {
            return JobOutcome::Terminal(
                "the metadata refresh service is not registered".to_owned(),
            );
        };
        let Some(subjects) = ctx.extract::<Arc<dyn SubjectSource>>() else {
            return JobOutcome::Terminal(
                "the metadata subject source is not registered".to_owned(),
            );
        };
        let Some(kind) = MetadataEntityKind::parse(&args.entity_kind) else {
            return JobOutcome::Terminal(format!(
                "unknown metadata entity kind `{}`",
                args.entity_kind
            ));
        };
        let Some(profile) = MetadataProfile::parse(&args.profile) else {
            return JobOutcome::Terminal(format!("unknown metadata profile `{}`", args.profile));
        };

        let subject = match subjects.enrichment_subject(kind, args.entity_id).await {
            Ok(subject) => subject,
            Err(error) => return job_error(&error),
        };

        let Some(subject) = subject else {
            return JobOutcome::Cancel("the metadata subject no longer exists".to_owned());
        };

        let request = RefreshRequest {
            subject,
            profile,
            language: args.language,
            requested_at: ctx.job.created_at,
            now: Utc::now(),
        };

        match service.refresh(&request).await {
            Ok(RefreshReport::Applied { .. }) => JobOutcome::Completed,
            Ok(RefreshReport::Deferred { retry_after, .. }) => JobOutcome::Snooze(retry_after),
            Ok(RefreshReport::IdentityUnestablished) => {
                JobOutcome::Cancel("identity_unestablished".to_owned())
            }
            Err(error) => job_error(&error),
        }
    }
}

fn job_error(error: &MetadataError) -> JobOutcome {
    match error {
        MetadataError::Unavailable | MetadataError::ProviderUnavailable => {
            JobOutcome::Retry(error.to_string())
        }
        MetadataError::Disabled | MetadataError::InvalidData | MetadataError::DisabledSource => {
            JobOutcome::Terminal(error.to_string())
        }
    }
}

pub fn register(builder: RunnerBuilder) -> RunnerBuilder {
    builder.handler(MetadataRefreshWorker)
}
