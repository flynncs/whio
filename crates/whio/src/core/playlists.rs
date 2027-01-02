//! Wiring for managed playlist refreshes: the editorial refresher over the
//! resolver, the library and the managed playlist store.

use std::sync::Arc;

use sqlx::PgPool;
use whio_resolver_api::apis::configuration::Configuration;

use crate::integrations::ytm::{
    catalogue::YtmCatalogue,
    editorial::{DEFAULT_EDITORIAL_CONCURRENCY, YtmEditorial},
    transport::YtmPacer,
};
use crate::library::catalogue::{CatalogueMaterializer, CatalogueProvider};
use crate::llm::client::LlmChatClient;
use crate::platform::clock::Clock;
pub(crate) use crate::playlists::jobs::PlaylistJobs;
use crate::playlists::{
    curators::PersonalizedRefresher,
    managed::{EditorialRefresher, ManagedPlaylistService, PostgresManagedPlaylistStore},
    taste::TasteProfileService,
};

pub(crate) fn taste_service(
    pool: PgPool,
    llm: Option<Arc<dyn LlmChatClient>>,
) -> Arc<TasteProfileService> {
    let mut service = TasteProfileService::from_pool(pool, Clock::system());
    if let Some(client) = llm {
        service = service.with_llm(client);
    }
    Arc::new(service)
}

pub(crate) fn personalized_refresher(
    pool: PgPool,
    transport: &Arc<Configuration>,
    pacer: &Arc<YtmPacer>,
    materializer: Arc<CatalogueMaterializer>,
    taste: Arc<TasteProfileService>,
    llm: Option<Arc<dyn LlmChatClient>>,
) -> Arc<PersonalizedRefresher> {
    let mut refresher =
        PersonalizedRefresher::new(pool.clone(), service(pool), taste, Clock::system())
            .with_editorial(
                Arc::new(
                    YtmEditorial::new(Some(Arc::clone(transport)), DEFAULT_EDITORIAL_CONCURRENCY)
                        .with_pacer(Arc::clone(pacer)),
                ),
                materializer,
            )
            .with_song_search(Arc::new(
                YtmCatalogue::new(Some(Arc::clone(transport))).with_pacer(Arc::clone(pacer)),
            ) as Arc<dyn CatalogueProvider>);
    if let Some(client) = llm {
        refresher = refresher.with_llm(client);
    }
    Arc::new(refresher)
}

pub fn service(pool: PgPool) -> Arc<ManagedPlaylistService> {
    Arc::new(ManagedPlaylistService::from_pool(pool))
}

pub(crate) fn refresher(
    pool: PgPool,
    transport: &Arc<Configuration>,
    pacer: &Arc<YtmPacer>,
    materializer: Arc<CatalogueMaterializer>,
) -> Arc<EditorialRefresher> {
    Arc::new(
        EditorialRefresher::new(
            service(pool.clone()),
            Arc::new(
                YtmEditorial::new(Some(Arc::clone(transport)), DEFAULT_EDITORIAL_CONCURRENCY)
                    .with_pacer(Arc::clone(pacer)),
            ),
            Arc::new(PostgresManagedPlaylistStore::new(pool)),
            materializer,
            Clock::system(),
        )
        .with_song_search(Arc::new(
            YtmCatalogue::new(Some(Arc::clone(transport))).with_pacer(Arc::clone(pacer)),
        ) as Arc<dyn CatalogueProvider>),
    )
}
