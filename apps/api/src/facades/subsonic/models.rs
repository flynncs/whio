//! Wire models for the OpenSubsonic JSON API.

#![allow(dead_code)]

use serde::Serialize;

pub mod now_playing_entry {
    pub use super::State;
}

pub mod stream_details {
    pub use super::Protocol;
}

impl TranscodeDecision {
    pub fn new(can_direct_play: bool, can_transcode: bool) -> Self {
        Self {
            can_direct_play,
            can_transcode,
            ..Self::default()
        }
    }
}

pub mod error {
    use serde::Serialize;

    #[derive(Clone, Copy, Debug, Eq, PartialEq, Hash)]
    #[repr(i32)]
    pub enum Code {
        Variant0 = 0,
        Variant10 = 10,
        Variant20 = 20,
        Variant30 = 30,
        Variant40 = 40,
        Variant41 = 41,
        Variant42 = 42,
        Variant43 = 43,
        Variant44 = 44,
        Variant50 = 50,
        Variant60 = 60,
        Variant70 = 70,
    }

    impl Serialize for Code {
        fn serialize<S: serde::Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
            serializer.serialize_i32(*self as i32)
        }
    }
}

#[derive(Clone, Default, Debug, PartialEq, Serialize)]
pub struct AlbumId3 {
    #[serde(rename = "id")]
    pub id: String,
    #[serde(rename = "name")]
    pub name: String,
    #[serde(rename = "version", skip_serializing_if = "Option::is_none")]
    pub version: Option<String>,
    #[serde(rename = "artist", skip_serializing_if = "Option::is_none")]
    pub artist: Option<String>,
    #[serde(rename = "artistId", skip_serializing_if = "Option::is_none")]
    pub artist_id: Option<String>,
    #[serde(rename = "coverArt", skip_serializing_if = "Option::is_none")]
    pub cover_art: Option<String>,
    #[serde(rename = "songCount")]
    pub song_count: i32,
    #[serde(rename = "duration")]
    pub duration: i32,
    #[serde(rename = "playCount", skip_serializing_if = "Option::is_none")]
    pub play_count: Option<i32>,
    #[serde(rename = "created")]
    pub created: chrono::DateTime<chrono::FixedOffset>,
    #[serde(rename = "starred", skip_serializing_if = "Option::is_none")]
    pub starred: Option<chrono::DateTime<chrono::FixedOffset>>,
    #[serde(rename = "year", skip_serializing_if = "Option::is_none")]
    pub year: Option<i32>,
    #[serde(rename = "genre", skip_serializing_if = "Option::is_none")]
    pub genre: Option<String>,
    #[serde(rename = "played", skip_serializing_if = "Option::is_none")]
    pub played: Option<chrono::DateTime<chrono::FixedOffset>>,
    #[serde(rename = "userRating", skip_serializing_if = "Option::is_none")]
    pub user_rating: Option<i32>,
    #[serde(rename = "recordLabels", skip_serializing_if = "Option::is_none")]
    pub record_labels: Option<Vec<RecordLabel>>,
    #[serde(rename = "musicBrainzId", skip_serializing_if = "Option::is_none")]
    pub music_brainz_id: Option<String>,
    #[serde(rename = "genres", skip_serializing_if = "Option::is_none")]
    pub genres: Option<Vec<ItemGenre>>,
    #[serde(rename = "artists", skip_serializing_if = "Option::is_none")]
    pub artists: Option<Vec<ArtistId3>>,
    #[serde(rename = "displayArtist", skip_serializing_if = "Option::is_none")]
    pub display_artist: Option<String>,
    #[serde(rename = "releaseTypes", skip_serializing_if = "Option::is_none")]
    pub release_types: Option<Vec<String>>,
    #[serde(rename = "moods", skip_serializing_if = "Option::is_none")]
    pub moods: Option<Vec<String>>,
    #[serde(rename = "sortName", skip_serializing_if = "Option::is_none")]
    pub sort_name: Option<String>,
    #[serde(
        rename = "originalReleaseDate",
        skip_serializing_if = "Option::is_none"
    )]
    pub original_release_date: Option<Box<ItemDate>>,
    #[serde(rename = "releaseDate", skip_serializing_if = "Option::is_none")]
    pub release_date: Option<Box<ItemDate>>,
    #[serde(rename = "isCompilation", skip_serializing_if = "Option::is_none")]
    pub is_compilation: Option<bool>,
    #[serde(rename = "explicitStatus", skip_serializing_if = "Option::is_none")]
    pub explicit_status: Option<ExplicitStatus>,
    #[serde(rename = "discTitles", skip_serializing_if = "Option::is_none")]
    pub disc_titles: Option<Vec<DiscTitle>>,
    #[serde(rename = "song", skip_serializing_if = "Option::is_none")]
    pub song: Option<Vec<Child>>,
}

