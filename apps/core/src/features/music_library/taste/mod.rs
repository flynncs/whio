//! Per-user taste profile computation, storage, history import, and CLI helpers.

mod cli;
pub mod clusters;
pub mod domain;
pub mod scoring;
pub mod service;
pub mod store;

#[cfg(test)]
mod tests;

#[cfg(all(test, feature = "postgres-integration"))]
mod postgres_tests;

pub use cli::{import_history, recompute, show};
pub use clusters::TasteCluster;
pub use domain::{
    ArtistAffinity, GenreAffinity, HistoryImportSummary, TasteError, TasteSourceStats,
    TasteWindowSummary, TimeBucketKey, TimeBucketSummary, TrackAffinity, UserTasteProfile,
    classify_local_time,
};
pub use service::TasteProfileService;
pub use store::PostgresTasteStore;
