mod completion;
mod dedup;
mod library;
mod materialize;
mod search;
mod types;

pub(crate) const CANDIDATE_LIMIT: u32 = 500;

pub use completion::CompletionService;
pub use dedup::DedupMode;
pub use library::{AlbumDetail, ArtistDetail, LibraryService};
pub use materialize::CatalogueMaterializer;
pub use search::{
    Discovery, SearchHit, SearchKind, SearchOutcome, SearchRequest, SearchService, SearchWindow,
    SearchWindows, TrackSearch,
};
pub use types::{
    CatalogueCandidate, CatalogueError, CataloguePage, CatalogueProvider, CatalogueSearch,
    FetchedAlbum, MAX_SEARCH_OFFSET, ProviderError, SearchLimit, SearchOffset, SearchQuery,
    ValidationError,
};

pub use crate::library::domain::{
    AlbumListFilter, AlbumListScope, AlbumOrder, AlbumPage, ArtistListFilter, ArtistSort, IdSet,
    MAX_PAGE_LIMIT, MAX_SELECTOR_IDS, MAX_SELECTOR_TEXT, PageLimit, RandomSeed, Range, Resource,
    RoleSelector, RoleSet, SelectorText, SortDirection, TrackListFilter, TrackListScope,
    TrackOrder, TrackPage,
};
