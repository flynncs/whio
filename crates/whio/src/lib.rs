pub mod acquisition;
pub mod auth;
pub mod core;
pub mod db;
pub mod discovery;
pub mod integrations;
pub mod library;
pub mod listens;
pub mod llm;
pub mod metadata;
pub mod oidc;
pub mod platform;
pub mod playback;
pub mod playlists;
pub mod queue;

#[derive(Debug, thiserror::Error)]
pub enum Error {
    #[error("{0}")]
    NotFound(String),
    #[error("{0}")]
    InvalidInput(String),
    #[error("{0}")]
    Conflict(String),
    #[error("unauthorized")]
    Unauthorized,
    #[error("forbidden")]
    Forbidden,
    #[error("{0}")]
    Unavailable(String),
    #[error("database error: {0}")]
    Database(#[from] sqlx::Error),
    #[error("{0}")]
    Internal(String),
}

pub type Result<T> = std::result::Result<T, Error>;
