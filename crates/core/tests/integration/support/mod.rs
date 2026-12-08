// fixtures are a toolbox; each suite uses a subset
#![allow(dead_code, unused_imports)]

use std::{
    collections::VecDeque,
    sync::{Arc, Mutex},
};

use async_trait::async_trait;
use axum::Router;
use sqlx::PgPool;
use uuid::Uuid;
use whio_auth::users::service::UserDirectory;
use whio_core::{app::AppState, facades::SourceTags};
use whio_library::{
    artwork::ArtworkService,
    catalogue::{
        CatalogueCandidate, CatalogueProvider, CatalogueSearch, CompletionService, LibraryService,
        ProviderError as CatalogueProviderError, SearchService,
    },
    domain::ProviderKind,
    sources::SourceQueries,
    test_support::{
        CatalogueWrite, DuplicateReport, LibraryRead, PostgresTrackRepository, SourceLookup,
        StateStore,
    },
};
use whio_platform::request::RequestContext;
use whio_playback::{
    PlaybackProvider, PlaybackSource, ResolvedPlayback, StreamingService, providers::ProviderError,
};
use whio_playlists::PlaylistService;
use whio_queue::RestoreQueueService;

#[derive(Clone, Default)]
pub struct Capture(pub Arc<Mutex<Vec<u8>>>);

impl std::io::Write for Capture {
    fn write(&mut self, buffer: &[u8]) -> std::io::Result<usize> {
        self.0.lock().unwrap().extend_from_slice(buffer);

        Ok(buffer.len())
    }

    fn flush(&mut self) -> std::io::Result<()> {
        Ok(())
    }
}

impl<'a> tracing_subscriber::fmt::MakeWriter<'a> for Capture {
    type Writer = Capture;

    fn make_writer(&'a self) -> Self::Writer {
        self.clone()
    }
}

pub const TEST_REQUEST_ID: &str = "550e8400-e29b-41d4-a716-446655440000";

pub mod credentials;
pub use credentials::{
    NATIVE_AUTH_QUERY, credential_service, credential_service_with_known_api_key,
    credential_service_with_known_app_password,
    credential_service_with_known_app_password_and_throttle,
    credential_service_with_storage_failure,
};

mod media;
pub use media::{delivery, pictured_flac};

/// the url of a test pool's own database, for code that connects by url.
pub fn database_url(pool: &PgPool) -> String {
    use sqlx::ConnectOptions;
    let database = pool
        .connect_options()
        .get_database()
        .expect("a test pool names its database")
        .to_owned();
    <sqlx::postgres::PgConnectOptions as std::str::FromStr>::from_str(
        &std::env::var("DATABASE_URL").expect("DATABASE_URL"),
    )
    .expect("DATABASE_URL is a postgres URL")
    .database(&database)
    .to_url_lossy()
    .to_string()
}

// the single place test suites assemble app state; new services are wired
// here once instead of in every suite
pub fn router(
    credential: whio_auth::Access,
    search: Arc<SearchService>,
    library: Arc<LibraryService>,
    playback: Arc<StreamingService>,
) -> Router {
    router_with_source_tags(credential, search, library, playback, SourceTags::Off)
}

pub fn router_with_source_tags(
    credential: whio_auth::Access,
    search: Arc<SearchService>,
    library: Arc<LibraryService>,
    playback: Arc<StreamingService>,
    tags: SourceTags,
) -> Router {
    whio_core::app::router(
        AppState::new(credential, search, library, playback).with_source_tags(tags),
    )
}

pub fn router_with_artwork(
    credential: whio_auth::Access,
    search: Arc<SearchService>,
    library: Arc<LibraryService>,
    playback: Arc<StreamingService>,
    artwork: Arc<ArtworkService>,
) -> Router {
    whio_core::app::router(
        AppState::new(credential, search, library, playback).with_artwork(artwork),
    )
}

