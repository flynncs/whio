use std::borrow::Cow;

use crate::features::playlists::Playlist;

/// How facades present a curated playlist's folder to clients.
///
/// Subsonic and Navidrome have no folder concept, so `Grouped` prefixes the
/// name with `Folder/`, which several clients render as a folder tree. The
/// stored name never changes, so switching modes rewrites nothing.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum PlaylistNaming {
    #[default]
    Flat,
    Grouped,
}

impl PlaylistNaming {
    pub fn parse(raw: &str) -> Option<Self> {
        match raw.trim().to_ascii_lowercase().as_str() {
            "flat" => Some(Self::Flat),
            "grouped" => Some(Self::Grouped),
            _ => None,
        }
    }

    pub(crate) fn display_name(self, playlist: &Playlist) -> Cow<'_, str> {
        match (self, playlist.folder()) {
            (Self::Grouped, Some(folder)) => Cow::Owned(format!("{folder}/{}", playlist.name())),
            _ => Cow::Borrowed(playlist.name()),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::features::music_library::domain::PlaylistId;
    use crate::features::playlists::PlaylistCuration;

    fn playlist(folder: Option<&str>) -> Playlist {
        let now = chrono::DateTime::from_timestamp(1_700_000_000, 0).unwrap();
        Playlist::new(
            PlaylistId::new(),
            uuid::Uuid::now_v7(),
            "whio".to_owned(),
            "Gym Music".to_owned(),
            None,
            true,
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
            folder: folder.map(str::to_owned),
            artwork_revision: 0,
        })
    }

    #[test]
    fn parse_accepts_the_configured_modes_only() {
        assert_eq!(PlaylistNaming::parse(" Flat "), Some(PlaylistNaming::Flat));
        assert_eq!(
            PlaylistNaming::parse("grouped"),
            Some(PlaylistNaming::Grouped)
        );
        assert_eq!(PlaylistNaming::parse("folders"), None);
        assert_eq!(PlaylistNaming::parse(""), None);
    }

    #[test]
    fn flat_keeps_the_stored_name() {
        assert_eq!(
            PlaylistNaming::Flat.display_name(&playlist(Some("Moods"))),
            "Gym Music"
        );
    }

    #[test]
    fn grouped_prefixes_the_folder_only_when_there_is_one() {
        assert_eq!(
            PlaylistNaming::Grouped.display_name(&playlist(Some("Moods"))),
            "Moods/Gym Music"
        );
        assert_eq!(
            PlaylistNaming::Grouped.display_name(&playlist(None)),
            "Gym Music"
        );
    }
}