#[derive(Clone, Default, Debug, PartialEq, Serialize)]
pub struct AlbumId3WithSongs {
    #[serde(rename = "id")]
    pub id: String,
    #[serde(rename = "name")]
    pub name: String,
    #[serde(rename = "version", skip_serializing_if = "Option::is_none")]
    pub version: Option<String>,
    #[serde(rename = "artist", skip_serializing_if = "Option::is_none")]
    pub artist: Option<String>,
    #[serde(rename = "artistId", skip_serializing_if = "Option::is_none")]
    pub artist_id: Option<String>,
    #[serde(rename = "coverArt", skip_serializing_if = "Option::is_none")]
    pub cover_art: Option<String>,
    #[serde(rename = "songCount")]
    pub song_count: i32,
    #[serde(rename = "duration")]
    pub duration: i32,
    #[serde(rename = "playCount", skip_serializing_if = "Option::is_none")]
    pub play_count: Option<i32>,
    #[serde(rename = "created")]
    pub created: chrono::DateTime<chrono::FixedOffset>,
    #[serde(rename = "starred", skip_serializing_if = "Option::is_none")]
    pub starred: Option<chrono::DateTime<chrono::FixedOffset>>,
    #[serde(rename = "year", skip_serializing_if = "Option::is_none")]
    pub year: Option<i32>,
    #[serde(rename = "genre", skip_serializing_if = "Option::is_none")]
    pub genre: Option<String>,
    #[serde(rename = "played", skip_serializing_if = "Option::is_none")]
    pub played: Option<chrono::DateTime<chrono::FixedOffset>>,
    #[serde(rename = "userRating", skip_serializing_if = "Option::is_none")]
    pub user_rating: Option<i32>,
    #[serde(rename = "recordLabels", skip_serializing_if = "Option::is_none")]
    pub record_labels: Option<Vec<RecordLabel>>,
    #[serde(rename = "musicBrainzId", skip_serializing_if = "Option::is_none")]
    pub music_brainz_id: Option<String>,
    #[serde(rename = "genres", skip_serializing_if = "Option::is_none")]
    pub genres: Option<Vec<ItemGenre>>,
    #[serde(rename = "artists", skip_serializing_if = "Option::is_none")]
    pub artists: Option<Vec<ArtistId3>>,
    #[serde(rename = "displayArtist", skip_serializing_if = "Option::is_none")]
    pub display_artist: Option<String>,
    #[serde(rename = "releaseTypes", skip_serializing_if = "Option::is_none")]
    pub release_types: Option<Vec<String>>,
    #[serde(rename = "moods", skip_serializing_if = "Option::is_none")]
    pub moods: Option<Vec<String>>,
    #[serde(rename = "sortName", skip_serializing_if = "Option::is_none")]
    pub sort_name: Option<String>,
    #[serde(
        rename = "originalReleaseDate",
        skip_serializing_if = "Option::is_none"
    )]
    pub original_release_date: Option<Box<ItemDate>>,
    #[serde(rename = "releaseDate", skip_serializing_if = "Option::is_none")]
    pub release_date: Option<Box<ItemDate>>,
    #[serde(rename = "isCompilation", skip_serializing_if = "Option::is_none")]
    pub is_compilation: Option<bool>,
    #[serde(rename = "explicitStatus", skip_serializing_if = "Option::is_none")]
    pub explicit_status: Option<ExplicitStatus>,
    #[serde(rename = "discTitles", skip_serializing_if = "Option::is_none")]
    pub disc_titles: Option<Vec<DiscTitle>>,
    #[serde(rename = "song")]
    pub song: Vec<Child>,
}

#[derive(Clone, Default, Debug, PartialEq, Serialize)]
pub struct Artist {
    #[serde(rename = "id")]
    pub id: String,
    #[serde(rename = "name")]
    pub name: String,
    #[serde(rename = "artistImageUrl", skip_serializing_if = "Option::is_none")]
    pub artist_image_url: Option<String>,
    #[serde(rename = "starred", skip_serializing_if = "Option::is_none")]
    pub starred: Option<chrono::DateTime<chrono::FixedOffset>>,
    #[serde(rename = "userRating", skip_serializing_if = "Option::is_none")]
    pub user_rating: Option<i32>,
    #[serde(rename = "averageRating", skip_serializing_if = "Option::is_none")]
    pub average_rating: Option<f64>,
}

#[derive(Clone, Default, Debug, PartialEq, Serialize)]
pub struct ArtistId3 {
    #[serde(rename = "id")]
    pub id: String,
    #[serde(rename = "name")]
    pub name: String,
    #[serde(rename = "coverArt", skip_serializing_if = "Option::is_none")]
    pub cover_art: Option<String>,
    #[serde(rename = "artistImageUrl", skip_serializing_if = "Option::is_none")]
    pub artist_image_url: Option<String>,
    #[serde(rename = "albumCount", skip_serializing_if = "Option::is_none")]
    pub album_count: Option<i32>,
    #[serde(rename = "starred", skip_serializing_if = "Option::is_none")]
    pub starred: Option<chrono::DateTime<chrono::FixedOffset>>,
    #[serde(rename = "musicBrainzId", skip_serializing_if = "Option::is_none")]
    pub music_brainz_id: Option<String>,
    #[serde(rename = "sortName", skip_serializing_if = "Option::is_none")]
    pub sort_name: Option<String>,
    #[serde(rename = "disambiguation", skip_serializing_if = "Option::is_none")]
    pub disambiguation: Option<String>,
    #[serde(rename = "roles", skip_serializing_if = "Option::is_none")]
    pub roles: Option<Vec<String>>,
}

