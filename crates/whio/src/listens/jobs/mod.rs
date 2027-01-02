//! the listen delivery jobs this feature enqueues: queue, kinds and payloads.
//! the worker that runs them lives in `crate::listens::jobs`.

use crate::listens::delivery::ListenIdentity;
use crate::platform::jobs::JobArgs;
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::time::Duration;
use uuid::Uuid;

pub const LISTEN_DELIVERY_QUEUE: &str = "whio.listening.delivery";

pub const LISTEN_DELIVERY_KIND: &str = "whio.listening.deliver.v1";

pub const LISTEN_DELIVERY_MAX_ATTEMPTS: i16 = 8;

pub const LISTEN_DELIVERY_PRIORITY: i16 = 2;

pub const LISTEN_DELIVERY_DEADLINE: Duration = Duration::from_secs(60);

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ListeningDeliveryV1 {
    pub operation_id: Uuid,
    pub delivery_id: Uuid,
}

impl ListeningDeliveryV1 {
    pub fn for_delivery(listen: &ListenIdentity, destination_id: Uuid, delivery_id: Uuid) -> Self {
        Self {
            operation_id: stable_operation_id(listen, destination_id),
            delivery_id,
        }
    }
}

impl JobArgs for ListeningDeliveryV1 {
    fn kind() -> &'static str {
        LISTEN_DELIVERY_KIND
    }
}

fn stable_operation_id(listen: &ListenIdentity, destination_id: Uuid) -> Uuid {
    let mut basis = String::new();

    for member in [
        listen.user_id.to_string(),
        listen.origin.clone(),
        listen.track_id.to_string(),
        listen.listen_at.timestamp_micros().to_string(),
        listen.session_key.clone(),
        destination_id.to_string(),
    ] {
        basis.push_str(&member);
        basis.push('\u{1f}');
    }

    let digest = Sha256::digest(basis.as_bytes());
    let mut bytes = [0u8; 16];

    bytes.copy_from_slice(&digest[..16]);

    Uuid::from_bytes(bytes)
}

pub mod handler;
