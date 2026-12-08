pub mod curator;
pub mod curators;
pub mod jobs;
pub mod managed;
mod naming;
pub mod quality_gates;
pub mod radio;
mod service;
pub mod templates;
pub mod tools;

#[cfg(all(test, feature = "postgres-integration"))]
#[path = "tests.rs"]
mod tests;

pub use naming::PlaylistNaming;
pub use service::{PlaylistDetail, PlaylistEdit, PlaylistEntry, PlaylistError, PlaylistService};