#[derive(Clone, Default, Debug, PartialEq, Serialize)]
pub struct ArtistInfo {
    #[serde(rename = "biography", skip_serializing_if = "Option::is_none")]
    pub biography: Option<String>,
    #[serde(rename = "musicBrainzId", skip_serializing_if = "Option::is_none")]
    pub music_brainz_id: Option<String>,
    #[serde(rename = "lastFmUrl", skip_serializing_if = "Option::is_none")]
    pub last_fm_url: Option<String>,
    #[serde(rename = "smallImageUrl", skip_serializing_if = "Option::is_none")]
    pub small_image_url: Option<String>,
    #[serde(rename = "mediumImageUrl", skip_serializing_if = "Option::is_none")]
    pub medium_image_url: Option<String>,
    #[serde(rename = "largeImageUrl", skip_serializing_if = "Option::is_none")]
    pub large_image_url: Option<String>,
    #[serde(rename = "similarArtist", skip_serializing_if = "Option::is_none")]
    pub similar_artist: Option<Vec<Artist>>,
}

#[derive(Clone, Default, Debug, PartialEq, Serialize)]
pub struct ArtistInfo2 {
    #[serde(rename = "biography", skip_serializing_if = "Option::is_none")]
    pub biography: Option<String>,
    #[serde(rename = "musicBrainzId", skip_serializing_if = "Option::is_none")]
    pub music_brainz_id: Option<String>,
    #[serde(rename = "lastFmUrl", skip_serializing_if = "Option::is_none")]
    pub last_fm_url: Option<String>,
    #[serde(rename = "smallImageUrl", skip_serializing_if = "Option::is_none")]
    pub small_image_url: Option<String>,
    #[serde(rename = "mediumImageUrl", skip_serializing_if = "Option::is_none")]
    pub medium_image_url: Option<String>,
    #[serde(rename = "largeImageUrl", skip_serializing_if = "Option::is_none")]
    pub large_image_url: Option<String>,
    #[serde(rename = "similarArtist", skip_serializing_if = "Option::is_none")]
    pub similar_artist: Option<Vec<ArtistId3>>,
}

#[derive(Clone, Default, Debug, PartialEq, Serialize)]
pub struct ArtistWithAlbumsId3 {
    #[serde(rename = "id")]
    pub id: String,
    #[serde(rename = "name")]
    pub name: String,
    #[serde(rename = "coverArt", skip_serializing_if = "Option::is_none")]
    pub cover_art: Option<String>,
    #[serde(rename = "artistImageUrl", skip_serializing_if = "Option::is_none")]
    pub artist_image_url: Option<String>,
    #[serde(rename = "albumCount", skip_serializing_if = "Option::is_none")]
    pub album_count: Option<i32>,
    #[serde(rename = "starred", skip_serializing_if = "Option::is_none")]
    pub starred: Option<chrono::DateTime<chrono::FixedOffset>>,
    #[serde(rename = "musicBrainzId", skip_serializing_if = "Option::is_none")]
    pub music_brainz_id: Option<String>,
    #[serde(rename = "sortName", skip_serializing_if = "Option::is_none")]
    pub sort_name: Option<String>,
    #[serde(rename = "disambiguation", skip_serializing_if = "Option::is_none")]
    pub disambiguation: Option<String>,
    #[serde(rename = "roles", skip_serializing_if = "Option::is_none")]
    pub roles: Option<Vec<String>>,
    #[serde(rename = "album")]
    pub album: Vec<AlbumId3>,
}

