use std::sync::Arc;

use serde::{Deserialize, Serialize};
use uuid::Uuid;

use crate::acquisition::service::{AcquisitionError, AcquisitionService, Step};
use crate::platform::jobs::{JobArgs, JobContext, JobHandler, JobOutcome, RunnerBuilder};

pub const ACQUISITION_QUEUE: &str = "whio.acquisition";
pub const ACQUISITION_KIND: &str = "whio.acquisition.advance.v1";
pub const ACQUISITION_PRIORITY: i16 = 2;
pub const ACQUISITION_MAX_ATTEMPTS: i16 = 8;

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct AcquisitionAdvanceV1 {
    pub operation_id: Uuid,
    pub request_id: Uuid,
}

impl AcquisitionAdvanceV1 {
    pub fn for_request(request_id: Uuid) -> Self {
        Self {
            operation_id: request_id,
            request_id,
        }
    }
}

impl JobArgs for AcquisitionAdvanceV1 {
    fn kind() -> &'static str {
        ACQUISITION_KIND
    }
}

struct AcquisitionWorker;

#[async_trait::async_trait]
impl JobHandler for AcquisitionWorker {
    fn kind(&self) -> &'static str {
        ACQUISITION_KIND
    }

    async fn perform(&self, ctx: &JobContext) -> JobOutcome {
        let args: AcquisitionAdvanceV1 = match serde_json::from_value(ctx.job.args.clone()) {
            Ok(args) => args,
            Err(e) => return JobOutcome::Terminal(format!("acquisition payload invalid: {e}")),
        };
        let Some(service) = ctx.extract::<Arc<AcquisitionService>>() else {
            return JobOutcome::Terminal("the acquisition service is not registered".to_owned());
        };
        match service.advance(args.request_id).await {
            Ok(Step::Wait(duration)) => JobOutcome::Snooze(duration),
            Ok(Step::Done) => JobOutcome::Completed,
            Err(AcquisitionError::Unavailable) => {
                JobOutcome::Retry("an acquisition provider is unavailable".to_owned())
            }
            Err(AcquisitionError::Repository(error)) => {
                tracing::error!(%error, "acquisition storage failed");
                JobOutcome::Terminal("acquisition storage failed".to_owned())
            }
            Err(AcquisitionError::NotFound) => {
                JobOutcome::Cancel("the request no longer exists".to_owned())
            }
            Err(AcquisitionError::Failed) => {
                JobOutcome::Terminal("an acquisition provider rejected the request".to_owned())
            }
        }
    }
}

pub fn register(builder: RunnerBuilder) -> RunnerBuilder {
    builder.handler(AcquisitionWorker)
}
