//! the acquisition jobs this feature enqueues: queue, kinds and payloads.
//! the worker that runs them lives in `crate::acquisition::jobs`.

use crate::platform::jobs::JobArgs;
use serde::{Deserialize, Serialize};
use uuid::Uuid;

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

pub mod handler;