#[derive(Clone, Default, Debug, PartialEq, Serialize)]
pub struct Child {
    #[serde(rename = "id")]
    pub id: String,
    #[serde(rename = "parent", skip_serializing_if = "Option::is_none")]
    pub parent: Option<String>,
    #[serde(rename = "isDir")]
    pub is_dir: bool,
    #[serde(rename = "title")]
    pub title: String,
    #[serde(rename = "album", skip_serializing_if = "Option::is_none")]
    pub album: Option<String>,
    #[serde(rename = "artist", skip_serializing_if = "Option::is_none")]
    pub artist: Option<String>,
    #[serde(rename = "track", skip_serializing_if = "Option::is_none")]
    pub track: Option<i32>,
    #[serde(rename = "year", skip_serializing_if = "Option::is_none")]
    pub year: Option<i32>,
    #[serde(rename = "genre", skip_serializing_if = "Option::is_none")]
    pub genre: Option<String>,
    #[serde(rename = "coverArt", skip_serializing_if = "Option::is_none")]
    pub cover_art: Option<String>,
    #[serde(rename = "size", skip_serializing_if = "Option::is_none")]
    pub size: Option<i32>,
    #[serde(rename = "contentType", skip_serializing_if = "Option::is_none")]
    pub content_type: Option<String>,
    #[serde(rename = "suffix", skip_serializing_if = "Option::is_none")]
    pub suffix: Option<String>,
    #[serde(
        rename = "transcodedContentType",
        skip_serializing_if = "Option::is_none"
    )]
    pub transcoded_content_type: Option<String>,
    #[serde(rename = "transcodedSuffix", skip_serializing_if = "Option::is_none")]
    pub transcoded_suffix: Option<String>,
    #[serde(rename = "duration", skip_serializing_if = "Option::is_none")]
    pub duration: Option<i32>,
    #[serde(rename = "bitRate", skip_serializing_if = "Option::is_none")]
    pub bit_rate: Option<i32>,
    #[serde(rename = "bitDepth", skip_serializing_if = "Option::is_none")]
    pub bit_depth: Option<i32>,
    #[serde(rename = "samplingRate", skip_serializing_if = "Option::is_none")]
    pub sampling_rate: Option<i32>,
    #[serde(rename = "channelCount", skip_serializing_if = "Option::is_none")]
    pub channel_count: Option<i32>,
    #[serde(rename = "path", skip_serializing_if = "Option::is_none")]
    pub path: Option<String>,
    #[serde(rename = "isVideo", skip_serializing_if = "Option::is_none")]
    pub is_video: Option<bool>,
    #[serde(rename = "userRating", skip_serializing_if = "Option::is_none")]
    pub user_rating: Option<i32>,
    #[serde(rename = "averageRating", skip_serializing_if = "Option::is_none")]
    pub average_rating: Option<f64>,
    #[serde(rename = "playCount", skip_serializing_if = "Option::is_none")]
    pub play_count: Option<i32>,
    #[serde(rename = "discNumber", skip_serializing_if = "Option::is_none")]
    pub disc_number: Option<i32>,
    #[serde(rename = "created", skip_serializing_if = "Option::is_none")]
    pub created: Option<chrono::DateTime<chrono::FixedOffset>>,
    #[serde(rename = "starred", skip_serializing_if = "Option::is_none")]
    pub starred: Option<chrono::DateTime<chrono::FixedOffset>>,
    #[serde(rename = "albumId", skip_serializing_if = "Option::is_none")]
    pub album_id: Option<String>,
    #[serde(rename = "artistId", skip_serializing_if = "Option::is_none")]
    pub artist_id: Option<String>,
    #[serde(rename = "type", skip_serializing_if = "Option::is_none")]
    pub r#type: Option<GenericMediaType>,
    #[serde(rename = "mediaType", skip_serializing_if = "Option::is_none")]
    pub media_type: Option<MediaType>,
    #[serde(rename = "bookmarkPosition", skip_serializing_if = "Option::is_none")]
    pub bookmark_position: Option<i32>,
    #[serde(rename = "originalWidth", skip_serializing_if = "Option::is_none")]
    pub original_width: Option<i32>,
    #[serde(rename = "originalHeight", skip_serializing_if = "Option::is_none")]
    pub original_height: Option<i32>,
    #[serde(rename = "played", skip_serializing_if = "Option::is_none")]
    pub played: Option<chrono::DateTime<chrono::FixedOffset>>,
    #[serde(rename = "bpm", skip_serializing_if = "Option::is_none")]
    pub bpm: Option<i32>,
    #[serde(rename = "comment", skip_serializing_if = "Option::is_none")]
    pub comment: Option<String>,
    #[serde(rename = "sortName", skip_serializing_if = "Option::is_none")]
    pub sort_name: Option<String>,
    #[serde(rename = "musicBrainzId", skip_serializing_if = "Option::is_none")]
    pub music_brainz_id: Option<String>,
    #[serde(rename = "isrc", skip_serializing_if = "Option::is_none")]
    pub isrc: Option<Vec<String>>,
    #[serde(rename = "genres", skip_serializing_if = "Option::is_none")]
    pub genres: Option<Vec<ItemGenre>>,
    #[serde(rename = "artists", skip_serializing_if = "Option::is_none")]
    pub artists: Option<Vec<ArtistId3>>,
    #[serde(rename = "displayArtist", skip_serializing_if = "Option::is_none")]
    pub display_artist: Option<String>,
    #[serde(rename = "albumArtists", skip_serializing_if = "Option::is_none")]
    pub album_artists: Option<Vec<ArtistId3>>,
    #[serde(rename = "displayAlbumArtist", skip_serializing_if = "Option::is_none")]
    pub display_album_artist: Option<String>,
    #[serde(rename = "contributors", skip_serializing_if = "Option::is_none")]
    pub contributors: Option<Vec<Contributor>>,
    #[serde(rename = "displayComposer", skip_serializing_if = "Option::is_none")]
    pub display_composer: Option<String>,
    #[serde(rename = "moods", skip_serializing_if = "Option::is_none")]
    pub moods: Option<Vec<String>>,
    #[serde(rename = "replayGain", skip_serializing_if = "Option::is_none")]
    pub replay_gain: Option<Box<ReplayGain>>,
    #[serde(rename = "explicitStatus", skip_serializing_if = "Option::is_none")]
    pub explicit_status: Option<ExplicitStatus>,
    #[serde(rename = "works", skip_serializing_if = "Option::is_none")]
    pub works: Option<Vec<Work>>,
    #[serde(rename = "movements", skip_serializing_if = "Option::is_none")]
    pub movements: Option<Vec<Movement>>,
    #[serde(rename = "groupings", skip_serializing_if = "Option::is_none")]
    pub groupings: Option<Vec<String>>,
}

#[derive(Clone, Default, Debug, PartialEq, Serialize)]
pub struct Contributor {
    #[serde(rename = "role")]
    pub role: String,
    #[serde(rename = "subRole", skip_serializing_if = "Option::is_none")]
    pub sub_role: Option<String>,
    #[serde(rename = "artist")]
    pub artist: Box<ArtistId3>,
}

