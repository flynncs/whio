use axum::{
    Json,
    response::{IntoResponse, Response},
};
use serde::Serialize;
use serde_json::{Value, json};

use super::models;

pub(crate) const SUBSONIC_API_VERSION: &str = "1.16.1";
pub(crate) const INDEX_BASED_QUEUE_EXTENSION: &str = "indexBasedQueue";
pub(crate) const PLAYBACK_REPORT_EXTENSION: &str = "playbackReport";
pub(crate) const SONG_LYRICS_EXTENSION: &str = "songLyrics";
pub(crate) const TRANSCODE_OFFSET_EXTENSION: &str = "transcodeOffset";
pub(crate) const TRANSCODING_EXTENSION: &str = "transcoding";
const SERVER_TYPE: &str = "whio";

#[derive(Clone, Copy, Debug)]
pub(crate) struct SubsonicFailure {
    pub(crate) code: i32,
}

fn ok_with(extra: Option<(&str, Value)>) -> Value {
    let mut body = serde_json::Map::new();
    body.insert("status".to_owned(), json!("ok"));
    body.insert("version".to_owned(), json!(SUBSONIC_API_VERSION));
    body.insert("type".to_owned(), json!(SERVER_TYPE));
    body.insert("serverVersion".to_owned(), json!(env!("CARGO_PKG_VERSION")));
    body.insert("openSubsonic".to_owned(), json!(true));
    if let Some((key, value)) = extra {
        body.insert(key.to_owned(), value);
    }
    json!({ "subsonic-response": body })
}

fn ok_field(key: &str, value: impl Serialize) -> Value {
    ok_with(Some((
        key,
        serde_json::to_value(value).expect("subsonic response serialization"),
    )))
}

pub(crate) fn failed_response(code: models::error::Code, message: &str) -> Response {
    let mut response = Json(failed_envelope(code, message)).into_response();
    response
        .extensions_mut()
        .insert(SubsonicFailure { code: code as i32 });
    response
}

pub(crate) fn ok_envelope() -> Value {
    ok_with(None)
}

pub(crate) fn failed_envelope(code: models::error::Code, message: &str) -> Value {
    json!({
        "subsonic-response": {
            "status": "failed",
            "version": SUBSONIC_API_VERSION,
            "type": SERVER_TYPE,
            "serverVersion": env!("CARGO_PKG_VERSION"),
            "openSubsonic": true,
            "error": {
                "code": code as i32,
                "message": message,
            }
        }
    })
}

pub(crate) fn extensions_envelope(can_transcode: bool) -> Value {
    let mut exts = vec![
        json!({ "name": INDEX_BASED_QUEUE_EXTENSION, "versions": [1] }),
        json!({ "name": PLAYBACK_REPORT_EXTENSION, "versions": [1] }),
        json!({ "name": SONG_LYRICS_EXTENSION, "versions": [1] }),
    ];
    if can_transcode {
        exts.push(json!({ "name": TRANSCODE_OFFSET_EXTENSION, "versions": [1] }));
        exts.push(json!({ "name": TRANSCODING_EXTENSION, "versions": [1] }));
    }
    ok_field("openSubsonicExtensions", exts)
}

pub(crate) fn now_playing_envelope(entries: Vec<models::NowPlayingEntry>) -> Value {
    ok_field("nowPlaying", json!({ "entry": entries }))
}

pub(crate) fn user_envelope(user: &whio::auth::users::service::DirectoryUser) -> Value {
    ok_field(
        "user",
        json!({
            "username": user.username,
            "scrobblingEnabled": false,
            "adminRole": user.role.is_admin(),
            "settingsRole": false,
            "downloadRole": false,
            "uploadRole": false,
            "playlistRole": true,
            "coverArtRole": true,
            "commentRole": false,
            "podcastRole": false,
            "streamRole": true,
            "jukeboxRole": false,
            "shareRole": false,
            "videoConversionRole": false,
            "folder": [1],
        }),
    )
}

pub(crate) fn search3_envelope(result: super::service::SearchResult) -> Value {
    ok_field(
        "searchResult3",
        json!({
            "artist": result.artists,
            "album": result.albums,
            "song": result.songs,
        }),
    )
}

pub(crate) fn album_list2_envelope(albums: Vec<models::AlbumId3>) -> Value {
    ok_field("albumList2", json!({ "album": albums }))
}

pub(crate) fn album_envelope(album: models::AlbumId3WithSongs) -> Value {
    ok_field("album", album)
}

