macro_rules! define_uuid_id {
    ($($name:ident),+ $(,)?) => {
        $(
            #[derive(Debug, Clone, PartialEq, Eq, Hash)]
            pub struct $name(uuid::Uuid);

            impl $name {
                pub fn new() -> Self { Self(uuid::Uuid::now_v7()) }
                pub fn from_uuid(value: uuid::Uuid) -> Self { Self(value) }
                pub fn as_uuid(&self) -> &uuid::Uuid { &self.0 }
            }

            impl Default for $name {
                fn default() -> Self { Self::new() }
            }

            impl std::fmt::Display for $name {
                fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
                    write!(f, "{}", self.0)
                }
            }

            impl std::str::FromStr for $name {
                type Err = uuid::Error;
                fn from_str(value: &str) -> Result<Self, Self::Err> {
                    Ok(Self(uuid::Uuid::parse_str(value)?))
                }
            }
        )+
    };
}

macro_rules! define_str_enum {
    (
        $(#[$meta:meta])*
        pub enum $name:ident {
            $( $(#[$vmeta:meta])* $var:ident => $str:literal ),+ $(,)?
        }
    ) => {
        $(#[$meta])*
        pub enum $name {
            $( $(#[$vmeta])* $var ),+
        }

        impl $name {
            pub const ALL: [$name; 0 $(+ { let _ = $name::$var; 1 })+] = [$($name::$var),+];

            pub fn as_str(&self) -> &'static str {
                match self { $(Self::$var => $str),+ }
            }

            pub fn parse(value: &str) -> Option<Self> {
                match value { $($str => Some(Self::$var)),+, _ => None }
            }
        }
    };
}

macro_rules! define_filter_methods {
    (
        $struct:ident {
            $(
                copy $cfield:ident ($cwith:ident) : $cty:ty;
            )*
            $(
                opt_ref $rfield:ident ($rwith:ident) : $rty:ty;
            )*
        }
    ) => {
        impl $struct {
            pub fn new() -> Self { Self::default() }
            $(
                pub fn $cwith(mut self, value: $cty) -> Self { self.$cfield = value; self }
                pub fn $cfield(&self) -> $cty { self.$cfield }
            )*
            $(
                pub fn $rwith(mut self, value: Option<$rty>) -> Self { self.$rfield = value; self }
                pub fn $rfield(&self) -> Option<&$rty> { self.$rfield.as_ref() }
            )*
        }
    };
}

define_uuid_id!(AlbumId, ArtistId, TrackId, PlaylistId);

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PlaylistCoverSource {
    pub cover_revision: i64,
    pub reference: Option<String>,
    pub tracks: Vec<TrackId>,
}

mod album;
mod artist;
mod artwork;
mod dedup;
mod duplicate_report;
mod enrichment;
mod error;
mod metadata;
mod page;
mod provider_state;
mod query;
mod retention;
mod search;
mod source;
mod source_kind;
mod state;
pub mod text;
mod track;

pub use album::{
    Album, AlbumEntry, AlbumListFilter, AlbumListScope, AlbumMetadata, AlbumOrder, AlbumPage,
    AlbumSummary, AlbumTrack, DatePrecision, PartialDate,
};
pub use artist::{
    Artist, ArtistCredit, ArtistListFilter, ArtistPage, ArtistSort, ArtistSummary, CreditRole,
};
pub use artwork::ArtworkRef;
pub use dedup::{
    MATCHER_VERSION, MatchDecision, MatchRecord, MatchStatus, ParsedTitle, RecordingIndex,
    strict_recording_match,
};
pub use duplicate_report::{
    DuplicateCandidate, DuplicateSource, KeepReason, SplitArtist, SplitArtistRow,
};
pub use enrichment::{EnrichmentSubject, identity_revision};
pub use error::ValidationError;
pub use metadata::TrackMetadata;
pub use page::{MAX_PAGE_LIMIT, PageLimit, TrackListFilter, TrackListScope, TrackOrder, TrackPage};
pub use provider_state::ProviderEntityState;
pub use query::{
    FullTextSelector, IdSet, MAX_SELECTOR_IDS, MAX_SELECTOR_TEXT, RandomSeed, Range, Resource,
    RoleSelector, RoleSet, SelectorText, SortDirection,
};
pub use retention::{EvictionReport, RetentionReport};
pub use search::{MatchQuality, SearchConfidence, SearchTerms};
pub(crate) use search::{album_quality, best_field_quality, track_quality};
pub use source::{
    LOCAL_PROVIDER_ID, ProviderId, ProviderKind, SourceIdentity, SourceScope,
    YOUTUBE_MUSIC_PROVIDER_ID,
};
pub use source_kind::{Availability, SourceKind};
pub use state::{
    GenreSummary, LibraryState, MAX_RATING, MIN_RATING, Starred, StateTarget, checked_rating,
};
pub use text::normalize_for_matching;
pub use track::{SourceRepresentationFacts, Track, TrackHit, TrackView};
