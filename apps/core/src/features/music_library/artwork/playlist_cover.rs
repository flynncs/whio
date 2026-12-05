//! Playlist covers: the curator's artwork when it has some, otherwise a 2×2
//! mosaic of the first four distinct track covers, otherwise the one cover
//! there is.

use std::collections::HashSet;

use bytes::Bytes;
use md5::{Digest, Md5};

use crate::features::music_library::domain::{PlaylistId, TrackId};
use crate::platform::http::{self as media};

use super::super::{CoverArtTarget, mosaic, remote};
use super::{
    Artwork, ArtworkError, ArtworkOutcome, ArtworkService, Resolved, etag_for, fresh, shrink, sized,
};

/// Tracks tried for a mosaic. Each may cost a remote fetch, so a playlist
/// whose first covers are missing or repeated gives up rather than walking
/// every entry.
const MAX_CANDIDATES: u32 = 8;

impl ArtworkService {
    pub(super) async fn load_playlist(
        &self,
        playlist_id: &PlaylistId,
        if_none_match: Option<&str>,
        size: Option<u32>,
    ) -> Result<ArtworkOutcome, ArtworkError> {
        let Some(covers) = &self.playlists else {
            return Ok(ArtworkOutcome::Missing);
        };
        let Some(source) = covers
            .playlist_cover_source(playlist_id, MAX_CANDIDATES)
            .await
            .map_err(ArtworkError::Repository)?
        else {
            return Ok(ArtworkOutcome::Missing);
        };

        if let Some(reference) = &source.reference {
            match self.fetch(reference, if_none_match, size).await {
                Ok(ArtworkOutcome::Missing) => {}
                Ok(outcome) => return Ok(outcome),
                Err(error) => {
                    tracing::debug!(%error, "curated playlist artwork was not served");
                }
            }
        }

        let etag = sized(
            etag_for(&format!(
                "playlist:{playlist_id}:r{}",
                source.cover_revision
            )),
            size,
        );
        if fresh(if_none_match, &etag) {
            return Ok(ArtworkOutcome::NotModified(etag));
        }

        let covers = self.distinct_covers(&source.tracks).await?;
        let Some((first_type, first)) = covers.first().cloned() else {
            return Ok(ArtworkOutcome::Missing);
        };

        if covers.len() >= mosaic::MOSAIC_TILES {
            let edge = size.unwrap_or(mosaic::DEFAULT_MOSAIC_SIZE);
            let tiles = covers
                .into_iter()
                .map(|(_, bytes)| bytes)
                .collect::<Vec<_>>();
            let composed = tokio::task::spawn_blocking(move || mosaic::compose(&tiles, edge))
                .await
                .map_err(|_| ArtworkError::Unavailable)?;
            if let Some(composed) = composed {
                return Ok(ArtworkOutcome::Found(Artwork::new(
                    "image/jpeg".to_owned(),
                    composed,
                    etag,
                )));
            }
        }

        let (content_type, bytes) = shrink(first_type, first, size);
        Ok(ArtworkOutcome::Found(Artwork::new(
            content_type,
            bytes,
            etag,
        )))
    }

    /// Up to four covers with distinct bytes, in track order. A track whose
    /// cover cannot be read is skipped, not fatal.
    async fn distinct_covers(
        &self,
        tracks: &[TrackId],
    ) -> Result<Vec<(String, Bytes)>, ArtworkError> {
        let mut seen = HashSet::new();
        let mut covers = Vec::with_capacity(mosaic::MOSAIC_TILES);

        for track in tracks {
            if covers.len() == mosaic::MOSAIC_TILES {
                break;
            }
            let cover = match self.track_cover(track).await {
                Ok(Some(cover)) => cover,
                Ok(None) => continue,
                Err(ArtworkError::Repository(error)) => {
                    return Err(ArtworkError::Repository(error));
                }
                Err(error) => {
                    tracing::debug!(%error, "a playlist track cover was skipped");
                    continue;
                }
            };
            if seen.insert(Md5::digest(&cover.1)) {
                covers.push(cover);
            }
        }

        Ok(covers)
    }

    async fn track_cover(&self, track: &TrackId) -> Result<Option<(String, Bytes)>, ArtworkError> {
        let Some(resolved) = self
            .resolve_sized(CoverArtTarget::Track(track.clone()), None)
            .await?
        else {
            return Ok(None);
        };

        match resolved {
            Resolved::Remote(reference) => {
                let Ok(url) = reqwest::Url::parse(&reference) else {
                    return Ok(None);
                };
                if !media::is_allowed_artwork_url(&url, &self.host_suffixes) {
                    return Ok(None);
                }
                let (content_type, bytes) = remote::fetch_artwork(&self.client, &url)
                    .await
                    .map_err(ArtworkError::Fetch)?;

                Ok(content_type
                    .starts_with("image/")
                    .then_some((content_type, bytes)))
            }
            Resolved::Local { picture, .. } => {
                Ok(Some((picture.content_type, Bytes::from(picture.bytes))))
            }
            Resolved::Ready {
                bytes,
                content_type,
                ..
            }
            | Resolved::Fallback {
                bytes,
                content_type,
                ..
            } => Ok(Some((content_type, bytes))),
        }
    }
}