pub(crate) fn song_envelope(song: models::Child) -> Value {
    ok_field("song", song)
}

pub(crate) fn artists_envelope(indexes: Vec<models::IndexId3>) -> Value {
    ok_field(
        "artists",
        json!({ "ignoredArticles": "", "index": indexes }),
    )
}

pub(crate) fn artist_envelope(artist: models::ArtistWithAlbumsId3) -> Value {
    ok_field("artist", artist)
}

pub(crate) fn artist_info_envelope(info: models::ArtistInfo) -> Value {
    ok_field("artistInfo", info)
}

pub(crate) fn artist_info2_envelope(info: models::ArtistInfo2) -> Value {
    ok_field("artistInfo2", info)
}

pub(crate) fn similar_songs_envelope(songs: models::SimilarSongs) -> Value {
    ok_field("similarSongs", songs)
}

pub(crate) fn similar_songs2_envelope(songs: models::SimilarSongs2) -> Value {
    ok_field("similarSongs2", songs)
}

pub(crate) fn top_songs_envelope(songs: models::TopSongs) -> Value {
    ok_field("topSongs", songs)
}

pub(crate) fn scan_status_envelope(status: &whio::library::library::ScanStatus) -> Value {
    ok_field(
        "scanStatus",
        json!({ "scanning": status.scanning, "count": status.count as i32 }),
    )
}

pub(crate) fn start_scan_envelope(status: &whio::library::library::ScanStatus) -> Value {
    scan_status_envelope(status)
}

pub(crate) fn starred2_envelope(result: super::service::StarredResult) -> Value {
    ok_field(
        "starred2",
        json!({
            "artist": result.artists,
            "album": result.albums,
            "song": result.songs,
        }),
    )
}

pub(crate) fn playlists_envelope(playlists: Vec<models::Playlist>) -> Value {
    ok_field("playlists", json!({ "playlist": playlists }))
}

pub(crate) fn playlist_envelope(playlist: models::PlaylistWithSongs) -> Value {
    ok_field("playlist", playlist)
}

pub(crate) fn create_playlist_envelope(playlist: models::PlaylistWithSongs) -> Value {
    ok_field("playlist", playlist)
}

pub(crate) fn genres_envelope(genres: Vec<models::Genre>) -> Value {
    ok_field("genres", json!({ "genre": genres }))
}

pub(crate) fn songs_by_genre_envelope(songs: Vec<models::Child>) -> Value {
    ok_field("songsByGenre", json!({ "song": songs }))
}

pub(crate) fn random_songs_envelope(songs: Vec<models::Child>) -> Value {
    ok_field("randomSongs", json!({ "song": songs }))
}

pub(crate) fn indexes_envelope(indexes: models::Indexes) -> Value {
    ok_field("indexes", indexes)
}

pub(crate) fn directory_envelope(directory: models::Directory) -> Value {
    ok_field("directory", directory)
}

pub(crate) fn play_queue_envelope(play_queue: models::PlayQueue) -> Value {
    ok_field("playQueue", play_queue)
}

pub(crate) fn play_queue_by_index_envelope(play_queue: models::PlayQueueByIndex) -> Value {
    ok_field("playQueueByIndex", play_queue)
}

pub(crate) fn music_folders_envelope(folders: Vec<models::MusicFolder>) -> Value {
    ok_field("musicFolders", json!({ "musicFolder": folders }))
}

pub(crate) fn license_envelope() -> Value {
    ok_field("license", json!({ "valid": true }))
}

pub(crate) fn bookmarks_envelope() -> Value {
    ok_field("bookmarks", json!({}))
}

pub(crate) fn shares_envelope() -> Value {
    ok_field("shares", json!({}))
}

pub(crate) fn internet_radio_stations_envelope() -> Value {
    ok_field("internetRadioStations", json!({}))
}

pub(crate) fn podcasts_envelope() -> Value {
    ok_field("podcasts", json!({}))
}

pub(crate) fn newest_podcasts_envelope() -> Value {
    ok_field("newestPodcasts", json!({}))
}

pub(crate) fn lyrics_by_song_id_envelope() -> Value {
    ok_field("lyricsList", json!({ "structuredLyrics": [] }))
}

pub(crate) fn transcode_decision_envelope(transcode_decision: models::TranscodeDecision) -> Value {
    ok_field("transcodeDecision", transcode_decision)
}
