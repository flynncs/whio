use std::error::Error;

use async_trait::async_trait;
use thiserror::Error;

use crate::library::{
    domain::{
        AlbumMetadata, AlbumTrack, ArtistCredit, ArtworkRef, FullTextSelector, SourceIdentity,
        TrackMetadata, ValidationError as DomainValidationError,
    },
    storage::TrackRepositoryError,
};
use crate::platform::request::RequestContext;

pub const MAX_SEARCH_OFFSET: u32 = 1_000;

#[derive(Debug, Clone, PartialEq, Eq, Error)]
pub enum ValidationError {
    #[error("{field} must not be empty")]
    Empty { field: &'static str },
    #[error("{field} must not be too long")]
    TooLong { field: &'static str },
    #[error("{field} must be between {min} and {max}")]
    OutOfRange {
        field: &'static str,
        min: u32,
        max: u32,
    },
    #[error("{field} is not a valid value")]
    Invalid { field: &'static str },
}

#[derive(Debug, Error)]
pub enum ProviderError {
    #[error("provider is disabled")]
    Disabled,
    #[error("provider request failed")]
    Request(#[source] Box<dyn Error + Send + Sync>),
    #[error("provider returned malformed data")]
    MalformedResponse(#[source] Box<dyn Error + Send + Sync>),
    #[error("provider returned invalid catalogue data")]
    InvalidCatalogueData(#[source] DomainValidationError),
    #[error("provider rejected the request")]
    InvalidRequest,
    #[error("provider is unavailable")]
    ProviderUnavailable,
    #[error("upstream credentials were rejected")]
    CredentialsRejected,
    #[error("linked account access could not be checked")]
    Access,
    #[error("provider failed internally")]
    Internal,
    #[error("provider source was not found")]
    SourceNotFound,
    #[error("provider does not support the source")]
    UnsupportedProvider,
}

impl ProviderError {
    pub fn request(error: impl Error + Send + Sync + 'static) -> Self {
        Self::Request(Box::new(error))
    }
    pub fn malformed(error: impl Error + Send + Sync + 'static) -> Self {
        Self::MalformedResponse(Box::new(error))
    }
}

#[derive(Debug, Error)]
pub enum CatalogueError {
    #[error("catalogue provider failed")]
    Provider(#[source] ProviderError),
    #[error("track repository failed")]
    Repository(#[source] TrackRepositoryError),
    #[error("catalogue request was invalid")]
    Invalid(#[source] DomainValidationError),
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SearchQuery(String);
impl SearchQuery {
    pub fn new(value: String) -> Result<Self, ValidationError> {
        if value.is_empty() {
            return Err(ValidationError::Empty { field: "query" });
        }
        if value.chars().count() > 500 {
            return Err(ValidationError::TooLong { field: "query" });
        }
        Ok(Self(value))
    }
    pub(crate) fn from_full_text_selector(s: &FullTextSelector) -> Self {
        Self(s.query().to_owned())
    }
    pub fn as_str(&self) -> &str {
        &self.0
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct SearchLimit(u8);
impl SearchLimit {
    pub fn new(value: u32) -> Result<Self, ValidationError> {
        if !(1..=25).contains(&value) {
            return Err(ValidationError::OutOfRange {
                field: "limit",
                min: 1,
                max: 25,
            });
        }
        Ok(Self(value as u8))
    }
    pub fn get(self) -> u8 {
        self.0
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct SearchOffset(u32);
impl SearchOffset {
    pub fn new(value: u32) -> Result<Self, ValidationError> {
        if value > MAX_SEARCH_OFFSET {
            return Err(ValidationError::OutOfRange {
                field: "offset",
                min: 0,
                max: MAX_SEARCH_OFFSET,
            });
        }
        Ok(Self(value))
    }
    pub fn get(self) -> u32 {
        self.0
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CatalogueSearch {
    query: SearchQuery,
    limit: SearchLimit,
    offset: SearchOffset,
}
impl CatalogueSearch {
    pub fn new(query: SearchQuery, limit: SearchLimit) -> Self {
        Self::new_with_offset(query, limit, SearchOffset::default())
    }
    pub fn new_with_offset(query: SearchQuery, limit: SearchLimit, offset: SearchOffset) -> Self {
        Self {
            query,
            limit,
            offset,
        }
    }
    pub fn query(&self) -> &SearchQuery {
        &self.query
    }
    pub fn limit(&self) -> SearchLimit {
        self.limit
    }
    pub fn offset(&self) -> SearchOffset {
        self.offset
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CataloguePage<T> {
    items: Vec<T>,
    next_offset: Option<SearchOffset>,
}
impl<T> CataloguePage<T> {
    pub fn new(items: Vec<T>, next_offset: Option<SearchOffset>) -> Self {
        Self { items, next_offset }
    }
    pub fn items(&self) -> &[T] {
        &self.items
    }
    pub fn next_offset(&self) -> Option<SearchOffset> {
        self.next_offset
    }
    pub fn into_parts(self) -> (Vec<T>, Option<SearchOffset>) {
        (self.items, self.next_offset)
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct CatalogueCandidate {
    source: SourceIdentity,
    alternates: Vec<SourceIdentity>,
    metadata: TrackMetadata,
    album: Option<AlbumMetadata>,
    artwork: Option<ArtworkRef>,
    track_number: Option<u16>,
    disc_number: Option<u16>,
}
impl CatalogueCandidate {
    pub fn new(source: SourceIdentity, metadata: TrackMetadata) -> Self {
        Self {
            source,
            alternates: Vec::new(),
            metadata,
            album: None,
            artwork: None,
            track_number: None,
            disc_number: None,
        }
    }
    pub fn with_alternates(mut self, v: Vec<SourceIdentity>) -> Self {
        self.alternates = v;
        self
    }
    pub fn with_album(mut self, v: Option<AlbumMetadata>) -> Self {
        self.album = v;
        self
    }
    pub fn with_artwork(mut self, v: Option<ArtworkRef>) -> Self {
        self.artwork = v;
        self
    }
    pub fn with_track_numbers(
        mut self,
        disc: Option<u16>,
        track: Option<u16>,
    ) -> Result<Self, DomainValidationError> {
        AlbumTrack::new(disc, track, 0)?;
        self.disc_number = disc;
        self.track_number = track;
        Ok(self)
    }
    pub fn album_track(&self, pos: u32) -> AlbumTrack {
        AlbumTrack::new(self.disc_number, self.track_number, pos).expect("validated")
    }
    pub fn source(&self) -> &SourceIdentity {
        &self.source
    }
    pub fn alternates(&self) -> &[SourceIdentity] {
        &self.alternates
    }
    pub fn metadata(&self) -> &TrackMetadata {
        &self.metadata
    }
    pub fn album(&self) -> Option<&AlbumMetadata> {
        self.album.as_ref()
    }
    pub fn artwork(&self) -> Option<&ArtworkRef> {
        self.artwork.as_ref()
    }
    pub fn into_parts(self) -> (SourceIdentity, TrackMetadata) {
        (self.source, self.metadata)
    }
    pub fn title(&self) -> &str {
        self.metadata.title()
    }
    pub fn artists(&self) -> &[ArtistCredit] {
        self.metadata.artists()
    }
    pub fn duration_ms(&self) -> Option<u64> {
        self.metadata.duration_ms()
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FetchedAlbum {
    candidates: Vec<CatalogueCandidate>,
    reported_count: Option<u32>,
}
impl FetchedAlbum {
    pub fn new(candidates: Vec<CatalogueCandidate>, reported_count: Option<u32>) -> Self {
        Self {
            candidates,
            reported_count,
        }
    }
    pub fn candidates(&self) -> &[CatalogueCandidate] {
        &self.candidates
    }
    pub fn into_candidates(self) -> Vec<CatalogueCandidate> {
        self.candidates
    }
    pub fn reported_count(&self) -> Option<u32> {
        self.reported_count
    }
}

#[async_trait]
pub trait CatalogueProvider: Send + Sync {
    async fn search_tracks(
        &self,
        search: &CatalogueSearch,
        context: &RequestContext,
    ) -> Result<Vec<CatalogueCandidate>, ProviderError>;

    async fn search_albums(
        &self,
        _search: &CatalogueSearch,
        _context: &RequestContext,
    ) -> Result<CataloguePage<AlbumMetadata>, ProviderError> {
        Err(ProviderError::UnsupportedProvider)
    }

    async fn search_artists(
        &self,
        _search: &CatalogueSearch,
        _context: &RequestContext,
    ) -> Result<CataloguePage<ArtistCredit>, ProviderError> {
        Err(ProviderError::UnsupportedProvider)
    }

    async fn fetch_artist_albums(
        &self,
        _source: &SourceIdentity,
        _context: &RequestContext,
    ) -> Result<Vec<AlbumMetadata>, ProviderError> {
        Err(ProviderError::UnsupportedProvider)
    }

    async fn fetch_album(
        &self,
        _source: &SourceIdentity,
        _context: &RequestContext,
    ) -> Result<FetchedAlbum, ProviderError> {
        Err(ProviderError::UnsupportedProvider)
    }
}
