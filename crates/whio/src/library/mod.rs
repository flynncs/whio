pub use storage::contracts::EnrichmentGuard;
pub use storage::contracts::TrackRepositoryError;
pub use storage::postgres::PostgresTrackRepository;
pub mod availability;

pub mod domain;
pub mod storage;
#[cfg(any(test, feature = "test-support"))]
pub mod test_support {
    pub use super::storage::contracts::{
        CatalogueWrite, DuplicateReport, LibraryRead, LibraryStore, PlaylistCovers, Retention,
        SourceFileFacts, SourceLookup, StateStore, TrackRepositoryError,
    };
    #[cfg(feature = "test-support")]
    pub use super::storage::postgres::{PostgresLibraryStore, PostgresTrackRepository};
}

pub mod artwork;
pub mod catalogue;
#[expect(clippy::module_inception)]
pub mod library;
pub mod library_state;
pub mod maintenance;
pub mod providers;

pub use storage::maintenance;
pub mod sources;
