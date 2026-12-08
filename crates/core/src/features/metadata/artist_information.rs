//! the artist page: library facts, enrichment metadata and portraits in one
//! read, optionally asking for a refresh on the way.

use chrono::Utc;
use uuid::Uuid;

use crate::features::music_library::{
    artwork::{ArtworkAssetDescriptor, CoverArtTarget},
    catalogue::{ArtistDetail, CatalogueError, LibraryService, ProviderError},
    domain::ArtistId,
};

use super::{
    MetadataError, MetadataProfile, MetadataService, RefreshOutcome, RefreshReason, RefreshState,
    domain::MetadataRecord,
};

pub struct ArtistInformation {
    pub artist: ArtistDetail,
    pub metadata: MetadataRecord,
    pub portraits: Vec<ArtworkAssetDescriptor>,
    pub cover_art: String,
    pub refresh: RefreshStatus,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RefreshStatus {
    pub state: RefreshState,
    pub outcome: Option<RefreshOutcome>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RefreshDemand {
    ReadOnly,
    RequestIfDue,
    Force,
}

fn metadata_failure(error: MetadataError) -> CatalogueError {
    match error {
        MetadataError::Disabled => CatalogueError::Provider(ProviderError::Disabled),
        MetadataError::Unavailable
        | MetadataError::DisabledSource
        | MetadataError::ProviderUnavailable => {
            CatalogueError::Provider(ProviderError::ProviderUnavailable)
        }
        MetadataError::InvalidData => {
            CatalogueError::Provider(ProviderError::malformed(MetadataError::InvalidData))
        }
    }
}

/// `None` when the artist doesn't exist. without a metadata service the
/// feature is disabled.
pub async fn artist_information(
    library: &LibraryService,
    metadata: Option<&MetadataService>,
    artist_id: &ArtistId,
    user: Option<&Uuid>,
    profile: &MetadataProfile,
    language: &str,
    refresh: RefreshDemand,
) -> Result<Option<ArtistInformation>, CatalogueError> {
    let Some(artist) = library.artist_detail(artist_id, user).await? else {
        return Ok(None);
    };
    let metadata = metadata.ok_or(CatalogueError::Provider(ProviderError::Disabled))?;
    let Some(subject) = library.enrichment_subject(artist_id).await? else {
        return Ok(None);
    };

    let record = metadata
        .read_artist(&subject, profile, language, Utc::now())
        .await
        .map_err(metadata_failure)?;
    let outcome = match refresh {
        RefreshDemand::ReadOnly => None,
        RefreshDemand::RequestIfDue => Some(
            metadata
                .request_refresh(&subject, profile, language, RefreshReason::Read)
                .await
                .map_err(metadata_failure)?,
        ),
        RefreshDemand::Force => Some(
            metadata
                .request_refresh(&subject, profile, language, RefreshReason::Manual)
                .await
                .map_err(metadata_failure)?,
        ),
    };
    let state = metadata
        .refresh_state(&subject, profile, language)
        .await
        .map_err(metadata_failure)?;
    let portraits = library.artist_portraits(artist_id).await?;

    Ok(Some(ArtistInformation {
        artist,
        metadata: record,
        portraits,
        cover_art: CoverArtTarget::artist(artist_id).encode(),
        refresh: RefreshStatus { state, outcome },
    }))
}
