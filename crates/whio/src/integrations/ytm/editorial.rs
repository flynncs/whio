//! The resolver's editorial endpoints, for managed playlist refreshes.
//!
//! Every call holds a permit from this adapter's own semaphore, so background
//! refreshes are bounded on their own and never compete with the interactive
//! search's capacity.

use std::sync::Arc;

use async_trait::async_trait;
use tokio::sync::Semaphore;
use whio_resolver_api::{
    apis::{configuration::Configuration, default_api},
    models::{
        CatalogueCandidate as CandidateDto, CatalogueChartsRequest, CatalogueMoodPlaylistsRequest,
        CataloguePlaylistCandidate as PlaylistDto, CataloguePlaylistRequest,
        CataloguePlaylistScope, CataloguePlaylistSearchRequest, CatalogueVideoType,
        CatalogueWatchRadioRequest, SourceIdentity as SourceIdentityDto,
    },
};

use super::{
    catalogue::{advertises, map_catalogue_transport_error, mapping},
    transport::YtmPacer,
};
use crate::library::{
    catalogue::ProviderError,
    domain::{
        ArtworkRef, ProviderId, SourceIdentity, SourceScope, ValidationError,
        YOUTUBE_MUSIC_PROVIDER_ID,
    },
};
use crate::platform::request::RequestContext;
use crate::playlists::managed::editorial::{
    ChartCountry, Charts, EditorialCatalogue, EditorialPlaylist, EditorialPlaylistTracks,
    EditorialTrack, MoodCategory, MoodParams, MoodSection, PlaylistSearch, PlaylistSearchScope,
    PlaylistTrackLimit, VideoType, WatchRadioLimit,
};

/// Editorial calls in flight at once. Refreshes are background work, so
/// serializing them keeps YouTube traffic low-profile and avoids crowding
/// interactive playback or search.
pub const DEFAULT_EDITORIAL_CONCURRENCY: usize = 1;

pub struct YtmEditorial {
    transport: Option<Arc<Configuration>>,
    permits: Arc<Semaphore>,
    pacer: Option<Arc<YtmPacer>>,
}

impl YtmEditorial {
    pub fn new(transport: Option<Arc<Configuration>>, concurrency: usize) -> Self {
        Self {
            transport,
            permits: Arc::new(Semaphore::new(concurrency.max(1))),
            pacer: None,
        }
    }

    pub fn with_pacer(mut self, pacer: Arc<YtmPacer>) -> Self {
        self.pacer = Some(pacer);
        self
    }

    pub fn disabled() -> Self {
        Self::new(None, 1)
    }

    /// The transport, once a permit is held and the resolver advertises the
    /// capability. The permit must outlive the request.
    async fn ready(
        &self,
        capability: &str,
    ) -> Result<(tokio::sync::OwnedSemaphorePermit, &Configuration), ProviderError> {
        let transport = self.transport.as_deref().ok_or(ProviderError::Disabled)?;
        let permit = Arc::clone(&self.permits)
            .acquire_owned()
            .await
            .map_err(|_| ProviderError::ProviderUnavailable)?;
        if let Some(pacer) = self.pacer.as_ref() {
            pacer.pace().await;
        }
        if !advertises(transport, capability).await? {
            return Err(ProviderError::UnsupportedProvider);
        }
        Ok((permit, transport))
    }
}

#[async_trait]
impl EditorialCatalogue for YtmEditorial {
    async fn charts(
        &self,
        country: &ChartCountry,
        context: &RequestContext,
    ) -> Result<Charts, ProviderError> {
        let (_permit, transport) = self.ready("catalogue.charts").await?;
        let response = default_api::fetch_catalogue_charts(
            transport,
            CatalogueChartsRequest::new(country.as_str().to_owned()),
            Some(context.request_id().as_str()),
        )
        .await
        .map_err(map_catalogue_transport_error)?;
        if response.country != country.as_str() {
            return Err(invalid("chart_country"));
        }

        Ok(Charts {
            country: country.clone(),
            playlists: playlists(response.playlists)?,
            genres: playlists(response.genres.unwrap_or_default())?,
            artists: response
                .artists
                .unwrap_or_default()
                .into_iter()
                .map(mapping::artist_candidate)
                .collect::<Result<_, _>>()?,
        })
    }

    async fn mood_categories(
        &self,
        context: &RequestContext,
    ) -> Result<Vec<MoodSection>, ProviderError> {
        let (_permit, transport) = self.ready("catalogue.mood-categories").await?;
        let response = default_api::fetch_catalogue_mood_categories(
            transport,
            Some(context.request_id().as_str()),
        )
        .await
        .map_err(map_catalogue_transport_error)?;

        response
            .sections
            .into_iter()
            .map(|section| {
                Ok(MoodSection {
                    title: text(section.title, "mood_section")?,
                    categories: section
                        .categories
                        .into_iter()
                        .map(|category| {
                            Ok(MoodCategory {
                                title: text(category.title, "mood_category")?,
                                params: MoodParams::new(category.params)
                                    .map_err(ProviderError::InvalidCatalogueData)?,
                            })
                        })
                        .collect::<Result<_, ProviderError>>()?,
                })
            })
            .collect()
    }