pub fn router_with_completion(
    credential: whio_auth::Access,
    search: Arc<SearchService>,
    library: Arc<LibraryService>,
    completion: Arc<CompletionService>,
    playback: Arc<StreamingService>,
) -> Router {
    whio_core::app::router(
        AppState::new(credential, search, library, playback).with_completion(completion),
    )
}

pub fn router_with_playlists(
    credential: whio_auth::Access,
    search: Arc<SearchService>,
    library: Arc<LibraryService>,
    playlists: Arc<PlaylistService>,
    playback: Arc<StreamingService>,
) -> Router {
    whio_core::app::router(
        AppState::new(credential, search, library, playback).with_playlists(playlists),
    )
}

pub fn router_with_managed_playlists(
    pool: sqlx::PgPool,
    credential: whio_auth::Access,
    search: Arc<SearchService>,
    library: Arc<LibraryService>,
    playlists: Arc<PlaylistService>,
    playback: Arc<StreamingService>,
) -> Router {
    let managed = Arc::new(
        whio_playlists::managed::control::ManagedPlaylistControlService::new(
            pool,
            whio_platform::clock::Clock::system(),
        ),
    );
    whio_core::app::router(
        AppState::new(credential, search, library, playback)
            .with_playlists(playlists)
            .with_managed_playlists(managed),
    )
}

pub fn router_with_queue(
    credential: whio_auth::Access,
    search: Arc<SearchService>,
    library: Arc<LibraryService>,
    queue: Arc<RestoreQueueService>,
    playback: Arc<StreamingService>,
) -> Router {
    whio_core::app::router(AppState::new(credential, search, library, playback).with_queue(queue))
}

struct StubProvider {
    responses: Mutex<VecDeque<Result<Vec<CatalogueCandidate>, CatalogueProviderError>>>,
}

#[async_trait]
impl CatalogueProvider for StubProvider {
    async fn search_tracks(
        &self,
        _search: &CatalogueSearch,
        _context: &RequestContext,
    ) -> Result<Vec<CatalogueCandidate>, CatalogueProviderError> {
        self.responses
            .lock()
            .unwrap()
            .pop_front()
            .expect("controlled provider has a response for each search call")
    }
}

#[async_trait]
impl PlaybackProvider for StubProvider {
    fn kind(&self) -> ProviderKind {
        ProviderKind::YoutubeMusic
    }

    async fn resolve(
        &self,
        _source: &PlaybackSource,
        _user: Option<&Uuid>,
        _context: &RequestContext,
    ) -> Result<Option<ResolvedPlayback>, ProviderError> {
        Ok(None)
    }
}

// a real isolated SQL store backs storage-dependent HTTP fixtures
pub struct StorePorts {
    pub store: Arc<PostgresTrackRepository>,
}

impl StorePorts {
    pub fn new(pool: PgPool) -> Self {
        Self {
            store: Arc::new(PostgresTrackRepository::new(pool)),
        }
    }

    pub fn listens(&self) -> Arc<dyn whio_listens::ListenStore> {
        Arc::new(whio_listens::PostgresListenStore::new(
            self.store.pool().clone(),
        ))
    }

    pub fn library(&self) -> Arc<dyn LibraryRead> {
        Arc::clone(&self.store) as Arc<dyn LibraryRead>
    }

    pub fn catalogue(&self) -> Arc<dyn CatalogueWrite> {
        Arc::clone(&self.store) as Arc<dyn CatalogueWrite>
    }

    pub fn sources(&self) -> Arc<dyn SourceLookup> {
        Arc::clone(&self.store) as Arc<dyn SourceLookup>
    }

    pub fn state(&self) -> Arc<dyn StateStore> {
        Arc::clone(&self.store) as Arc<dyn StateStore>
    }

    pub fn reports(&self) -> Arc<dyn DuplicateReport> {
        Arc::clone(&self.store) as Arc<dyn DuplicateReport>
    }

