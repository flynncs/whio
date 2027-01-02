//! playlists: user playlists, the managed ones whio curates (editorial,
//! personalized, prompt), the taste profiles that feed them, and how
//! facades name them.

pub mod community_discovery;
pub mod curator;
pub mod curators;
pub mod domain;
pub mod jobs;
pub mod managed;
mod naming;
mod postgres;
pub mod quality_gates;
pub mod radio;
mod service;
pub mod taste;
pub mod templates;
pub mod tools;

pub use domain::{
    CommentPatch, MoveTarget, OccurrenceSelector, Playlist, PlaylistCuration, PlaylistEntryChange,
    PlaylistEntryError, PlaylistEntryId, PlaylistMetadataPatch, PlaylistOccurrence, PlaylistOrder,
    PlaylistSearch, PlaylistWrite, PlaylistWriteOutcome,
};
pub use naming::PlaylistNaming;
pub use postgres::PostgresPlaylistStore;
pub use service::{PlaylistDetail, PlaylistEdit, PlaylistEntry, PlaylistError, PlaylistService};

/// a playlist store over the same pool as a test's track repository.
#[cfg(feature = "test-support")]
pub fn playlists_over(repo: &crate::library::PostgresTrackRepository) -> PostgresPlaylistStore {
    PostgresPlaylistStore::new(repo.pool().clone())
}
