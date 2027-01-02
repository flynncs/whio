use std::{path::PathBuf, sync::Arc, time::Duration};

use sqlx::PgPool;

use crate::discovery::DiscoveryService;
use crate::library::{
    artwork::ArtworkService,
    availability::ProviderRegistry,
    catalogue::{
        CatalogueMaterializer, CatalogueProvider, CompletionService, DedupMode, LibraryService,
        SearchService,
    },
    library::{LibraryRegistry, ScanService},
    library_state::LibraryStateService,
    sources::SourceQueries,
    storage::postgres::PostgresTrackRepository,
};
use crate::listens::delivery::{DeliveryService, ListenSender};
use crate::listens::destinations::DestinationService;
use crate::listens::{ListenService, PostgresListenStore};
use crate::metadata::{
    CapabilitySnapshot, DocumentProviders, MetadataService, selection::FieldOrder,
};
use crate::playlists::{PlaylistService, PlaylistStore, PostgresPlaylistStore};
use crate::queue::RestoreQueueService;

pub struct LibraryWiring {
    pub pool: PgPool,
    pub providers: Vec<Arc<dyn CatalogueProvider>>,
    pub enabled_providers: Vec<&'static str>,
    pub dedup_mode: DedupMode,
    pub search_response_budget: Duration,
    pub media_roots: Vec<PathBuf>,
    pub artwork_host_suffixes: Vec<String>,
    pub w4: W4Dependencies,
}

pub struct W4Dependencies {
    pub metadata: Option<MetadataWiring>,
    pub artwork_cache_dir: Option<PathBuf>,
    pub delivery: Option<DeliveryWiring>,
}

pub struct MetadataWiring {
    pub guard: Arc<PostgresTrackRepository>,
    pub max_stored_bytes: u64,
    pub documents: Arc<DocumentProviders>,
    pub capabilities: Arc<CapabilitySnapshot>,
    pub order: FieldOrder,
    pub adapter_version: String,
    pub use_jitter: bool,
}

pub struct DeliveryWiring {
    pub sender: Arc<dyn ListenSender>,
    pub destinations: Arc<DestinationService>,
}

pub struct MusicServices {
    pub search: Arc<SearchService>,
    pub library: Arc<LibraryService>,
    pub completion: Arc<CompletionService>,
    pub materializer: Arc<CatalogueMaterializer>,
    pub playlists: Arc<PlaylistService>,
    pub queue: Arc<RestoreQueueService>,
    pub listen: Arc<ListenService>,
    pub artwork: Arc<ArtworkService>,
    pub activity: Arc<LibraryStateService>,
    pub scanner: Arc<ScanService>,
    pub sources: Arc<SourceQueries>,
    pub library_registry: Arc<LibraryRegistry>,
    pub discovery: Arc<DiscoveryService>,
    pub delivery: Option<Arc<DeliveryService>>,
    pub metadata: Option<Arc<MetadataService>>,
}

pub fn construct(wiring: LibraryWiring) -> MusicServices {
    let LibraryWiring {
        pool,
        providers,
        enabled_providers,
        dedup_mode,
        search_response_budget,
        media_roots,
        artwork_host_suffixes,
        w4,
    } = wiring;

    let registry = ProviderRegistry::with_enabled(enabled_providers);
    let delivery = w4.delivery.map(|delivery| {
        Arc::new(DeliveryService::new(
            pool.clone(),
            delivery.sender,
            delivery.destinations,
        ))
    });
    let store_pool = pool.clone();
    let store =
        Arc::new(PostgresTrackRepository::new(pool.clone()).with_registry(registry.clone()));
    let library_registry = Arc::new(LibraryRegistry::new(Arc::clone(&store)));
    let listen_store = PostgresListenStore::new(pool.clone());
    let listen_store = match delivery.as_ref() {
        Some(delivery) => listen_store.with_delivery(Arc::clone(delivery)),
        None => listen_store,
    };
    let listens = Arc::new(listen_store);

    let metadata = w4.metadata.map(|wiring| {
        Arc::new(MetadataService::new(
            pool,
            wiring.guard,
            wiring.max_stored_bytes,
            wiring.documents,
            wiring.capabilities,
            wiring.order,
            wiring.adapter_version,
            wiring.use_jitter,
        ))
    });

    let search = Arc::new(
        SearchService::with_providers(Arc::clone(&store), providers.clone())
            .with_dedup_mode(dedup_mode)
            .with_response_budget(search_response_budget),
    );
    let library_service =
        Arc::new(LibraryService::new(Arc::clone(&store)).with_registry(registry.clone()));
    let completion = Arc::new(
        CompletionService::new(
            Arc::clone(&library_service),
            Arc::clone(&store),
            providers,
            Arc::clone(&search),
        )
        .with_registry(registry),
    );
    let playlist_store = Arc::new(PostgresPlaylistStore::new(store_pool.clone()));
    let playlists = Arc::new(PlaylistService::new(
        Arc::clone(&playlist_store) as Arc<dyn PlaylistStore>,
        Arc::clone(&library_service),
    ));
    let listen = Arc::new(ListenService::new(Arc::clone(&listens), Arc::clone(&store)));
    let queue = Arc::new(RestoreQueueService::new(store_pool.clone()));
    let materializer = Arc::new(CatalogueMaterializer::new(Arc::clone(&store)));
    let scanner = ScanService::new(Arc::clone(&store), media_roots);
    let artwork_service = ArtworkService::new(Arc::clone(&store), artwork_host_suffixes);
    let artwork = Arc::new(match w4.artwork_cache_dir {
        Some(dir) => artwork_service.with_cache_dir(dir),
        None => artwork_service,
    });
    let activity = Arc::new(LibraryStateService::new(Arc::clone(&store)));
    let discovery = DiscoveryService::new(store_pool, Arc::clone(&store));
    let discovery = match metadata.as_ref() {
        Some(metadata) => discovery.with_metadata(Arc::clone(metadata)),
        None => discovery,
    };

    MusicServices {
        search,
        library: library_service,
        completion,
        materializer,
        playlists,
        queue,
        listen,
        artwork,
        activity,
        scanner,
        sources: Arc::new(SourceQueries::new(store)),
        library_registry,
        discovery: Arc::new(discovery),
        delivery,
        metadata,
    }
}
