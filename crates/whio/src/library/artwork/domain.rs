use crate::library::domain::{AlbumId, ArtistId, PlaylistId, TrackId};

#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub enum CoverArtTarget {
    Track(TrackId),
    Album(AlbumId),
    Artist(ArtistId),
    /// `revision` only busts client caches; the current cover is always
    /// served, so an id without one (or with a stale one) still resolves.
    Playlist {
        id: PlaylistId,
        revision: Option<u64>,
    },
}

impl CoverArtTarget {
    pub fn song(id: &TrackId) -> Self {
        Self::Track(id.clone())
    }

    pub fn album(id: &AlbumId) -> Self {
        Self::Album(id.clone())
    }

    pub fn artist(id: &ArtistId) -> Self {
        Self::Artist(id.clone())
    }

    pub fn playlist(id: &PlaylistId, cover_revision: i64) -> Self {
        Self::Playlist {
            id: id.clone(),
            revision: Some(u64::try_from(cover_revision).unwrap_or(0)),
        }
    }

    pub fn encode(&self) -> String {
        match self {
            Self::Track(id) => id.to_string(),
            Self::Album(id) => format!("al-{id}"),
            Self::Artist(id) => format!("ar-{id}"),
            Self::Playlist {
                id,
                revision: Some(revision),
            } => format!("pl-{id}-r{revision}"),
            Self::Playlist { id, revision: None } => format!("pl-{id}"),
        }
    }

    pub fn parse(value: &str) -> Result<Self, uuid::Error> {
        let value = strip_revision_suffix(value);
        if let Some(rest) = value.strip_prefix("pl-") {
            return parse_playlist(rest);
        }
        if let Some(id) = value.strip_prefix("al-") {
            return id.parse::<AlbumId>().map(Self::Album);
        }
        if let Some(id) = value.strip_prefix("ar-") {
            return id.parse::<ArtistId>().map(Self::Artist);
        }

        value.parse::<TrackId>().map(Self::Track)
    }
}

/// Strip Navidrome/Subsonic client cache-buster suffixes like `_0` or `_1735689600`
/// (e.g. `al-<uuid>_0` sent by Psysonic). A UUID never contains `_`.
fn strip_revision_suffix(value: &str) -> &str {
    match value.rsplit_once('_') {
        Some((prefix, suffix))
            if !suffix.is_empty() && suffix.bytes().all(|byte| byte.is_ascii_digit()) =>
        {
            prefix
        }
        _ => value,
    }
}

fn parse_playlist(rest: &str) -> Result<CoverArtTarget, uuid::Error> {
    if let Some((id, revision)) = rest.rsplit_once("-r")
        && !revision.is_empty()
        && revision.bytes().all(|byte| byte.is_ascii_digit())
        && let Ok(revision) = revision.parse::<u64>()
    {
        return id.parse::<PlaylistId>().map(|id| CoverArtTarget::Playlist {
            id,
            revision: Some(revision),
        });
    }

    rest.parse::<PlaylistId>()
        .map(|id| CoverArtTarget::Playlist { id, revision: None })
}

#[cfg(test)]
mod tests {
    use super::*;
    use uuid::Uuid;

    #[test]
    fn parse_strips_navidrome_numeric_revision_suffixes() {
        let id = Uuid::now_v7();
        assert_eq!(
            CoverArtTarget::parse(&format!("al-{id}_0")).unwrap(),
            CoverArtTarget::Album(AlbumId::from_uuid(id))
        );
        assert_eq!(
            CoverArtTarget::parse(&format!("ar-{id}_1735689600")).unwrap(),
            CoverArtTarget::Artist(ArtistId::from_uuid(id))
        );
        assert_eq!(
            CoverArtTarget::parse(&format!("{id}_0")).unwrap(),
            CoverArtTarget::Track(TrackId::from_uuid(id))
        );
        assert!(CoverArtTarget::parse(&format!("al-{id}_abc")).is_err());
    }

    #[test]
    fn cover_art_ids_round_trip_through_their_prefixes() {
        let track = TrackId::new();
        let album = AlbumId::new();
        let artist = ArtistId::new();

        for target in [
            CoverArtTarget::song(&track),
            CoverArtTarget::album(&album),
            CoverArtTarget::artist(&artist),
        ] {
            assert_eq!(CoverArtTarget::parse(&target.encode()).unwrap(), target);
        }
    }

    #[test]
    fn playlist_cover_ids_round_trip_with_and_without_a_revision() {
        let id = PlaylistId::new();
        let with_rev = CoverArtTarget::playlist(&id, 7);
        assert_eq!(with_rev.encode(), format!("pl-{id}-r7"));
        assert_eq!(CoverArtTarget::parse(&with_rev.encode()).unwrap(), with_rev);

        let bare = format!("pl-{id}");
        assert_eq!(
            CoverArtTarget::parse(&bare).unwrap(),
            CoverArtTarget::Playlist { id, revision: None }
        );
    }
}
