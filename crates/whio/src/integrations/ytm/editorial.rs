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
    catalogue::mapping,
    transport::{YtmPacer, advertises, map_catalogue_error as map_err},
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
        ctx: &RequestContext,
    ) -> Result<Charts, ProviderError> {
        let (_p, t) = self.ready("catalogue.charts").await?;
        let res = default_api::fetch_catalogue_charts(
            t,
            CatalogueChartsRequest::new(country.as_str().to_owned()),
            Some(ctx.request_id().as_str()),
        )
        .await
        .map_err(map_err)?;
        if res.country != country.as_str() {
            return Err(ProviderError::InvalidCatalogueData(
                ValidationError::Invalid {
                    field: "chart_country",
                },
            ));
        }
        Ok(Charts {
            country: country.clone(),
            playlists: res
                .playlists
                .into_iter()
                .map(map_playlist)
                .collect::<Result<_, _>>()?,
            genres: res
                .genres
                .unwrap_or_default()
                .into_iter()
                .map(map_playlist)
                .collect::<Result<_, _>>()?,
            artists: res
                .artists
                .unwrap_or_default()
                .into_iter()
                .map(mapping::artist_candidate)
                .collect::<Result<_, _>>()?,
        })
    }

    async fn mood_categories(
        &self,
        ctx: &RequestContext,
    ) -> Result<Vec<MoodSection>, ProviderError> {
        let (_p, t) = self.ready("catalogue.mood-categories").await?;
        let res = default_api::fetch_catalogue_mood_categories(t, Some(ctx.request_id().as_str()))
            .await
            .map_err(map_err)?;
        res.sections
            .into_iter()
            .map(|s| {
                Ok(MoodSection {
                    title: clean_text(s.title, "mood_section")?,
                    categories: s
                        .categories
                        .into_iter()
                        .map(|c| {
                            Ok(MoodCategory {
                                title: clean_text(c.title, "mood_category")?,
                                params: MoodParams::new(c.params)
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
        ctx: &RequestContext,
    ) -> Result<Vec<EditorialPlaylist>, ProviderError> {
        let (_p, t) = self.ready("catalogue.mood-playlists").await?;
        let res = default_api::fetch_catalogue_mood_playlists(
            t,
            CatalogueMoodPlaylistsRequest::new(params.as_str().to_owned()),
            Some(ctx.request_id().as_str()),
        )
        .await
        .map_err(map_err)?;
        res.results.into_iter().map(map_playlist).collect()
    }

    async fn search_playlists(
        &self,
        search: &PlaylistSearch,
        ctx: &RequestContext,
    ) -> Result<Vec<EditorialPlaylist>, ProviderError> {
        let (_p, t) = self.ready("catalogue.playlist-search").await?;
        let scope = match search.scope() {
            PlaylistSearchScope::Featured => CataloguePlaylistScope::Featured,
            PlaylistSearchScope::Community => CataloguePlaylistScope::Community,
        };
        let res = default_api::search_catalogue_playlists(
            t,
            CataloguePlaylistSearchRequest::new(
                search.query().to_owned(),
                i32::from(search.limit()),
                scope,
            ),
            Some(ctx.request_id().as_str()),
        )
        .await
        .map_err(map_err)?;
        if res.results.len() > usize::from(search.limit()) {
            return Err(too_many("playlist_search_results", search.limit().into()));
        }
        res.results.into_iter().map(map_playlist).collect()
    }

    async fn fetch_playlist(
        &self,
        source: &SourceIdentity,
        limit: PlaylistTrackLimit,
        ctx: &RequestContext,
    ) -> Result<EditorialPlaylistTracks, ProviderError> {
        if source.provider_id().as_str() != YOUTUBE_MUSIC_PROVIDER_ID {
            return Err(ProviderError::UnsupportedProvider);
        }
        let (_p, t) = self.ready("catalogue.playlist").await?;
        let res = default_api::fetch_catalogue_playlist(
            t,
            CataloguePlaylistRequest::new(
                SourceIdentityDto::new(
                    source.provider_id().as_str().to_owned(),
                    source.external_id().to_owned(),
                ),
                i32::from(limit.get()),
            ),
            Some(ctx.request_id().as_str()),
        )
        .await
        .map_err(map_err)?;
        if res.results.len() > usize::from(limit.get()) {
            return Err(too_many("playlist_tracks", limit.get().into()));
        }
        Ok(EditorialPlaylistTracks {
            playlist: map_playlist(*res.playlist)?,
            tracks: res
                .results
                .into_iter()
                .map(map_track)
                .collect::<Result<_, _>>()?,
        })
    }

    async fn watch_radio(
        &self,
        seed: &SourceIdentity,
        limit: WatchRadioLimit,
        ctx: &RequestContext,
    ) -> Result<Vec<EditorialTrack>, ProviderError> {
        if seed.provider_id().as_str() != YOUTUBE_MUSIC_PROVIDER_ID {
            return Err(ProviderError::UnsupportedProvider);
        }
        let (_p, t) = self.ready("catalogue.watch-radio").await?;
        let res = default_api::fetch_catalogue_watch_radio(
            t,
            CatalogueWatchRadioRequest::new(
                SourceIdentityDto::new(
                    seed.provider_id().as_str().to_owned(),
                    seed.external_id().to_owned(),
                ),
                i32::from(limit.get()),
            ),
            Some(ctx.request_id().as_str()),
        )
        .await
        .map_err(map_err)?;
        if res.results.len() > usize::from(limit.get()) {
            return Err(too_many("watch_radio_tracks", limit.get().into()));
        }
        res.results.into_iter().map(map_track).collect()
    }
}

fn map_track(mut track: CandidateDto) -> Result<EditorialTrack, ProviderError> {
    let video_type = track.video_type.take().map(|k| match k {
        CatalogueVideoType::Atv => VideoType::Atv,
        CatalogueVideoType::Omv => VideoType::Omv,
    });
    Ok(EditorialTrack {
        candidate: mapping::candidate_from_dto(track)
            .map_err(ProviderError::InvalidCatalogueData)?,
        video_type,
    })
}

fn map_playlist(row: PlaylistDto) -> Result<EditorialPlaylist, ProviderError> {
    let source = SourceIdentity::new(
        ProviderId::new(row.source.provider_id).map_err(ProviderError::InvalidCatalogueData)?,
        SourceScope::Global,
        row.source.external_id,
    )
    .map_err(ProviderError::InvalidCatalogueData)?;
    let item_count = row
        .item_count
        .flatten()
        .map(|c| {
            u32::try_from(c).map_err(|_| {
                ProviderError::InvalidCatalogueData(ValidationError::Invalid {
                    field: "item_count",
                })
            })
        })
        .transpose()?;
    let artwork = row.artwork_url.flatten().and_then(|url| {
        let p = reqwest::Url::parse(&url).ok()?;
        (matches!(p.scheme(), "https" | "http") && p.host_str().is_some())
            .then(|| ArtworkRef::url(url).ok())
            .flatten()
    });
    Ok(EditorialPlaylist {
        source,
        title: clean_text(row.title, "playlist_title")?,
        author: row
            .author
            .flatten()
            .map(|a| clean_text(a, "playlist_author"))
            .transpose()?,
        item_count,
        artwork,
    })
}

fn clean_text(value: String, field: &'static str) -> Result<String, ProviderError> {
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

fn too_many(field: &'static str, max: i64) -> ProviderError {
    ProviderError::InvalidCatalogueData(ValidationError::OutOfRange { field, min: 0, max })
}