    async fn mood_playlists(
        &self,
        params: &MoodParams,
        context: &RequestContext,
    ) -> Result<Vec<EditorialPlaylist>, ProviderError> {
        let (_permit, transport) = self.ready("catalogue.mood-playlists").await?;
        let response = default_api::fetch_catalogue_mood_playlists(
            transport,
            CatalogueMoodPlaylistsRequest::new(params.as_str().to_owned()),
            Some(context.request_id().as_str()),
        )
        .await
        .map_err(map_catalogue_transport_error)?;

        playlists(response.results)
    }

    async fn search_playlists(
        &self,
        search: &PlaylistSearch,
        context: &RequestContext,
    ) -> Result<Vec<EditorialPlaylist>, ProviderError> {
        let (_permit, transport) = self.ready("catalogue.playlist-search").await?;
        let scope = match search.scope() {
            PlaylistSearchScope::Featured => CataloguePlaylistScope::Featured,
            PlaylistSearchScope::Community => CataloguePlaylistScope::Community,
        };
        let response = default_api::search_catalogue_playlists(
            transport,
            CataloguePlaylistSearchRequest::new(
                search.query().to_owned(),
                i32::from(search.limit()),
                scope,
            ),
            Some(context.request_id().as_str()),
        )
        .await
        .map_err(map_catalogue_transport_error)?;
        if response.results.len() > usize::from(search.limit()) {
            return Err(too_many("playlist_search_results", search.limit().into()));
        }

        playlists(response.results)
    }

    async fn fetch_playlist(
        &self,
        source: &SourceIdentity,
        limit: PlaylistTrackLimit,
        context: &RequestContext,
    ) -> Result<EditorialPlaylistTracks, ProviderError> {
        if source.provider_id().as_str() != YOUTUBE_MUSIC_PROVIDER_ID {
            return Err(ProviderError::UnsupportedProvider);
        }
        let (_permit, transport) = self.ready("catalogue.playlist").await?;
        let response = default_api::fetch_catalogue_playlist(
            transport,
            CataloguePlaylistRequest::new(
                SourceIdentityDto::new(
                    source.provider_id().as_str().to_owned(),
                    source.external_id().to_owned(),
                ),
                i32::from(limit.get()),
            ),
            Some(context.request_id().as_str()),
        )
        .await
        .map_err(map_catalogue_transport_error)?;
        if response.results.len() > usize::from(limit.get()) {
            return Err(too_many("playlist_tracks", limit.get().into()));
        }

        Ok(EditorialPlaylistTracks {
            playlist: playlist(*response.playlist)?,
            tracks: response
                .results
                .into_iter()
                .map(editorial_track)
                .collect::<Result<_, ProviderError>>()?,
        })
    }

    async fn watch_radio(
        &self,
        seed: &SourceIdentity,
        limit: WatchRadioLimit,
        context: &RequestContext,
    ) -> Result<Vec<EditorialTrack>, ProviderError> {
        if seed.provider_id().as_str() != YOUTUBE_MUSIC_PROVIDER_ID {
            return Err(ProviderError::UnsupportedProvider);
        }
        let (_permit, transport) = self.ready("catalogue.watch-radio").await?;
        let response = default_api::fetch_catalogue_watch_radio(
            transport,
            CatalogueWatchRadioRequest::new(
                SourceIdentityDto::new(
                    seed.provider_id().as_str().to_owned(),
                    seed.external_id().to_owned(),
                ),
                i32::from(limit.get()),
            ),
            Some(context.request_id().as_str()),
        )
        .await
        .map_err(map_catalogue_transport_error)?;
        if response.results.len() > usize::from(limit.get()) {
            return Err(too_many("watch_radio_tracks", limit.get().into()));
        }

        response.results.into_iter().map(editorial_track).collect()
    }
}

fn editorial_track(mut track: CandidateDto) -> Result<EditorialTrack, ProviderError> {
    let video_type = track.video_type.take().map(|kind| match kind {
        CatalogueVideoType::Atv => VideoType::Atv,
        CatalogueVideoType::Omv => VideoType::Omv,
    });
    Ok(EditorialTrack {
        candidate: super::catalogue::mapping::candidate_from_dto(track)
            .map_err(ProviderError::InvalidCatalogueData)?,
        video_type,
    })
}

fn playlists(rows: Vec<PlaylistDto>) -> Result<Vec<EditorialPlaylist>, ProviderError> {
    rows.into_iter().map(playlist).collect()
}

