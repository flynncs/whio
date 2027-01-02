pub use storage::TrackRepositoryError;
pub use storage::postgres::PostgresTrackRepository;

pub mod artwork;
pub mod availability;
pub mod catalogue;
pub mod domain;
#[expect(clippy::module_inception)]
pub mod library;
pub mod library_state;
pub mod maintenance;
pub mod sources;
pub mod storage;

pub use storage::maintenance;

#[cfg(any(test, feature = "test-support"))]
pub mod test_support {
    pub use super::storage::{
        ReconcileReport, SourceFileFacts, TrackRepositoryError, postgres::PostgresTrackRepository,
    };
}
