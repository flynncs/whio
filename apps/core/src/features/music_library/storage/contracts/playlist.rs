use async_trait::async_trait;
use uuid::Uuid;

use crate::features::music_library::domain::{
    Playlist, PlaylistCoverSource, PlaylistId, PlaylistOccurrence, PlaylistSearch, PlaylistWrite,
    PlaylistWriteOutcome, TrackId,
};

use super::TrackRepositoryError;

/// The narrow read the artwork service needs to draw a playlist's cover.
#[async_trait]
pub trait PlaylistCovers: Send + Sync {
    /// `None` when the playlist does not exist. At most `max_tracks` tracks,
    /// one per album, in playlist order.
    async fn playlist_cover_source(
        &self,
        playlist_id: &PlaylistId,
        max_tracks: u32,
    ) -> Result<Option<PlaylistCoverSource>, TrackRepositoryError>;
}

#[async_trait]
pub trait PlaylistStore: Send + Sync {
    async fn create_playlist(
        &self,
        owner: Uuid,
        name: &str,
        comment: Option<&str>,
    ) -> Result<Playlist, TrackRepositoryError>;

    async fn find_playlist(
        &self,
        playlist_id: &PlaylistId,
    ) -> Result<Option<Playlist>, TrackRepositoryError>;

    async fn list_playlists(&self, principal: Uuid) -> Result<Vec<Playlist>, TrackRepositoryError>;

    /// Playlists visible to `principal` whose name or comment contains the
    /// term, or whose curation tags include it exactly.
    async fn search_playlists(
        &self,
        principal: Uuid,
        search: &PlaylistSearch,
    ) -> Result<Vec<Playlist>, TrackRepositoryError>;

    async fn delete_playlist(
        &self,
        owner: Uuid,
        playlist_id: &PlaylistId,
    ) -> Result<bool, TrackRepositoryError>;

    async fn transfer_playlist_owner(
        &self,
        playlist_id: &PlaylistId,
        new_owner: Uuid,
    ) -> Result<bool, TrackRepositoryError>;

    async fn playlist_occurrences(
        &self,
        playlist_id: &PlaylistId,
    ) -> Result<Vec<PlaylistOccurrence>, TrackRepositoryError>;

    async fn write_playlist(
        &self,
        write: PlaylistWrite,
    ) -> Result<PlaylistWriteOutcome, TrackRepositoryError>;

    async fn add_playlist_track(
        &self,
        owner: Uuid,
        playlist_id: &PlaylistId,
        track_id: &TrackId,
    ) -> Result<bool, TrackRepositoryError>;
}
