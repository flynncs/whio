pub mod control;
pub mod domain;
pub mod editorial;
pub mod mix_spec;
pub mod ports;
pub mod preferences;
mod recordings;
pub mod refresh;
pub mod service;
pub mod source_spec;
pub mod starter;
pub(crate) mod storage;
pub mod studio_match;

pub use domain::{
    ArtworkSourceUrl, ManagedPlaylist, ManagedPlaylistKind, ManagedPlaylistProvision,
    ManagedPlaylistRefresh, ManagedPlaylistValidationError, ManagedRefreshOutcome, ManagedTags,
    NamingGroup, RefreshCadence, RefreshRunFinish, RefreshRunRecord, RefreshRunStatus,
    RefreshStrategy, SYSTEM_CURATOR_DISPLAY_NAME, SYSTEM_CURATOR_USERNAME, TemplateKey,
};
pub use ports::{
    LibraryRecording, ManagedPlaylistStore, ManagedPlaylistStoreError, RecordingLookup,
    TrackMaterializer,
};
pub use recordings::PostgresRecordingLookup;
pub use refresh::{EditorialRefresher, RefreshError, RefreshOutcome, SkipReason};
pub use service::{ManagedPlaylistError, ManagedPlaylistService};
pub use storage::PostgresManagedPlaylistStore;

#[cfg(all(test, feature = "postgres-integration"))]
#[path = "service_tests.rs"]
mod service_tests;
