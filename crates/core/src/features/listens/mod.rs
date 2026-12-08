//! listens: what each user played, and delivering those plays to scrobbling
//! destinations like listenbrainz.

pub(crate) mod api;
pub mod delivery;
mod delivery_store;
pub mod destinations;
pub mod domain;
pub mod jobs;
mod postgres;
mod postgres_delivery;
mod service;
mod store;

pub use api::{ListenDeliveryState, delivery_routes};
pub use delivery_store::DeliveryStore;
pub use domain::{
    ListenCount, ListenCoverage, ListenExtent, ListenOrder, ListenOrigin, ListenOutcome,
    ListenPage, ListenQuery, ListenRecord, ListenSessionId, ListenSubmission, ListenWindow,
};
pub use postgres::PostgresListenStore;
pub use postgres_delivery::PostgresDeliveryStore;
pub use service::{ListenError, ListenService};
pub use store::ListenStore;

#[cfg(test)]
#[path = "delivery_tests.rs"]
mod delivery_tests;

#[cfg(all(test, feature = "postgres-integration"))]
#[path = "postgres_tests.rs"]
mod postgres_tests;

#[cfg(all(test, feature = "postgres-integration"))]
#[path = "postgres_delivery_tests.rs"]
mod postgres_delivery_tests;

/// a listen store over the same pool as a test's track repository.
#[cfg(all(test, feature = "postgres-integration"))]
pub(crate) fn listens_over(
    repo: &crate::features::music_library::PostgresTrackRepository,
) -> PostgresListenStore {
    PostgresListenStore::new(repo.pool().clone())
}
