use std::sync::Arc;

use chrono::Utc;
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use sqlx::PgPool;
use uuid::Uuid;

use crate::library::{catalogue::LibraryService, domain::ArtistId};
use crate::metadata::{
    domain::MetadataEntityKind,
    service::{MetadataError, MetadataProfile, MetadataService, RefreshPhase, RefreshResult},
};
use crate::platform::jobs::{
    Enqueued, JobArgs, JobContext, JobHandler, JobOutcome, JobPhase, JobsError, PendingJob,
    RunnerBuilder,
};

pub const METADATA_REFRESH_QUEUE: &str = "whio.metadata.refresh";
pub const METADATA_REFRESH_KIND: &str = "whio.metadata.refresh.v1";
pub const METADATA_REFRESH_MAX_ATTEMPTS: i16 = 5;
pub const METADATA_REFRESH_PRIORITY: i16 = 2;

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct MetadataRefreshV1 {
    pub operation_id: Uuid,
    pub entity_kind: String,
    pub entity_id: Uuid,
    pub identity_revision: String,
    pub language: String,
    pub profile: String,
}

impl MetadataRefreshV1 {
    pub fn for_artist(
        entity_id: Uuid,
        identity_revision: &str,
        language: &str,
        profile: &str,
    ) -> Self {
        let entity_kind = MetadataEntityKind::Artist.as_str();
        let mut basis = String::new();
        for member in [
            entity_kind,
            &entity_id.to_string(),
            identity_revision,
            language,
            profile,
        ] {
            basis.push_str(member);
            basis.push('\u{1f}');
        }
        let digest = Sha256::digest(basis.as_bytes());
        let mut bytes = [0u8; 16];
        bytes.copy_from_slice(&digest[..16]);

        Self {
            operation_id: Uuid::from_bytes(bytes),
            entity_kind: entity_kind.to_owned(),
            entity_id,
            identity_revision: identity_revision.to_owned(),
            language: language.to_owned(),
            profile: profile.to_owned(),
        }
    }
}

impl JobArgs for MetadataRefreshV1 {
    fn kind() -> &'static str {
        METADATA_REFRESH_KIND
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ObservedPhase {
    pub job_id: i64,
    pub phase: RefreshPhase,
}

pub async fn request(pool: &PgPool, payload: &MetadataRefreshV1) -> Result<Enqueued, JobsError> {
    crate::platform::jobs::enqueue_coalesced(
        pool,
        PendingJob {
            queue: METADATA_REFRESH_QUEUE,
            payload,
            priority: METADATA_REFRESH_PRIORITY,
            max_attempts: METADATA_REFRESH_MAX_ATTEMPTS,
            operation_id: payload.operation_id,
            coalesce: true,
        },
    )
    .await
}

pub async fn phase(pool: &PgPool, operation_id: Uuid) -> Result<Option<ObservedPhase>, JobsError> {
    crate::platform::jobs::phase(
        pool,
        METADATA_REFRESH_QUEUE,
        METADATA_REFRESH_KIND,
        operation_id,
    )
    .await
    .map(|obs| {
        obs.map(|o| ObservedPhase {
            job_id: o.job_id,
            phase: match o.phase {
                JobPhase::Scheduled => RefreshPhase::Deferred,
                JobPhase::Available => RefreshPhase::Pending,
                JobPhase::Running => RefreshPhase::Running,
            },
        })
    })
}

struct MetadataRefreshWorker;

#[async_trait::async_trait]
impl JobHandler for MetadataRefreshWorker {
    fn kind(&self) -> &'static str {
        METADATA_REFRESH_KIND
    }

    async fn perform(&self, ctx: &JobContext) -> JobOutcome {
        let args: MetadataRefreshV1 = match serde_json::from_value(ctx.job.args.clone()) {
            Ok(args) => args,
            Err(e) => {
                return JobOutcome::Terminal(format!("metadata refresh payload invalid: {e}"));
            }
        };
        let Some(service) = ctx.extract::<Arc<MetadataService>>() else {
            return JobOutcome::Terminal(
                "the metadata refresh service is not registered".to_owned(),
            );
        };
        let Some(library) = ctx.extract::<Arc<LibraryService>>() else {
            return JobOutcome::Terminal("the library service is not registered".to_owned());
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
        if kind != MetadataEntityKind::Artist {
            return JobOutcome::Cancel("the metadata subject no longer exists".to_owned());
        }

        let subject = match library
            .enrichment_subject(&ArtistId::from_uuid(args.entity_id))
            .await
        {
            Ok(Some(subject)) => subject,
            Ok(None) => {
                return JobOutcome::Cancel("the metadata subject no longer exists".to_owned());
            }
            Err(crate::library::catalogue::CatalogueError::Repository(_)) => {
                return JobOutcome::Retry(MetadataError::Unavailable.to_string());
            }
            Err(_) => return JobOutcome::Terminal(MetadataError::InvalidData.to_string()),
        };

        match service
            .refresh(
                &subject,
                &profile,
                &args.language,
                ctx.job.created_at,
                Utc::now(),
            )
            .await
        {
            Ok(RefreshResult::Applied) => JobOutcome::Completed,
            Ok(RefreshResult::Deferred(retry_after)) => JobOutcome::Snooze(retry_after),
            Ok(RefreshResult::IdentityUnestablished) => {
                JobOutcome::Cancel("identity_unestablished".to_owned())
            }
            Err(e @ (MetadataError::Unavailable | MetadataError::ProviderUnavailable)) => {
                JobOutcome::Retry(e.to_string())
            }
            Err(e) => JobOutcome::Terminal(e.to_string()),
        }
    }
}

pub fn register(builder: RunnerBuilder) -> RunnerBuilder {
    builder.handler(MetadataRefreshWorker)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_payload_is_stable_and_changes_with_every_coalescing_member() {
        let entity_id = Uuid::now_v7();
        let base = MetadataRefreshV1::for_artist(entity_id, "revision", "en", "artist-display.v1");
        let same = MetadataRefreshV1::for_artist(entity_id, "revision", "en", "artist-display.v1");
        assert_eq!(base, same);

        for changed in [
            MetadataRefreshV1::for_artist(entity_id, "other", "en", "artist-display.v1"),
            MetadataRefreshV1::for_artist(entity_id, "revision", "fr", "artist-display.v1"),
            MetadataRefreshV1::for_artist(entity_id, "revision", "en", "artist-other.v1"),
            MetadataRefreshV1::for_artist(Uuid::now_v7(), "revision", "en", "artist-display.v1"),
        ] {
            assert_ne!(base.operation_id, changed.operation_id);
        }
    }
}
