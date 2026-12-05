//! In-place managed playlist refresh helper preserving `PlaylistId` while
//! supporting dynamic *Daylist* titles/descriptions and respecting flat vs.
//! grouped (`Made for You/`) naming.

use chrono::{DateTime, TimeDelta, Utc};

use crate::features::{
    managed_playlists::{
        ManagedPlaylist, ManagedPlaylistError, ManagedPlaylistKind, ManagedPlaylistRefresh,
        ManagedPlaylistService, RefreshError,
    },
    music_library::domain::{CommentPatch, TrackId},
};

const MAX_TITLE_CHARS: usize = 500;

#[derive(Debug, Clone)]
pub struct InPlaceRefreshUpdate {
    pub name: Option<String>,
    pub comment: CommentPatch,
    pub tracks: Vec<TrackId>,
    pub artwork_url: Option<String>,
}

/// Normalizes a generated managed playlist title and strips any accidental
/// `"{group}/"` prefix so `PlaylistNaming::Flat` and `PlaylistNaming::Grouped`
/// remain the single presentation layer.
pub fn sanitize_managed_title(raw: &str, naming_group: Option<&str>) -> Option<String> {
    let mut trimmed = raw.trim();
    if let Some(group) = naming_group.map(str::trim).filter(|g| !g.is_empty()) {
        let prefix = format!("{group}/");
        if trimmed.len() >= prefix.len()
            && trimmed
                .get(..prefix.len())
                .is_some_and(|head| head.eq_ignore_ascii_case(&prefix))
        {
            trimmed = trimmed[prefix.len()..].trim();
        }
    }
    if trimmed.is_empty() {
        return None;
    }
    Some(trimmed.chars().take(MAX_TITLE_CHARS).collect())
}

/// Applies tracks and metadata updates to an existing managed playlist in place,
/// preserving `playlist.playlist_id`, bumping `artwork_revision`, and updating
/// `name`/`comment` only for kinds that adapt them dynamically (`Daylist`).
pub async fn apply_in_place_refresh(
    service: &ManagedPlaylistService,
    playlist: &ManagedPlaylist,
    update: InPlaceRefreshUpdate,
    now: DateTime<Utc>,
) -> Result<u32, RefreshError> {
    let next = i64::try_from(playlist.cadence.seconds())
        .ok()
        .and_then(TimeDelta::try_seconds)
        .and_then(|d| now.checked_add_signed(d))
        .unwrap_or(DateTime::<Utc>::MAX_UTC);

    let current = playlist.artwork_source_url.as_ref().map(|u| u.as_str());
    let artwork = match update.artwork_url.as_deref() {
        Some(url) if Some(url) != current => Some(Some(url)),
        _ => None,
    };

    let sanitized_name = if playlist.kind == ManagedPlaylistKind::Daylist {
        update.name.as_deref().and_then(|raw| {
            sanitize_managed_title(raw, playlist.naming_group.as_ref().map(|g| g.as_str()))
        })
    } else {
        None
    };

    let count = u32::try_from(update.tracks.len()).unwrap_or(u32::MAX);
    let refresh = ManagedPlaylistRefresh::new(
        sanitized_name.as_deref(),
        update.comment,
        update.tracks,
        now,
        next,
        artwork,
        true,
    )
    .map_err(|error| RefreshError::Failed(error.to_string()))?;

    service
        .apply_refresh(&playlist.playlist_id, &refresh)
        .await
        .map_err(|error| match error {
            ManagedPlaylistError::NotFound => RefreshError::NotFound,
            ManagedPlaylistError::UnknownTrack { track_id } => {
                RefreshError::Unavailable(format!("track {track_id} vanished during refresh"))
            }
            other => RefreshError::Store(other),
        })?;

    Ok(count)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::facades::PlaylistNaming;
    use crate::features::music_library::domain::{Playlist, PlaylistCuration, PlaylistId};

    #[test]
    fn sanitize_strips_folder_prefix_and_preserves_clean_naming_modes() {
        assert_eq!(
            sanitize_managed_title(
                "  Made for You/Indie Tuesday morning  ",
                Some("Made for You")
            ),
            Some("Indie Tuesday morning".to_owned())
        );
        assert_eq!(
            sanitize_managed_title("Late Night Focus", Some("Made for You")),
            Some("Late Night Focus".to_owned())
        );
        assert_eq!(
            sanitize_managed_title("Made for You/", Some("Made for You")),
            None
        );

        let now = DateTime::from_timestamp(1_700_000_000, 0).unwrap();
        let stored_name =
            sanitize_managed_title("Made for You/Indie Tuesday morning", Some("Made for You"))
                .unwrap();
        let pl = Playlist::new(
            PlaylistId::new(),
            uuid::Uuid::now_v7(),
            "tester".to_owned(),
            stored_name,
            None,
            false,
            1,
            now,
            now,
            0,
            0,
        )
        .unwrap()
        .with_curation(PlaylistCuration {
            readonly: true,
            valid_until: None,
            folder: Some("Made for You".to_owned()),
            artwork_revision: 1,
        });

        assert_eq!(
            PlaylistNaming::Flat.display_name(&pl),
            "Indie Tuesday morning"
        );
        assert_eq!(
            PlaylistNaming::Grouped.display_name(&pl),
            "Made for You/Indie Tuesday morning"
        );
    }
}
