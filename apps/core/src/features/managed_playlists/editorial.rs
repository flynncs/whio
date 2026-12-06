//! What managed playlists read from a provider's editorial surfaces: charts,
//! mood and genre categories, playlist search and playlist tracks.
//!
//! These are background reads. The port is separate from the interactive
//! `CatalogueProvider` so an adapter can give it its own capacity, and a
//! refresh can never take a permit an interactive search is waiting for.

use async_trait::async_trait;

use crate::{
    features::music_library::{
        catalogue::{CatalogueCandidate, ProviderError},
        domain::{ArtistCredit, ArtworkRef, SourceIdentity, ValidationError},
    },
    platform::request::RequestContext,
};

pub const MAX_PLAYLIST_SEARCH_LIMIT: u8 = 25;
pub const MAX_PLAYLIST_TRACKS: u16 = 500;
pub const MAX_WATCH_RADIO_LIMIT: u8 = 50;
const MAX_QUERY_CHARS: usize = 500;
const MAX_MOOD_PARAMS_BYTES: usize = 512;

/// A chart's country: an ISO 3166-1 alpha-2 code, or `ZZ` for the global
/// chart.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct ChartCountry(String);

impl ChartCountry {
    pub fn global() -> Self {
        Self("ZZ".to_owned())
    }

    pub fn new(raw: &str) -> Result<Self, ValidationError> {
        let code = raw.trim().to_ascii_uppercase();
        if code.len() == 2 && code.bytes().all(|byte| byte.is_ascii_uppercase()) {
            Ok(Self(code))
        } else {
            Err(ValidationError::Invalid {
                field: "chart_country",
            })
        }
    }

    pub fn as_str(&self) -> &str {
        &self.0
    }
}

/// The provider's opaque address of one mood or genre category.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct MoodParams(String);

impl MoodParams {
    pub fn new(raw: String) -> Result<Self, ValidationError> {
        if raw.is_empty() {
            return Err(ValidationError::Empty {
                field: "mood_params",
            });
        }
        if raw.len() > MAX_MOOD_PARAMS_BYTES {
            return Err(ValidationError::TooLong {
                field: "mood_params",
            });
        }
        Ok(Self(raw))
    }

