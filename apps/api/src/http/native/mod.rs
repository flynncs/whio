//! the native json api under /api/v1 and /auth: request parsing, the
//! signed-in extractors, and mapping feature errors to responses. the
//! features themselves know nothing about http.

pub(crate) mod acquisition;
pub(crate) mod app_logins;
pub(crate) mod artist_info;
pub(crate) mod auth;
pub(crate) mod destinations;
pub(crate) mod errors;
pub(crate) mod hls;
pub(crate) mod library;
pub(crate) mod listens;
pub(crate) mod managed_playlists;
pub(crate) mod playback;
pub(crate) mod playback_errors;
pub(crate) mod playlist_admin;
pub(crate) mod playlists;
pub(crate) mod query_auth;
pub(crate) mod queue;
pub(crate) mod sessions;