#[derive(Clone, Default, Debug, PartialEq, Serialize)]
pub struct Directory {
    #[serde(rename = "id")]
    pub id: String,
    #[serde(rename = "parent", skip_serializing_if = "Option::is_none")]
    pub parent: Option<String>,
    #[serde(rename = "name")]
    pub name: String,
    #[serde(rename = "starred", skip_serializing_if = "Option::is_none")]
    pub starred: Option<chrono::DateTime<chrono::FixedOffset>>,
    #[serde(rename = "userRating", skip_serializing_if = "Option::is_none")]
    pub user_rating: Option<i32>,
    #[serde(rename = "averageRating", skip_serializing_if = "Option::is_none")]
    pub average_rating: Option<f64>,
    #[serde(rename = "playCount", skip_serializing_if = "Option::is_none")]
    pub play_count: Option<i32>,
    #[serde(rename = "child", skip_serializing_if = "Option::is_none")]
    pub child: Option<Vec<Child>>,
}

#[derive(Clone, Default, Debug, PartialEq, Serialize)]
pub struct DiscTitle {
    #[serde(rename = "disc")]
    pub disc: i32,
    #[serde(rename = "title")]
    pub title: String,
    #[serde(rename = "coverArt", skip_serializing_if = "Option::is_none")]
    pub cover_art: Option<String>,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq, Ord, PartialOrd, Hash, Serialize, Default)]
pub enum ExplicitStatus {
    #[default]
    #[serde(rename = "clean")]
    Clean,
    #[serde(rename = "explicit")]
    Explicit,
    #[serde(rename = "")]
    Empty,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq, Ord, PartialOrd, Hash, Serialize, Default)]
pub enum GenericMediaType {
    #[default]
    #[serde(rename = "music")]
    Music,
    #[serde(rename = "video")]
    Video,
    #[serde(rename = "podcast")]
    Podcast,
    #[serde(rename = "audiobook")]
    Audiobook,
}

#[derive(Clone, Default, Debug, PartialEq, Serialize)]
pub struct Genre {
    #[serde(rename = "value")]
    pub value: String,
    #[serde(rename = "songCount")]
    pub song_count: i32,
    #[serde(rename = "albumCount")]
    pub album_count: i32,
}

#[derive(Clone, Default, Debug, PartialEq, Serialize)]
pub struct Index {
    #[serde(rename = "name")]
    pub name: String,
    #[serde(rename = "artist", skip_serializing_if = "Option::is_none")]
    pub artist: Option<Vec<Artist>>,
}

#[derive(Clone, Default, Debug, PartialEq, Serialize)]
pub struct IndexId3 {
    #[serde(rename = "name")]
    pub name: String,
    #[serde(rename = "artist", skip_serializing_if = "Option::is_none")]
    pub artist: Option<Vec<ArtistId3>>,
}

#[derive(Clone, Default, Debug, PartialEq, Serialize)]
pub struct Indexes {
    #[serde(rename = "ignoredArticles")]
    pub ignored_articles: String,
    #[serde(rename = "lastModified")]
    pub last_modified: i32,
    #[serde(rename = "shortcut", skip_serializing_if = "Option::is_none")]
    pub shortcut: Option<Vec<Artist>>,
    #[serde(rename = "child", skip_serializing_if = "Option::is_none")]
    pub child: Option<Vec<Child>>,
    #[serde(rename = "index", skip_serializing_if = "Option::is_none")]
    pub index: Option<Vec<Index>>,
}

#[derive(Clone, Default, Debug, PartialEq, Serialize)]
pub struct ItemDate {
    #[serde(rename = "year", skip_serializing_if = "Option::is_none")]
    pub year: Option<i32>,
    #[serde(rename = "month", skip_serializing_if = "Option::is_none")]
    pub month: Option<i32>,
    #[serde(rename = "day", skip_serializing_if = "Option::is_none")]
    pub day: Option<i32>,
}

#[derive(Clone, Default, Debug, PartialEq, Serialize)]
pub struct ItemGenre {
    #[serde(rename = "name")]
    pub name: String,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq, Ord, PartialOrd, Hash, Serialize, Default)]
pub enum MediaType {
    #[default]
    #[serde(rename = "song")]
    Song,
    #[serde(rename = "album")]
    Album,
    #[serde(rename = "artist")]
    Artist,
}

#[derive(Clone, Default, Debug, PartialEq, Serialize)]
pub struct Movement {
    #[serde(rename = "name")]
    pub name: String,
    #[serde(rename = "number", skip_serializing_if = "Option::is_none")]
    pub number: Option<i32>,
    #[serde(rename = "count", skip_serializing_if = "Option::is_none")]
    pub count: Option<i32>,
}

#[derive(Clone, Default, Debug, PartialEq, Serialize)]
pub struct MusicFolder {
    #[serde(rename = "id")]
    pub id: i32,
    #[serde(rename = "name", skip_serializing_if = "Option::is_none")]
    pub name: Option<String>,
}