    pub fn catalogue_service(
        &self,
        providers: Vec<Arc<dyn CatalogueProvider>>,
    ) -> (Arc<SearchService>, Arc<LibraryService>) {
        let search = Arc::new(SearchService::with_providers(
            self.library(),
            self.catalogue(),
            self.sources(),
            self.state(),
            providers,
        ));
        let library = Arc::new(LibraryService::new(
            self.library(),
            self.sources(),
            self.state(),
        ));

        (search, library)
    }

    pub fn bare_catalogue(&self) -> (Arc<SearchService>, Arc<LibraryService>) {
        let search = Arc::new(SearchService::new(
            self.library(),
            self.catalogue(),
            self.sources(),
            self.state(),
        ));
        let library = Arc::new(LibraryService::new(
            self.library(),
            self.sources(),
            self.state(),
        ));

        (search, library)
    }

    pub fn source_queries(&self) -> Arc<SourceQueries> {
        Arc::new(SourceQueries::new(self.sources()))
    }

    pub fn streaming(&self, providers: Vec<Arc<dyn PlaybackProvider>>) -> Arc<StreamingService> {
        Arc::new(StreamingService::new(
            self.source_queries(),
            providers,
            delivery(),
        ))
    }
}

// Each HTTP test supplies a disposable database through #[sqlx::test(migrator = "whio_db::MIGRATOR")].

pub fn services(
    pool: PgPool,
    responses: Vec<Result<Vec<CatalogueCandidate>, CatalogueProviderError>>,
) -> (
    Arc<SearchService>,
    Arc<LibraryService>,
    Arc<StreamingService>,
) {
    let has_catalogue_responses = !responses.is_empty();
    let provider = Arc::new(StubProvider {
        responses: Mutex::new(responses.into()),
    });
    let ports = StorePorts::new(pool);
    let (search, library) = if has_catalogue_responses {
        ports.catalogue_service(vec![Arc::clone(&provider) as Arc<dyn CatalogueProvider>])
    } else {
        ports.bare_catalogue()
    };
    let playback = ports.streaming(vec![provider as Arc<dyn PlaybackProvider>]);
    (search, library, playback)
}

pub fn app(
    pool: PgPool,
    responses: Vec<Result<Vec<CatalogueCandidate>, CatalogueProviderError>>,
) -> Router {
    let (search, library, playback) = services(pool, responses);

    router(credential_service(), search, library, playback)
}

pub fn keep_callsites_interested() {
    static ONCE: std::sync::Once = std::sync::Once::new();
    ONCE.call_once(|| {
        tracing::subscriber::set_global_default(SometimesInterested)
            .expect("no other test installs a global subscriber");
    });
}

struct SometimesInterested;

impl tracing::Subscriber for SometimesInterested {
    fn register_callsite(
        &self,
        _metadata: &'static tracing::Metadata<'static>,
    ) -> tracing::subscriber::Interest {
        tracing::subscriber::Interest::sometimes()
    }

    fn max_level_hint(&self) -> Option<tracing::level_filters::LevelFilter> {
        Some(tracing::level_filters::LevelFilter::TRACE)
    }

    fn enabled(&self, _metadata: &tracing::Metadata<'_>) -> bool {
        false
    }

    fn new_span(&self, _attributes: &tracing::span::Attributes<'_>) -> tracing::span::Id {
        tracing::span::Id::from_u64(1)
    }

    fn record(&self, _span: &tracing::span::Id, _values: &tracing::span::Record<'_>) {}

    fn record_follows_from(&self, _span: &tracing::span::Id, _follows: &tracing::span::Id) {}

    fn event(&self, _event: &tracing::Event<'_>) {}

    fn enter(&self, _span: &tracing::span::Id) {}

    fn exit(&self, _span: &tracing::span::Id) {}
}

/// the postgres restore queue store over a test pool
pub fn queue_store(pool: &PgPool) -> Arc<dyn whio_queue::RestoreQueueStore> {
    Arc::new(whio_queue::PostgresQueueStore::new(pool.clone()))
}
