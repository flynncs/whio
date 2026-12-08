use super::retry::{RetryPolicy, RetryableWorker};
use crate::features::metadata::jobs::*;
use crate::features::metadata::{
    domain::MetadataEntityKind,
    refresh::{RefreshReport, RefreshRequest},
    service::{MetadataError, MetadataProfile, MetadataService, SubjectSource},
};
use awa::{
    ClientBuilder, JobContext, JobError, JobKindDescriptor, JobResult, QueueDescriptor, Worker,
};
use chrono::Utc;
use std::sync::Arc;

struct MetadataRefreshWorker;

#[async_trait::async_trait]
impl Worker for MetadataRefreshWorker {
    fn kind(&self) -> &'static str {
        METADATA_REFRESH_KIND
    }

    async fn perform(&self, ctx: &JobContext) -> Result<JobResult, JobError> {
        let args: MetadataRefreshV1 =
            serde_json::from_value(ctx.job.args.clone()).map_err(|error| {
                JobError::Terminal(format!(
                    "metadata refresh payload is not applicable: {error}"
                ))
            })?;
        let service = ctx
            .extract::<Arc<MetadataService>>()
            .ok_or_else(|| JobError::terminal("the metadata refresh service is not registered"))?;
        let subjects = ctx
            .extract::<Arc<dyn SubjectSource>>()
            .ok_or_else(|| JobError::terminal("the metadata subject source is not registered"))?;
        let kind = MetadataEntityKind::parse(&args.entity_kind).ok_or_else(|| {
            JobError::terminal(format!(
                "unknown metadata entity kind `{}`",
                args.entity_kind
            ))
        })?;
        let profile = MetadataProfile::parse(&args.profile).ok_or_else(|| {
            JobError::terminal(format!("unknown metadata profile `{}`", args.profile))
        })?;

        let subject = subjects
            .enrichment_subject(kind, args.entity_id)
            .await
            .map_err(|error| job_error(&error))?;

        let Some(subject) = subject else {
            return Ok(JobResult::Cancel(
                "the metadata subject no longer exists".to_owned(),
            ));
        };

        let request = RefreshRequest {
            subject,
            profile,
            language: args.language,
            requested_at: ctx.job.created_at,
            now: Utc::now(),
        };

        match service.refresh(&request).await {
            Ok(RefreshReport::Applied { .. }) => Ok(JobResult::Completed),
            Ok(RefreshReport::Deferred { retry_after, .. }) => Ok(JobResult::Snooze(retry_after)),
            Ok(RefreshReport::IdentityUnestablished) => {
                Ok(JobResult::Cancel("identity_unestablished".to_owned()))
            }
            Err(error) => Err(job_error(&error)),
        }
    }
}

fn job_error(error: &MetadataError) -> JobError {
    match error {
        MetadataError::Unavailable | MetadataError::ProviderUnavailable => {
            JobError::retryable_msg(error)
        }
        MetadataError::Disabled | MetadataError::InvalidData | MetadataError::DisabledSource => {
            JobError::terminal(error.to_string())
        }
    }
}

pub(crate) fn register(builder: ClientBuilder, retry_policy: RetryPolicy) -> ClientBuilder {
    builder
        .queue_descriptor(
            METADATA_REFRESH_QUEUE,
            QueueDescriptor {
                display_name: Some(METADATA_REFRESH_QUEUE.to_owned()),
                owner: Some("whio-core".to_owned()),
                tags: vec!["metadata".to_owned()],
                ..QueueDescriptor::default()
            },
        )
        .job_kind_descriptor_kind(
            METADATA_REFRESH_KIND,
            JobKindDescriptor {
                display_name: Some(METADATA_REFRESH_KIND.to_owned()),
                owner: Some("whio-core".to_owned()),
                tags: vec!["metadata".to_owned()],
                ..JobKindDescriptor::default()
            },
        )
        .register_worker(RetryableWorker::new(MetadataRefreshWorker, retry_policy))
}
