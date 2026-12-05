pub mod domain;
pub mod editorial;
pub mod ports;
pub mod service;
pub(crate) mod storage;

pub use domain::{
    ArtworkSourceUrl, ManagedPlaylist, ManagedPlaylistKind, ManagedPlaylistProvision,
    ManagedPlaylistRefresh, ManagedPlaylistValidationError, ManagedRefreshOutcome, ManagedTags,
    NamingGroup, RefreshCadence, RefreshRunFinish, RefreshRunRecord, RefreshRunStatus,
    RefreshStrategy, SYSTEM_CURATOR_DISPLAY_NAME, SYSTEM_CURATOR_USERNAME, TemplateKey,
};
pub use ports::{ManagedPlaylistStore, ManagedPlaylistStoreError};
pub use service::{ManagedPlaylistError, ManagedPlaylistService};
pub use storage::PostgresManagedPlaylistStore;

#[cfg(all(test, feature = "postgres-integration"))]
#[path = "service_tests.rs"]
mod service_tests;