    pub fn as_str(&self) -> &str {
        &self.0
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum PlaylistSearchScope {
    /// The provider's own editorial playlists.
    Featured,
    /// Playlists the provider's users made.
    Community,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PlaylistSearch {
    query: String,
    limit: u8,
    scope: PlaylistSearchScope,
}

impl PlaylistSearch {
    pub fn new(
        query: &str,
        limit: u8,
        scope: PlaylistSearchScope,
    ) -> Result<Self, ValidationError> {
        let query = query.trim();
        if query.is_empty() {
            return Err(ValidationError::Empty { field: "query" });
        }
        if query.chars().count() > MAX_QUERY_CHARS {
            return Err(ValidationError::TooLong { field: "query" });
        }
        if !(1..=MAX_PLAYLIST_SEARCH_LIMIT).contains(&limit) {
            return Err(ValidationError::OutOfRange {
                field: "limit",
                min: 1,
                max: i64::from(MAX_PLAYLIST_SEARCH_LIMIT),
            });
        }
        Ok(Self {
            query: query.to_owned(),
            limit,
            scope,
        })
    }

    pub fn query(&self) -> &str {
        &self.query
    }

    pub fn limit(&self) -> u8 {
        self.limit
    }

    pub fn scope(&self) -> PlaylistSearchScope {
        self.scope
    }
}

/// The most tracks to read from one provider playlist.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct PlaylistTrackLimit(u16);

impl PlaylistTrackLimit {
    pub fn new(limit: u16) -> Result<Self, ValidationError> {
        if (1..=MAX_PLAYLIST_TRACKS).contains(&limit) {
            Ok(Self(limit))
        } else {
            Err(ValidationError::OutOfRange {
                field: "playlist_track_limit",
                min: 1,
                max: i64::from(MAX_PLAYLIST_TRACKS),
            })
        }
    }

    pub fn get(self) -> u16 {
        self.0
    }
}

/// The most tracks to read from one Watch Radio seed.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct WatchRadioLimit(u8);

impl WatchRadioLimit {
    pub fn new(limit: u8) -> Result<Self, ValidationError> {
        if (1..=MAX_WATCH_RADIO_LIMIT).contains(&limit) {
            Ok(Self(limit))
        } else {
            Err(ValidationError::OutOfRange {
                field: "watch_radio_limit",
                min: 1,
                max: i64::from(MAX_WATCH_RADIO_LIMIT),
            })
        }
    }

    pub fn get(self) -> u8 {
        self.0
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct EditorialPlaylist {
    pub source: SourceIdentity,
    pub title: String,
    pub author: Option<String>,
    pub item_count: Option<u32>,
    pub artwork: Option<ArtworkRef>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Charts {
    pub country: ChartCountry,
    /// The chart's own playlists, such as its top songs and music videos.
    pub playlists: Vec<EditorialPlaylist>,
    /// Genre chart playlists, for the countries the provider has them for.
    pub genres: Vec<EditorialPlaylist>,
    /// Chart artists in rank order.
    pub artists: Vec<ArtistCredit>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MoodCategory {
    pub title: String,
    pub params: MoodParams,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MoodSection {
    pub title: String,
    pub categories: Vec<MoodCategory>,
}

/// Whether a provider track is studio audio or an official music video.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum VideoType {
    Atv,
    Omv,
}

#[derive(Debug, Clone)]
pub struct EditorialTrack {
    pub candidate: CatalogueCandidate,
    pub video_type: Option<VideoType>,
}

#[derive(Debug, Clone)]
pub struct EditorialPlaylistTracks {
    pub playlist: EditorialPlaylist,
    /// Playable tracks in playlist order.
    pub tracks: Vec<EditorialTrack>,
}

#[async_trait]
pub trait EditorialCatalogue: Send + Sync {
    async fn charts(
        &self,
        country: &ChartCountry,
        context: &RequestContext,
    ) -> Result<Charts, ProviderError>;

    async fn mood_categories(
        &self,
        context: &RequestContext,
    ) -> Result<Vec<MoodSection>, ProviderError>;

    async fn mood_playlists(
        &self,
        params: &MoodParams,
        context: &RequestContext,
    ) -> Result<Vec<EditorialPlaylist>, ProviderError>;

    async fn search_playlists(
        &self,
        search: &PlaylistSearch,
        context: &RequestContext,
    ) -> Result<Vec<EditorialPlaylist>, ProviderError>;

    async fn fetch_playlist(
        &self,
        source: &SourceIdentity,
        limit: PlaylistTrackLimit,
        context: &RequestContext,
    ) -> Result<EditorialPlaylistTracks, ProviderError>;

    async fn watch_radio(
        &self,
        seed: &SourceIdentity,
        limit: WatchRadioLimit,
        context: &RequestContext,
    ) -> Result<Vec<EditorialTrack>, ProviderError>;
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn chart_countries_are_two_letter_codes() {
        assert_eq!(ChartCountry::new(" nz ").unwrap().as_str(), "NZ");
        assert_eq!(ChartCountry::global().as_str(), "ZZ");
        for raw in ["", "N", "NZL", "N1", "ñz"] {
            assert!(ChartCountry::new(raw).is_err(), "{raw:?}");
        }
    }

    #[test]
    fn mood_params_are_bounded() {
        assert!(MoodParams::new("ggMP".to_owned()).is_ok());
        assert!(MoodParams::new(String::new()).is_err());
        assert!(MoodParams::new("x".repeat(513)).is_err());
    }

    #[test]
    fn playlist_searches_bound_the_query_and_limit() {
        let search = PlaylistSearch::new(" gym ", 10, PlaylistSearchScope::Featured).unwrap();
        assert_eq!(search.query(), "gym");
        assert!(PlaylistSearch::new("  ", 10, PlaylistSearchScope::Featured).is_err());
        assert!(PlaylistSearch::new(&"q".repeat(501), 10, PlaylistSearchScope::Featured).is_err());
        assert!(PlaylistSearch::new("gym", 0, PlaylistSearchScope::Community).is_err());
        assert!(PlaylistSearch::new("gym", 26, PlaylistSearchScope::Community).is_err());
    }

    #[test]
    fn playlist_track_limits_are_bounded() {
        assert_eq!(PlaylistTrackLimit::new(500).unwrap().get(), 500);
        assert!(PlaylistTrackLimit::new(0).is_err());
        assert!(PlaylistTrackLimit::new(501).is_err());
    }

    #[test]
    fn watch_radio_limits_are_bounded() {
        assert_eq!(WatchRadioLimit::new(50).unwrap().get(), 50);
        assert!(WatchRadioLimit::new(0).is_err());
        assert!(WatchRadioLimit::new(51).is_err());
    }
}