fn playlist(row: PlaylistDto) -> Result<EditorialPlaylist, ProviderError> {
    let source = SourceIdentity::new(
        ProviderId::new(row.source.provider_id).map_err(ProviderError::InvalidCatalogueData)?,
        SourceScope::Global,
        row.source.external_id,
    )
    .map_err(ProviderError::InvalidCatalogueData)?;
    let item_count = row
        .item_count
        .flatten()
        .map(|count| u32::try_from(count).map_err(|_| invalid("item_count")))
        .transpose()?;

    Ok(EditorialPlaylist {
        source,
        title: text(row.title, "playlist_title")?,
        author: row
            .author
            .flatten()
            .map(|author| text(author, "playlist_author"))
            .transpose()?,
        item_count,
        artwork: row.artwork_url.flatten().and_then(artwork),
    })
}

/// Artwork the core may fetch later: an absolute http(s) URL. Anything else
/// is dropped rather than failing the playlist.
fn artwork(url: String) -> Option<ArtworkRef> {
    let parsed = reqwest::Url::parse(&url).ok()?;
    if !matches!(parsed.scheme(), "https" | "http") || parsed.host_str().is_none() {
        return None;
    }
    ArtworkRef::url(url).ok()
}

fn text(value: String, field: &'static str) -> Result<String, ProviderError> {
    let trimmed = value.trim();
    if trimmed.is_empty() {
        return Err(ProviderError::InvalidCatalogueData(
            ValidationError::Empty { field },
        ));
    }
    if trimmed.chars().count() > 500 {
        return Err(ProviderError::InvalidCatalogueData(
            ValidationError::TooLong { field },
        ));
    }
    Ok(trimmed.to_owned())
}

fn invalid(field: &'static str) -> ProviderError {
    ProviderError::InvalidCatalogueData(ValidationError::Invalid { field })
}

fn too_many(field: &'static str, max: i64) -> ProviderError {
    ProviderError::InvalidCatalogueData(ValidationError::OutOfRange { field, min: 0, max })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn dto(title: &str) -> PlaylistDto {
        PlaylistDto::new(
            SourceIdentityDto::new("youtube_music".to_owned(), "RDCLAK5uy_gym".to_owned()),
            title.to_owned(),
        )
    }

    #[test]
    fn playlist_rows_become_editorial_playlists() {
        let mut row = dto(" Gym Music ");
        row.author = Some(Some("YouTube Music".to_owned()));
        row.item_count = Some(Some(100));
        row.artwork_url = Some(Some("https://art.test/gym.jpg".to_owned()));

        let playlist = playlist(row).unwrap();

        assert_eq!(playlist.source.external_id(), "RDCLAK5uy_gym");
        assert_eq!(playlist.title, "Gym Music");
        assert_eq!(playlist.author.as_deref(), Some("YouTube Music"));
        assert_eq!(playlist.item_count, Some(100));
        assert_eq!(
            playlist.artwork.as_ref().map(ArtworkRef::reference),
            Some("https://art.test/gym.jpg")
        );
    }

    #[test]
    fn untitled_or_negative_rows_are_invalid() {
        assert!(matches!(
            playlist(dto("  ")),
            Err(ProviderError::InvalidCatalogueData(_))
        ));
        let mut row = dto("Gym Music");
        row.item_count = Some(Some(-1));
        assert!(matches!(
            playlist(row),
            Err(ProviderError::InvalidCatalogueData(_))
        ));
        assert!(matches!(
            playlist(dto(&"t".repeat(501))),
            Err(ProviderError::InvalidCatalogueData(_))
        ));
    }

    #[test]
    fn artwork_must_be_an_absolute_web_url() {
        assert!(artwork("https://art.test/a.jpg".to_owned()).is_some());
        assert!(artwork("http://art.test/a.jpg".to_owned()).is_some());
        for url in [
            "file:///etc/passwd",
            "javascript:alert(1)",
            "data:image/png;base64,AAAA",
            "/relative.jpg",
            "not a url",
        ] {
            assert!(artwork(url.to_owned()).is_none(), "{url}");
        }
    }

    #[test]
    fn editorial_track_maps_video_type_and_album() {
        let mut dto = CandidateDto::new(
            SourceIdentityDto::new("youtube_music".to_owned(), "ATVradio001".to_owned()),
            "Blue Monday".to_owned(),
            vec![whio_resolver_api::models::CatalogueArtist::new(
                "New Order".to_owned(),
            )],
        );
        dto.duration_ms = Some(Some(449_000));
        dto.video_type = Some(CatalogueVideoType::Atv);
        dto.album = Some(Box::new(whio_resolver_api::models::CatalogueAlbum::new(
            "Power, Corruption & Lies".to_owned(),
        )));

        let track = editorial_track(dto).unwrap();
        assert_eq!(track.candidate.source().external_id(), "ATVradio001");
        assert_eq!(track.video_type, Some(VideoType::Atv));
        assert_eq!(
            track.candidate.album().map(|album| album.title()),
            Some("Power, Corruption & Lies")
        );
    }
}
