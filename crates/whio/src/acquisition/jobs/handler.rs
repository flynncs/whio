use super::*;
use crate::acquisition::service::{AcquisitionError, AcquisitionService, Step};
use crate::platform::jobs::{JobContext, JobHandler, JobOutcome, RunnerBuilder};
use std::sync::Arc;

struct AcquisitionWorker;

#[async_trait::async_trait]
impl JobHandler for AcquisitionWorker {
    fn kind(&self) -> &'static str {
        ACQUISITION_KIND
    }

    async fn perform(&self, ctx: &JobContext) -> JobOutcome {
        let args: AcquisitionAdvanceV1 = match serde_json::from_value(ctx.job.args.clone()) {
            Ok(args) => args,
            Err(error) => {
                return JobOutcome::Terminal(format!(
                    "acquisition payload is not applicable: {error}"
                ));
            }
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
