pub mod domain;
pub mod jobs;
pub mod providers;
pub mod service;
pub mod store;

pub mod capabilities {
    pub use super::providers::{CAPABILITY_TTL, CapabilityError, CapabilitySnapshot, Snapshot};
}

pub mod licences {
    pub use super::domain::{
        LicenceAssertion, LicenceTerms, commons_short_name, licence_terms, registry,
        resolve_licence as resolve,
    };
}

pub mod refresh {
    pub use super::service::{
        ARTIST_DISPLAY_OPERATION, CandidateSource, DocumentCandidate, DocumentError,
        DocumentFieldError, DocumentOutcome,
    };
}

pub mod selection {
    pub use super::domain::{
        COMMONS, FieldOrder, LASTFM, LISTENBRAINZ, LOCAL, MUSICBRAINZ, Selection, THEAUDIODB,
        WIKIPEDIA, YOUTUBE_MUSIC, select,
    };
}

pub use providers::{
    CAPABILITY_TTL, CapabilityError, CapabilitySnapshot, DocumentProvider, DocumentProviders,
    DuplicateProvider, Snapshot,
};
pub use service::{
    ARTIST_DISPLAY_FIELDS, ARTIST_DISPLAY_PROFILE, ArtistInformation, DocumentCandidate,
    DocumentError, DocumentOutcome, METADATA_ADAPTER_VERSION, MetadataError, MetadataProfile,
    MetadataService, RefreshDemand, RefreshOutcome, RefreshPhase, RefreshReason, RefreshState,
    RefreshStatus, artist_information,
};
