use super::*;
use crate::listens::delivery::{
    DeliveryError, DeliveryOutcome, DeliveryService, RATE_LIMIT_RETRY_AFTER, SNOOZE_DEADLINE,
};
use crate::platform::jobs::{JobContext, JobHandler, JobOutcome, RunnerBuilder};
use std::sync::Arc;
use std::time::Duration;

struct ListeningDeliveryWorker;

#[async_trait::async_trait]
impl JobHandler for ListeningDeliveryWorker {
    fn kind(&self) -> &'static str {
        LISTEN_DELIVERY_KIND
    }

    async fn perform(&self, ctx: &JobContext) -> JobOutcome {
        let args: ListeningDeliveryV1 = match serde_json::from_value(ctx.job.args.clone()) {
            Ok(args) => args,
            Err(error) => {
                return JobOutcome::Terminal(format!(
                    "listen delivery payload is not applicable: {error}"
                ));
            }
        };
        let Some(service) = ctx.extract::<Arc<DeliveryService>>() else {
            return JobOutcome::Terminal(
                "the listen delivery service is not registered".to_owned(),
            );
        };

        match service.deliver(args.delivery_id).await {
            Ok(DeliveryOutcome::Delivered)
            | Ok(DeliveryOutcome::Ignored)
            | Ok(DeliveryOutcome::Rejected)
            | Ok(DeliveryOutcome::AlreadyTerminal) => JobOutcome::Completed,
            Ok(DeliveryOutcome::Retryable) => {
                JobOutcome::Retry("the listen provider did not answer".to_owned())
            }
            Err(DeliveryError::RateLimited { retry_after }) => {
                let delay = retry_after.unwrap_or(RATE_LIMIT_RETRY_AFTER);
                let Ok(window) = chrono::Duration::from_std(SNOOZE_DEADLINE) else {
                    return JobOutcome::Terminal("invalid snooze deadline".to_owned());
                };
                let deadline = ctx.job.created_at + window;
                let remaining = deadline
                    .signed_duration_since(chrono::Utc::now())
                    .to_std()
                    .unwrap_or_default();

                JobOutcome::Snooze(delay.min(remaining).max(Duration::from_secs(1)))
            }
            Err(DeliveryError::ProviderUnavailable) => {
                JobOutcome::Retry("the listen provider is unavailable".to_owned())
            }
            Err(DeliveryError::Repository(error)) => JobOutcome::Retry(error.to_string()),
            Err(DeliveryError::Disabled) => {
                JobOutcome::Cancel("the destination is disabled".to_owned())
            }
            Err(DeliveryError::CredentialMissing) => {
                JobOutcome::Cancel("the credential store is not configured".to_owned())
            }
            Err(DeliveryError::CredentialRejected) => {
                JobOutcome::Terminal("the destination rejected the credential".to_owned())
            }
            Err(DeliveryError::InvalidData) => {
                JobOutcome::Terminal("the accepted listen cannot be delivered".to_owned())
            }
            Err(DeliveryError::Unavailable) => {
                JobOutcome::Terminal("listen delivery is not configured".to_owned())
            }
        }
    }
}

pub fn register(builder: RunnerBuilder) -> RunnerBuilder {
    builder.handler(ListeningDeliveryWorker)
}
