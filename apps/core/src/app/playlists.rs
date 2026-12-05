//! Wiring for managed playlist refreshes: the editorial refresher over the
//! resolver, the library and the managed playlist store.

use std::sync::Arc;

use sqlx::PgPool;
use whio_resolver_api::apis::configuration::Configuration;

use crate::{
    features::{
        managed_playlists::{
            EditorialRefresher, ManagedPlaylistService, PostgresManagedPlaylistStore,
            PostgresRecordingLookup,
        },
        music_library::{
            catalogue::{CatalogueMaterializer, CatalogueProvider},
            playlists::curators::PersonalizedRefresher,
            taste::TasteProfileService,
        },
    },
    integrations::ytm::{
        catalogue::YtmCatalogue,
        editorial::{DEFAULT_EDITORIAL_CONCURRENCY, YtmEditorial},
    },
    platform::clock::Clock,
};

/// What the playlist jobs need: the editorial & personalized refreshers, the
/// taste service, and the pool they enqueue on.
pub(crate) struct PlaylistJobs {
    pub(crate) refresher: Arc<EditorialRefresher>,
    pub(crate) personalized: Arc<PersonalizedRefresher>,
    pub(crate) taste: Arc<TasteProfileService>,
    pub(crate) pool: PgPool,
}

pub(crate) fn taste_service(pool: PgPool) -> Arc<TasteProfileService> {
    Arc::new(TasteProfileService::from_pool(pool, Clock::system()))
}

pub(crate) fn personalized_refresher(
    pool: PgPool,
    transport: &Arc<Configuration>,
    materializer: Arc<CatalogueMaterializer>,
    taste: Arc<TasteProfileService>,
) -> Arc<PersonalizedRefresher> {
    Arc::new(
        PersonalizedRefresher::new(pool.clone(), service(pool), taste, Clock::system())
            .with_editorial(
                Arc::new(YtmEditorial::new(
                    Some(Arc::clone(transport)),
                    DEFAULT_EDITORIAL_CONCURRENCY,
                )),
                materializer,
            )
            .with_song_search(Arc::new(YtmCatalogue::new(Some(Arc::clone(transport))))
                as Arc<dyn CatalogueProvider>),
    )
}

pub(crate) fn service(pool: PgPool) -> Arc<ManagedPlaylistService> {
    Arc::new(ManagedPlaylistService::new(
        Arc::new(PostgresManagedPlaylistStore::new(pool)),
        Clock::system(),
    ))
}

pub(crate) fn refresher(
    pool: PgPool,
    transport: &Arc<Configuration>,
    materializer: Arc<CatalogueMaterializer>,
) -> Arc<EditorialRefresher> {
    Arc::new(
        EditorialRefresher::new(
            service(pool.clone()),
            Arc::new(YtmEditorial::new(
                Some(Arc::clone(transport)),
                DEFAULT_EDITORIAL_CONCURRENCY,
            )),
            Arc::new(PostgresRecordingLookup::new(pool)),
            materializer,
            Clock::system(),
        )
        .with_song_search(
            Arc::new(YtmCatalogue::new(Some(Arc::clone(transport)))) as Arc<dyn CatalogueProvider>
        ),
    )
}