#[derive(Clone, Default, Debug, PartialEq, Serialize)]
pub struct NowPlayingEntry {
    #[serde(rename = "id")]
    pub id: String,
    #[serde(rename = "parent", skip_serializing_if = "Option::is_none")]
    pub parent: Option<String>,
    #[serde(rename = "isDir")]
    pub is_dir: bool,
    #[serde(rename = "title")]
    pub title: String,
    #[serde(rename = "album", skip_serializing_if = "Option::is_none")]
    pub album: Option<String>,
    #[serde(rename = "artist", skip_serializing_if = "Option::is_none")]
    pub artist: Option<String>,
    #[serde(rename = "track", skip_serializing_if = "Option::is_none")]
    pub track: Option<i32>,
    #[serde(rename = "year", skip_serializing_if = "Option::is_none")]
    pub year: Option<i32>,
    #[serde(rename = "genre", skip_serializing_if = "Option::is_none")]
    pub genre: Option<String>,
    #[serde(rename = "coverArt", skip_serializing_if = "Option::is_none")]
    pub cover_art: Option<String>,
    #[serde(rename = "size", skip_serializing_if = "Option::is_none")]
    pub size: Option<i32>,
    #[serde(rename = "contentType", skip_serializing_if = "Option::is_none")]
    pub content_type: Option<String>,
    #[serde(rename = "suffix", skip_serializing_if = "Option::is_none")]
    pub suffix: Option<String>,
    #[serde(
        rename = "transcodedContentType",
        skip_serializing_if = "Option::is_none"
    )]
    pub transcoded_content_type: Option<String>,
    #[serde(rename = "transcodedSuffix", skip_serializing_if = "Option::is_none")]
    pub transcoded_suffix: Option<String>,
    #[serde(rename = "duration", skip_serializing_if = "Option::is_none")]
    pub duration: Option<i32>,
    #[serde(rename = "bitRate", skip_serializing_if = "Option::is_none")]
    pub bit_rate: Option<i32>,
    #[serde(rename = "bitDepth", skip_serializing_if = "Option::is_none")]
    pub bit_depth: Option<i32>,
    #[serde(rename = "samplingRate", skip_serializing_if = "Option::is_none")]
    pub sampling_rate: Option<i32>,
    #[serde(rename = "channelCount", skip_serializing_if = "Option::is_none")]
    pub channel_count: Option<i32>,
    #[serde(rename = "path", skip_serializing_if = "Option::is_none")]
    pub path: Option<String>,
    #[serde(rename = "isVideo", skip_serializing_if = "Option::is_none")]
    pub is_video: Option<bool>,
    #[serde(rename = "userRating", skip_serializing_if = "Option::is_none")]
    pub user_rating: Option<i32>,
    #[serde(rename = "averageRating", skip_serializing_if = "Option::is_none")]
    pub average_rating: Option<f64>,
    #[serde(rename = "playCount", skip_serializing_if = "Option::is_none")]
    pub play_count: Option<i32>,
    #[serde(rename = "discNumber", skip_serializing_if = "Option::is_none")]
    pub disc_number: Option<i32>,
    #[serde(rename = "created", skip_serializing_if = "Option::is_none")]
    pub created: Option<chrono::DateTime<chrono::FixedOffset>>,
    #[serde(rename = "starred", skip_serializing_if = "Option::is_none")]
    pub starred: Option<chrono::DateTime<chrono::FixedOffset>>,
    #[serde(rename = "albumId", skip_serializing_if = "Option::is_none")]
    pub album_id: Option<String>,
    #[serde(rename = "artistId", skip_serializing_if = "Option::is_none")]
    pub artist_id: Option<String>,
    #[serde(rename = "type", skip_serializing_if = "Option::is_none")]
    pub r#type: Option<GenericMediaType>,
    #[serde(rename = "mediaType", skip_serializing_if = "Option::is_none")]
    pub media_type: Option<MediaType>,
    #[serde(rename = "bookmarkPosition", skip_serializing_if = "Option::is_none")]
    pub bookmark_position: Option<i32>,
    #[serde(rename = "originalWidth", skip_serializing_if = "Option::is_none")]
    pub original_width: Option<i32>,
    #[serde(rename = "originalHeight", skip_serializing_if = "Option::is_none")]
    pub original_height: Option<i32>,
    #[serde(rename = "played", skip_serializing_if = "Option::is_none")]
    pub played: Option<chrono::DateTime<chrono::FixedOffset>>,
    #[serde(rename = "bpm", skip_serializing_if = "Option::is_none")]
    pub bpm: Option<i32>,
    #[serde(rename = "comment", skip_serializing_if = "Option::is_none")]
    pub comment: Option<String>,
    #[serde(rename = "sortName", skip_serializing_if = "Option::is_none")]
    pub sort_name: Option<String>,
    #[serde(rename = "musicBrainzId", skip_serializing_if = "Option::is_none")]
    pub music_brainz_id: Option<String>,
    #[serde(rename = "isrc", skip_serializing_if = "Option::is_none")]
    pub isrc: Option<Vec<String>>,
    #[serde(rename = "genres", skip_serializing_if = "Option::is_none")]
    pub genres: Option<Vec<ItemGenre>>,
    #[serde(rename = "artists", skip_serializing_if = "Option::is_none")]
    pub artists: Option<Vec<ArtistId3>>,
    #[serde(rename = "displayArtist", skip_serializing_if = "Option::is_none")]
    pub display_artist: Option<String>,
    #[serde(rename = "albumArtists", skip_serializing_if = "Option::is_none")]
    pub album_artists: Option<Vec<ArtistId3>>,
    #[serde(rename = "displayAlbumArtist", skip_serializing_if = "Option::is_none")]
    pub display_album_artist: Option<String>,
    #[serde(rename = "contributors", skip_serializing_if = "Option::is_none")]
    pub contributors: Option<Vec<Contributor>>,
    #[serde(rename = "displayComposer", skip_serializing_if = "Option::is_none")]
    pub display_composer: Option<String>,
    #[serde(rename = "moods", skip_serializing_if = "Option::is_none")]
    pub moods: Option<Vec<String>>,
    #[serde(rename = "replayGain", skip_serializing_if = "Option::is_none")]
    pub replay_gain: Option<Box<ReplayGain>>,
    #[serde(rename = "explicitStatus", skip_serializing_if = "Option::is_none")]
    pub explicit_status: Option<ExplicitStatus>,
    #[serde(rename = "works", skip_serializing_if = "Option::is_none")]
    pub works: Option<Vec<Work>>,
    #[serde(rename = "movements", skip_serializing_if = "Option::is_none")]
    pub movements: Option<Vec<Movement>>,
    #[serde(rename = "groupings", skip_serializing_if = "Option::is_none")]
    pub groupings: Option<Vec<String>>,
    #[serde(rename = "username")]
    pub username: String,
    #[serde(rename = "minutesAgo")]
    pub minutes_ago: i32,
    #[serde(rename = "playerId")]
    pub player_id: i32,
    #[serde(rename = "playerName", skip_serializing_if = "Option::is_none")]
    pub player_name: Option<String>,
    #[serde(rename = "state", skip_serializing_if = "Option::is_none")]
    pub state: Option<State>,
    #[serde(rename = "positionMs", skip_serializing_if = "Option::is_none")]
    pub position_ms: Option<i32>,
    #[serde(rename = "playbackRate", skip_serializing_if = "Option::is_none")]
    pub playback_rate: Option<f32>,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq, Ord, PartialOrd, Hash, Serialize, Default)]
