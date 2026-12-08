//! the identifiers other features use to point at a playlist. the playlists
//! themselves live in `features::playlists`.

use std::{
    fmt::{self, Display},
    str::FromStr,
};

use uuid::Uuid;

use super::TrackId;

#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct PlaylistId(Uuid);

impl PlaylistId {
    pub fn new() -> Self {
        Self(Uuid::now_v7())
    }

    pub fn from_uuid(value: Uuid) -> Self {
        Self(value)
    }

    pub fn as_uuid(&self) -> &Uuid {
        &self.0
    }
}

impl Default for PlaylistId {
    fn default() -> Self {
        Self::new()
    }
}

impl Display for PlaylistId {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(formatter, "{}", self.0)
    }
}

impl FromStr for PlaylistId {
    type Err = uuid::Error;

    fn from_str(value: &str) -> Result<Self, Self::Err> {
        Ok(Self(Uuid::parse_str(value)?))
    }
}

/// What a playlist's cover is made from: the curator's artwork reference
/// when there is one, otherwise the covers of its first tracks, at most one
/// track per album, in playlist order.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PlaylistCoverSource {
    pub cover_revision: i64,
    pub reference: Option<String>,
    pub tracks: Vec<TrackId>,
}
