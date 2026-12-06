use std::{
    fmt::{self, Display},
    str::FromStr,
};

use uuid::Uuid;

use super::{TrackId, ValidationError, text::optional};

const MAX_NAME: usize = 500;
const MAX_COMMENT: usize = 2000;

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

#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct PlaylistEntryId(Uuid);

impl PlaylistEntryId {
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

impl Default for PlaylistEntryId {
    fn default() -> Self {
        Self::new()
    }
}

impl Display for PlaylistEntryId {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(formatter, "{}", self.0)
    }
}

impl FromStr for PlaylistEntryId {
    type Err = uuid::Error;

    fn from_str(value: &str) -> Result<Self, Self::Err> {
        Ok(Self(Uuid::parse_str(value)?))
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Playlist {
    id: PlaylistId,
    owner_id: Uuid,
    owner_username: String,
    name: String,
    comment: Option<String>,
    public: bool,
    revision: i64,
    created_at: chrono::DateTime<chrono::Utc>,
    updated_at: chrono::DateTime<chrono::Utc>,
    track_count: u32,
    duration_ms: u64,
    curation: PlaylistCuration,
}

/// How a curated (system-maintained) playlist presents itself to clients.
///
/// Plain user playlists carry the default: editable, no expiry, no folder.
/// The values are owned by whichever feature curates the playlist; the
/// library only reads them so facades can describe the playlist faithfully.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct PlaylistCuration {
    pub readonly: bool,
    pub valid_until: Option<chrono::DateTime<chrono::Utc>>,
    pub folder: Option<String>,
    /// Bumped by the curator when the playlist's own artwork changes.
    pub artwork_revision: i64,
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

impl Playlist {
    #[allow(clippy::too_many_arguments)]
    pub fn new(
        id: PlaylistId,
        owner_id: Uuid,
        owner_username: String,
        name: String,
        comment: Option<String>,
        public: bool,
        revision: i64,
        created_at: chrono::DateTime<chrono::Utc>,
        updated_at: chrono::DateTime<chrono::Utc>,
        track_count: u32,
        duration_ms: u64,
    ) -> Result<Self, ValidationError> {
        Ok(Self {
            id,
            owner_id,
            owner_username,
            name: Self::validated_name(&name)?,
            comment: Self::validated_comment(comment.as_deref())?,
            public,
            revision,
            created_at,
            updated_at,
            track_count,
            duration_ms,
            curation: PlaylistCuration::default(),
        })
    }

    pub fn with_curation(mut self, curation: PlaylistCuration) -> Self {
        self.curation = curation;
        self
    }

    pub fn validated_name(name: &str) -> Result<String, ValidationError> {
        let name = name.trim().to_owned();
        if name.is_empty() {
            return Err(ValidationError::Empty { field: "name" });
        }
        if name.chars().count() > MAX_NAME {
            return Err(ValidationError::TooLong { field: "name" });
        }

        Ok(name)
    }

    pub fn validated_comment(comment: Option<&str>) -> Result<Option<String>, ValidationError> {
        optional("comment", comment.map(str::to_owned), MAX_COMMENT)
    }

    pub fn id(&self) -> &PlaylistId {
        &self.id
    }

    pub fn owner_id(&self) -> Uuid {
        self.owner_id
    }

    pub fn owner_username(&self) -> &str {
        &self.owner_username
    }

    pub fn name(&self) -> &str {
        &self.name
    }

    pub fn comment(&self) -> Option<&str> {
        self.comment.as_deref()
    }

    pub fn is_public(&self) -> bool {
        self.public
    }

    pub fn revision(&self) -> i64 {
        self.revision
    }

    pub fn created_at(&self) -> chrono::DateTime<chrono::Utc> {
        self.created_at
    }

    pub fn updated_at(&self) -> chrono::DateTime<chrono::Utc> {
        self.updated_at
    }

    pub fn track_count(&self) -> u32 {
        self.track_count
    }

    pub fn duration_ms(&self) -> u64 {
        self.duration_ms
    }

    pub fn is_readonly(&self) -> bool {
        self.curation.readonly
    }

    pub fn valid_until(&self) -> Option<chrono::DateTime<chrono::Utc>> {
        self.curation.valid_until
    }

    pub fn folder(&self) -> Option<&str> {
        self.curation.folder.as_deref()
    }

    /// Changes whenever the cover may change: on every edit (the tracks a
    /// mosaic is drawn from) and whenever the curator replaces the artwork.
    pub fn cover_revision(&self) -> i64 {
        self.revision.saturating_add(self.curation.artwork_revision)
    }
}

const MAX_SEARCH: usize = 200;

/// A validated, case-folded playlist search term matched against a
/// playlist's name, comment, and curation tags.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PlaylistSearch(String);

impl PlaylistSearch {
    pub fn new(raw: &str) -> Result<Self, ValidationError> {
        let term = raw.trim().to_lowercase();
        if term.is_empty() {
            return Err(ValidationError::Empty { field: "q" });
        }
        if term.chars().count() > MAX_SEARCH {
            return Err(ValidationError::TooLong { field: "q" });
        }

        Ok(Self(term))
    }

    pub fn as_str(&self) -> &str {
        &self.0
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum PlaylistOrder {
    #[default]
    Name,
    UpdatedAt,
    Duration,
    Owner,
    Public,
    TrackCount,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PlaylistOccurrence {
    entry_id: PlaylistEntryId,
    position: u32,
    track_id: TrackId,
}

impl PlaylistOccurrence {
    pub fn new(entry_id: PlaylistEntryId, position: u32, track_id: TrackId) -> Self {
        Self {
            entry_id,
            position,
            track_id,
        }
    }

    pub fn entry_id(&self) -> &PlaylistEntryId {
        &self.entry_id
    }

    pub fn position(&self) -> u32 {
        self.position
    }

    pub fn track_id(&self) -> &TrackId {
        &self.track_id
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum OccurrenceSelector {
    Entry(PlaylistEntryId),
    Index(u32),
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum MoveTarget {
    Start,
    End,
    Before(u32),
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub enum CommentPatch {
    #[default]
    Keep,
    Set(Option<String>),
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct PlaylistMetadataPatch {
    pub name: Option<String>,
    pub comment: CommentPatch,
    pub public: Option<bool>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum PlaylistEntryChange {
    Unchanged,
    Replace(Vec<TrackId>),
    Apply {
        removals: Vec<OccurrenceSelector>,
        additions: Vec<TrackId>,
    },
    Move {
        selector: OccurrenceSelector,
        target: MoveTarget,
    },
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PlaylistWrite {
    pub principal: Uuid,
    pub playlist_id: PlaylistId,
    pub expected_revision: Option<i64>,
    pub metadata: PlaylistMetadataPatch,
    pub entries: PlaylistEntryChange,
}

#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum PlaylistEntryError {
    #[error("track {track_id} is not in the library")]
    UnknownTrack { track_id: TrackId },
    #[error("entry {entry_id} is not in the playlist")]
    UnknownEntry { entry_id: PlaylistEntryId },
    #[error("playlist position {index} does not exist")]
    IndexOutOfRange { index: u32 },
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum PlaylistWriteOutcome {
    Applied(Playlist),
    Missing,
    RevisionConflict { current_revision: i64 },
    Rejected(PlaylistEntryError),
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn search_terms_are_trimmed_case_folded_and_bounded() {
        assert_eq!(
            PlaylistSearch::new("  WorkOut ").unwrap().as_str(),
            "workout"
        );
        assert!(matches!(
            PlaylistSearch::new("   "),
            Err(ValidationError::Empty { field: "q" })
        ));
        assert!(matches!(
            PlaylistSearch::new(&"a".repeat(MAX_SEARCH + 1)),
            Err(ValidationError::TooLong { field: "q" })
        ));
        assert!(PlaylistSearch::new(&"a".repeat(MAX_SEARCH)).is_ok());
    }

    #[test]
    fn playlists_default_to_uncurated_and_expose_their_curation() {
        let now = chrono::DateTime::from_timestamp(1_700_000_000, 0).unwrap();
        let playlist = Playlist::new(
            PlaylistId::new(),
            Uuid::now_v7(),
            "tester".to_owned(),
            "Gym Music".to_owned(),
            None,
            true,
            0,
            now,
            now,
            0,
            0,
        )
        .unwrap();

        assert!(!playlist.is_readonly());
        assert_eq!(playlist.valid_until(), None);
        assert_eq!(playlist.folder(), None);

        let curated = playlist.with_curation(PlaylistCuration {
            readonly: true,
            valid_until: Some(now),
            folder: Some("Moods".to_owned()),
            artwork_revision: 2,
        });
        assert!(curated.is_readonly());
        assert_eq!(curated.cover_revision(), curated.revision() + 2);
        assert_eq!(curated.valid_until(), Some(now));
        assert_eq!(curated.folder(), Some("Moods"));
    }
}
