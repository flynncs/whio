use async_trait::async_trait;

use crate::features::music_library::domain::{PlaylistCoverSource, PlaylistId};

use super::TrackRepositoryError;

#[async_trait]
/// The narrow read the artwork service needs to draw a playlist's cover.
pub trait PlaylistCovers: Send + Sync {
    /// `None` when the playlist does not exist. At most `max_tracks` tracks,
    /// one per album, in playlist order.
    async fn playlist_cover_source(
        &self,
        playlist_id: &PlaylistId,
        max_tracks: u32,
    ) -> Result<Option<PlaylistCoverSource>, TrackRepositoryError>;
}
