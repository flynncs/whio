//! the worker binary, run as a real process against a disposable database.

#[cfg(feature = "postgres-integration")]
mod support;

#[cfg(feature = "postgres-integration")]
mod managed_playlist_refresh;
#[cfg(feature = "postgres-integration")]
mod worker_playlists;
