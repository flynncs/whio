//! the restore queue: each user's saved play queue, so a client can pick up
//! where another left off.

pub(crate) mod api;
pub mod domain;
mod postgres;
mod service;
mod store;

pub use domain::{
    RestoreQueueEntry, RestoreQueueEntryId, RestoreQueueSnapshot, RestoreQueueValidationError,
    RestoreQueueWrite, RestoreQueueWriteOutcome,
};
pub use postgres::PostgresQueueStore;
pub use service::{RestoreQueueError, RestoreQueueSave, RestoreQueueService};
pub use store::RestoreQueueStore;

pub const MAX_RESTORE_QUEUE_ENTRIES: usize = 1000;

#[cfg(all(test, feature = "postgres-integration"))]
#[path = "postgres_tests.rs"]
mod postgres_tests;
