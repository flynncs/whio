use std::{collections::HashSet, sync::Arc};

use crate::library::{
    domain::{
        Album, AlbumMetadata, AlbumTrack, Artist, ArtistCredit, ArtworkRef, SourceIdentity,
        SourceKind, TrackHit, TrackId,
    },
    storage::{PostgresTrackRepository, TrackRepositoryError},
};

use super::{CatalogueCandidate, CatalogueError};

pub(crate) async fn materialize_artist(
    store: &PostgresTrackRepository,
    credit: &ArtistCredit,
) -> Result<Artist, CatalogueError> {
    if let Some(source) = credit.provider()
        && let Some(artist) = store
            .find_artist_by_source(source)
            .await
            .map_err(CatalogueError::Repository)?
    {
        return Ok(artist);
    }

    let artist = store
        .resolve_or_create_artist(credit)
        .await
        .map_err(CatalogueError::Repository)?;
    if let Some(source) = credit.provider() {
        store
            .set_artist_source(artist.id(), source)
            .await
            .map_err(CatalogueError::Repository)?;
    }
    Ok(artist)
}

pub(crate) async fn materialize_album(
    store: &PostgresTrackRepository,
    metadata: &AlbumMetadata,
) -> Result<Album, CatalogueError> {
    if let Some(source) = metadata.provider()
        && let Some(album) = store
            .find_album_by_source(source)
            .await
            .map_err(CatalogueError::Repository)?
    {
        let album = store
            .refresh_album_facts(album.id(), metadata)
            .await
            .map_err(CatalogueError::Repository)?;
        store_album_artwork(store, source, metadata.artwork()).await;
        return Ok(album);
    }

    if let Some(artist) = metadata.album_artist() {
        materialize_artist(store, artist).await?;
    }
    let album = store
        .resolve_or_create_album(metadata)
        .await
        .map_err(CatalogueError::Repository)?;
    if let Some(source) = metadata.provider() {
        store_album_artwork(store, source, metadata.artwork()).await;
    }
    Ok(album)
}

async fn store_album_artwork(
    store: &PostgresTrackRepository,
    source: &SourceIdentity,
    artwork: Option<&ArtworkRef>,
) {
    let Some(artwork) = artwork else {
        return;
    };
    if let Err(error) = store.set_album_source_artwork(source, artwork).await {
        tracing::warn!(%error, "album artwork could not be stored");
    }
}

/// Turns provider candidates into library tracks, for features outside the
/// catalogue that hold candidates of their own, such as managed playlist
/// refreshes. Idempotent: a candidate already in the library resolves to its
/// existing track, and an alternate source a track already holds is moved
/// onto the candidate's source.
pub struct CatalogueMaterializer {
    store: Arc<PostgresTrackRepository>,
}

impl CatalogueMaterializer {
    pub fn new(store: Arc<PostgresTrackRepository>) -> Self {
        Self { store }
    }

    /// One track per candidate, in candidate order.
    pub async fn materialize(
        &self,
        candidates: Vec<CatalogueCandidate>,
    ) -> Result<Vec<TrackId>, CatalogueError> {
        Ok(materialize(&self.store, candidates)
            .await?
            .into_iter()
            .map(|hit| hit.track().id().clone())
            .collect())
    }
}

pub(crate) async fn materialize(
    store: &PostgresTrackRepository,
    candidates: Vec<CatalogueCandidate>,
) -> Result<Vec<TrackHit>, CatalogueError> {
    materialize_candidates(store, candidates, false).await
}

pub(crate) async fn materialize_album_tracks(
    store: &PostgresTrackRepository,
    candidates: Vec<CatalogueCandidate>,
) -> Result<Vec<TrackHit>, CatalogueError> {
    materialize_candidates(store, candidates, true).await
}

async fn materialize_candidates(
    store: &PostgresTrackRepository,
    candidates: Vec<CatalogueCandidate>,
    placed: bool,
) -> Result<Vec<TrackHit>, CatalogueError> {
    let mut hits = Vec::with_capacity(candidates.len());
    let mut memberships = HashSet::new();
    for (position, candidate) in candidates.into_iter().enumerate() {
        let position = u32::try_from(position)
            .map_err(|_| CatalogueError::Repository(TrackRepositoryError::InvalidData))?;
        let membership = if placed {
            candidate.album_track(position)
        } else {
            AlbumTrack::unplaced()
        };
        let source = candidate.source().clone();
        let artwork = candidate.artwork().cloned();
        let album_metadata = candidate.album().cloned();
        let metadata = candidate.metadata().clone();
        let credits = metadata.artists().to_vec();
        let preserve_membership_for_match =
            metadata.musicbrainz_recording_id().is_none() && metadata.isrc().is_none();

        let album = match &album_metadata {
            Some(metadata) => Some(materialize_album(store, metadata).await?),
            None => None,
        };
        let track = store
            .get_or_create_provider(
                source.clone(),
                metadata,
                album.as_ref().map(Album::id),
                candidate.alternates(),
            )
            .await
            .map_err(CatalogueError::Repository)?;
        let has_library_source = store
            .find_sources(track.id())
            .await
            .map_err(CatalogueError::Repository)?
            .iter()
            .any(|source| SourceKind::of(source.provider_id()).is_library());
        let preserve_membership = preserve_membership_for_match && has_library_source;

        let album = match album {
            Some(album) => {
                if memberships.insert((album.id().clone(), track.id().clone())) {
                    if !placed || preserve_membership {
                        store
                            .add_album_track(album.id(), track.id(), &membership)
                            .await
                            .map_err(CatalogueError::Repository)?;
                    } else {
                        store
                            .set_album_track(album.id(), track.id(), &membership)
                            .await
                            .map_err(CatalogueError::Repository)?;
                    }
                }

                Some(album)
            }
            None => None,
        };

        for credit in &credits {
            if credit.provider().is_some() {
                materialize_artist(store, credit).await?;
            }
        }

        if let Some(artwork) = artwork
            && let Err(error) = store.set_source_artwork(&source, &artwork).await
        {
            tracing::warn!(%error, "artwork could not be stored");
        }

        hits.push(TrackHit::new(track, album, vec![source]));
    }

    Ok(hits)
}