pub enum State {
    #[default]
    #[serde(rename = "starting")]
    Starting,
    #[serde(rename = "playing")]
    Playing,
    #[serde(rename = "paused")]
    Paused,
    #[serde(rename = "stopped")]
    Stopped,
}

#[derive(Clone, Default, Debug, PartialEq, Serialize)]
pub struct PlayQueue {
    #[serde(rename = "current", skip_serializing_if = "Option::is_none")]
    pub current: Option<String>,
    #[serde(rename = "position", skip_serializing_if = "Option::is_none")]
    pub position: Option<i32>,
    #[serde(rename = "username")]
    pub username: String,
    #[serde(rename = "changed")]
    pub changed: chrono::DateTime<chrono::FixedOffset>,
    #[serde(rename = "changedBy")]
    pub changed_by: String,
    #[serde(rename = "entry", skip_serializing_if = "Option::is_none")]
    pub entry: Option<Vec<Child>>,
}

#[derive(Clone, Default, Debug, PartialEq, Serialize)]
pub struct PlayQueueByIndex {
    #[serde(rename = "currentIndex", skip_serializing_if = "Option::is_none")]
    pub current_index: Option<i32>,
    #[serde(rename = "position", skip_serializing_if = "Option::is_none")]
    pub position: Option<i32>,
    #[serde(rename = "username")]
    pub username: String,
    #[serde(rename = "changed")]
    pub changed: chrono::DateTime<chrono::FixedOffset>,
    #[serde(rename = "changedBy")]
    pub changed_by: String,
    #[serde(rename = "entry", skip_serializing_if = "Option::is_none")]
    pub entry: Option<Vec<Child>>,
}

#[derive(Clone, Default, Debug, PartialEq, Serialize)]
pub struct Playlist {
    #[serde(rename = "id")]
    pub id: String,
    #[serde(rename = "name")]
    pub name: String,
    #[serde(rename = "comment", skip_serializing_if = "Option::is_none")]
    pub comment: Option<String>,
    #[serde(rename = "owner", skip_serializing_if = "Option::is_none")]
    pub owner: Option<String>,
    #[serde(rename = "public", skip_serializing_if = "Option::is_none")]
    pub public: Option<bool>,
    #[serde(rename = "songCount")]
    pub song_count: i32,
    #[serde(rename = "duration")]
    pub duration: i32,
    #[serde(rename = "created")]
    pub created: chrono::DateTime<chrono::FixedOffset>,
    #[serde(rename = "changed")]
    pub changed: chrono::DateTime<chrono::FixedOffset>,
    #[serde(rename = "coverArt", skip_serializing_if = "Option::is_none")]
    pub cover_art: Option<String>,
    #[serde(rename = "allowedUser", skip_serializing_if = "Option::is_none")]
    pub allowed_user: Option<Vec<String>>,
    #[serde(rename = "readonly", skip_serializing_if = "Option::is_none")]
    pub readonly: Option<bool>,
    #[serde(rename = "validUntil", skip_serializing_if = "Option::is_none")]
    pub valid_until: Option<chrono::DateTime<chrono::FixedOffset>>,
}

#[derive(Clone, Default, Debug, PartialEq, Serialize)]
pub struct PlaylistWithSongs {
    #[serde(rename = "id")]
    pub id: String,
    #[serde(rename = "name")]
    pub name: String,
    #[serde(rename = "comment", skip_serializing_if = "Option::is_none")]
    pub comment: Option<String>,
    #[serde(rename = "owner", skip_serializing_if = "Option::is_none")]
    pub owner: Option<String>,
    #[serde(rename = "public", skip_serializing_if = "Option::is_none")]
    pub public: Option<bool>,
    #[serde(rename = "songCount")]
    pub song_count: i32,
    #[serde(rename = "duration")]
    pub duration: i32,
    #[serde(rename = "created")]
    pub created: chrono::DateTime<chrono::FixedOffset>,
    #[serde(rename = "changed")]
    pub changed: chrono::DateTime<chrono::FixedOffset>,
    #[serde(rename = "coverArt", skip_serializing_if = "Option::is_none")]
    pub cover_art: Option<String>,
    #[serde(rename = "allowedUser", skip_serializing_if = "Option::is_none")]
    pub allowed_user: Option<Vec<String>>,
    #[serde(rename = "readonly", skip_serializing_if = "Option::is_none")]
    pub readonly: Option<bool>,
    #[serde(rename = "validUntil", skip_serializing_if = "Option::is_none")]
    pub valid_until: Option<chrono::DateTime<chrono::FixedOffset>>,
    #[serde(rename = "entry", skip_serializing_if = "Option::is_none")]
    pub entry: Option<Vec<Child>>,
}

#[derive(Clone, Default, Debug, PartialEq, Serialize)]
pub struct RecordLabel {
    #[serde(rename = "name")]
    pub name: String,
}

#[derive(Clone, Default, Debug, PartialEq, Serialize)]
pub struct ReplayGain {
    #[serde(rename = "trackGain", skip_serializing_if = "Option::is_none")]
    pub track_gain: Option<f64>,
    #[serde(rename = "albumGain", skip_serializing_if = "Option::is_none")]
    pub album_gain: Option<f64>,
    #[serde(rename = "trackPeak", skip_serializing_if = "Option::is_none")]
    pub track_peak: Option<f64>,
    #[serde(rename = "albumPeak", skip_serializing_if = "Option::is_none")]
    pub album_peak: Option<f64>,
    #[serde(rename = "baseGain", skip_serializing_if = "Option::is_none")]
    pub base_gain: Option<f64>,
    #[serde(rename = "fallbackGain", skip_serializing_if = "Option::is_none")]
    pub fallback_gain: Option<f64>,
}

#[derive(Clone, Default, Debug, PartialEq, Serialize)]
pub struct SimilarSongs {
    #[serde(rename = "song", skip_serializing_if = "Option::is_none")]
    pub song: Option<Vec<Child>>,
}

#[derive(Clone, Default, Debug, PartialEq, Serialize)]
pub struct SimilarSongs2 {
    #[serde(rename = "song", skip_serializing_if = "Option::is_none")]
    pub song: Option<Vec<Child>>,
}

#[derive(Clone, Default, Debug, PartialEq, Serialize)]
pub struct StreamDetails {
    #[serde(rename = "protocol")]
    pub protocol: Protocol,
    #[serde(rename = "container")]
    pub container: String,
    #[serde(rename = "codec")]
    pub codec: String,
    #[serde(rename = "audioChannels", skip_serializing_if = "Option::is_none")]
    pub audio_channels: Option<i32>,
    #[serde(rename = "audioBitrate", skip_serializing_if = "Option::is_none")]
    pub audio_bitrate: Option<i32>,
    #[serde(rename = "audioProfile", skip_serializing_if = "Option::is_none")]
    pub audio_profile: Option<String>,
    #[serde(rename = "audioSamplerate", skip_serializing_if = "Option::is_none")]
    pub audio_samplerate: Option<i32>,
    #[serde(rename = "audioBitdepth", skip_serializing_if = "Option::is_none")]
    pub audio_bitdepth: Option<i32>,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq, Ord, PartialOrd, Hash, Serialize, Default)]
pub enum Protocol {
    #[default]
    #[serde(rename = "http")]
    Http,
    #[serde(rename = "hls")]
    Hls,
}

#[derive(Clone, Default, Debug, PartialEq, Serialize)]
pub struct TopSongs {
    #[serde(rename = "song", skip_serializing_if = "Option::is_none")]
    pub song: Option<Vec<Child>>,
}

#[derive(Clone, Default, Debug, PartialEq, Serialize)]
pub struct TranscodeDecision {
    #[serde(rename = "canDirectPlay")]
    pub can_direct_play: bool,
    #[serde(rename = "canTranscode")]
    pub can_transcode: bool,
    #[serde(rename = "transcodeReason", skip_serializing_if = "Option::is_none")]
    pub transcode_reason: Option<Vec<String>>,
    #[serde(rename = "errorReason", skip_serializing_if = "Option::is_none")]
    pub error_reason: Option<String>,
    #[serde(rename = "transcodeParams", skip_serializing_if = "Option::is_none")]
    pub transcode_params: Option<String>,
    #[serde(rename = "sourceStream", skip_serializing_if = "Option::is_none")]
    pub source_stream: Option<Box<StreamDetails>>,
    #[serde(rename = "transcodeStream", skip_serializing_if = "Option::is_none")]
    pub transcode_stream: Option<Box<StreamDetails>>,
}

#[derive(Clone, Default, Debug, PartialEq, Serialize)]
pub struct Work {
    #[serde(rename = "name")]
    pub name: String,
    #[serde(rename = "musicBrainzId", skip_serializing_if = "Option::is_none")]
    pub music_brainz_id: Option<String>,
}
