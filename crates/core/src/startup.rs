use std::{future::Future, sync::Arc};

use async_trait::async_trait;

use super::config::Config;
use whio_integrations::{
    listenbrainz::ListenBrainzAdapter, musicbrainz::client::MusicBrainzClient,
};
use whio_library::{
    ArtworkStore, EnrichmentGuard, PostgresTrackRepository, catalogue::LibraryService,
    domain::TrackId, library::LibraryRegistrationError,
};
use whio_listens::DeliveryStore;
use whio_listens::destinations::DestinationValidator;
use whio_metadata::{METADATA_ADAPTER_VERSION, storage::PostgresMetadataStore};
use whio_playback::{TrackDurationError, TrackDurations, providers::ProviderError};

pub async fn shutdown_signal() {
    let ctrl_c = async {
        tokio::signal::ctrl_c()
            .await
            .expect("failed to install Ctrl-C handler");
    };

    #[cfg(unix)]
    let terminate = async {
        let mut signal = tokio::signal::unix::signal(tokio::signal::unix::SignalKind::terminate())
            .expect("failed to install SIGTERM handler");

        signal.recv().await;
    };

    #[cfg(not(unix))]
    let terminate = std::future::pending::<()>();

    tokio::select! {
        _ = ctrl_c => {}
        _ = terminate => {}
    }

    tracing::info!("shutdown signal received");
}

pub struct LibraryTrackDurations(pub Arc<LibraryService>);

#[async_trait]
impl TrackDurations for LibraryTrackDurations {
    async fn duration_ms(&self, track: &TrackId) -> Result<Option<u64>, TrackDurationError> {
        self.0
            .track(track)
            .await
            .map(|track| track.and_then(|track| track.duration_ms()))
            .map_err(|_| TrackDurationError::Library)
    }
}

pub async fn prepare_cache_dir(dir: &std::path::Path) -> std::io::Result<std::path::PathBuf> {
    tokio::fs::create_dir_all(dir).await?;
    let root = tokio::fs::canonicalize(dir).await?;
    // strip the verbatim prefix windows adds, so joined paths stay ordinary.
    Ok(dunce_path(root))
}

pub fn dunce_path(path: std::path::PathBuf) -> std::path::PathBuf {
    #[cfg(windows)]
    {
        let text = path.to_string_lossy();
        if let Some(stripped) = text.strip_prefix(r"\\?\")
            && !stripped.starts_with("UNC")
        {
            return std::path::PathBuf::from(stripped);
        }
    }
    path
}

pub struct WorkerState {
    pub metadata: Arc<whio_metadata::MetadataService>,
    pub subjects: Option<Arc<dyn whio_metadata::SubjectSource>>,
    pub delivery: Option<Arc<whio_listens::delivery::DeliveryService>>,
    pub acquisition: Option<Arc<whio_acquisition::service::AcquisitionService>>,
    pub playlists: Option<Arc<crate::playlists::PlaylistJobs>>,
}

pub fn worker_state(config: &Config, pool: sqlx::PgPool) -> Result<WorkerState, ProviderError> {
    let youtube_transport = ytm_transport(config)?;
    let listenbrainz = Arc::new(ListenBrainzAdapter::new().map_err(ProviderError::request)?);
    let musicbrainz = musicbrainz_client(config)?;
    let destinations = Arc::new(whio_listens::destinations::service(
        pool.clone(),
        Some(config.credential_key.clone()),
        destination_validator(&listenbrainz),
    ));
    let w4 = build_w4(
        config,
        pool.clone(),
        &youtube_transport,
        &listenbrainz,
        &destinations,
        musicbrainz.as_ref(),
    )?;
    let catalogue_providers: Vec<Arc<dyn whio_library::catalogue::CatalogueProvider>> =
        youtube_transport
            .as_ref()
            .map(|transport| {
                vec![
                    Arc::new(whio_integrations::ytm::catalogue::YtmCatalogue::new(Some(
                        Arc::clone(transport),
                    ))) as Arc<dyn whio_library::catalogue::CatalogueProvider>,
                ]
            })
            .unwrap_or_default();
    let enabled_providers: Vec<&'static str> = if youtube_transport.is_some() {
        vec![whio_library::domain::YOUTUBE_MUSIC_PROVIDER_ID]
    } else {
        Vec::new()
    };
    let music = crate::music::construct(crate::music::LibraryWiring {
        pool: pool.clone(),
        providers: catalogue_providers,
        enabled_providers,
        dedup_mode: config.dedup_mode,
        search_response_budget: config.search_response_budget,
        media_roots: Vec::new(),
        artwork_host_suffixes: config.artwork_host_suffixes.clone(),
        w4,
    });
    let llm_client = llm_client(config)?;
    let playlists = youtube_transport.as_ref().map(|transport| {
        let pacer = Arc::new(whio_integrations::ytm::transport::YtmPacer::background());
        let taste = crate::playlists::taste_service(pool.clone(), llm_client.clone());
        Arc::new(crate::playlists::PlaylistJobs {
            refresher: crate::playlists::refresher(
                pool.clone(),
                transport,
                &pacer,
                Arc::clone(&music.materializer),
            ),
            personalized: crate::playlists::personalized_refresher(
                pool.clone(),
                transport,
                &pacer,
                Arc::clone(&music.materializer),
                Arc::clone(&taste),
                llm_client.clone(),
            ),
            taste,
            pool: pool.clone(),
        })
    });
    let acquisition = crate::acquisition::build(
        config,
        pool,
        Arc::clone(&music.library),
        Arc::clone(&music.completion),
        musicbrainz.as_ref(),
    )?;

    Ok(WorkerState {
        metadata: music.metadata.ok_or_else(missing_metadata)?,
        subjects: Some(music.subjects),
        delivery: music.delivery,
        acquisition,
        playlists,
    })
}

pub fn musicbrainz_client(
    config: &Config,
) -> Result<Option<Arc<MusicBrainzClient>>, ProviderError> {
    config
        .integrations
        .musicbrainz
        .as_ref()
        .map(|musicbrainz| MusicBrainzClient::new(musicbrainz).map(Arc::new))
        .transpose()
        .map_err(ProviderError::request)
}

pub fn ytm_transport(
    config: &Config,
) -> Result<Option<Arc<whio_resolver_api::apis::configuration::Configuration>>, ProviderError> {
    config
        .integrations
        .ytm
        .as_ref()
        .map(|ytm| {
            whio_integrations::ytm::transport::resolver_client(
                ytm.url.clone(),
                ytm.connect_timeout,
                ytm.total_timeout,
            )
        })
        .transpose()
}

pub fn llm_client(
    config: &Config,
) -> Result<Option<Arc<dyn whio_llm::client::LlmChatClient>>, ProviderError> {
    config
        .integrations
        .llm
        .as_ref()
        .map(|llm_cfg| {
            whio_llm::client::OpenAiCompatClient::new(llm_cfg.clone())
                .map(|client| Arc::new(client) as Arc<dyn whio_llm::client::LlmChatClient>)
                .map_err(ProviderError::request)
        })
        .transpose()
}

pub fn missing_metadata() -> ProviderError {
    ProviderError::request(std::io::Error::other(
        "the metadata service could not be constructed",
    ))
}

pub fn destination_validator(adapter: &Arc<ListenBrainzAdapter>) -> Arc<dyn DestinationValidator> {
    Arc::clone(adapter) as Arc<dyn DestinationValidator>
}

pub fn listen_sender(
    adapter: &Arc<ListenBrainzAdapter>,
) -> Arc<dyn whio_listens::delivery::ListenSender> {
    Arc::clone(adapter) as Arc<dyn whio_listens::delivery::ListenSender>
}

pub fn spawn_capability_warmer(capabilities: Arc<whio_metadata::CapabilitySnapshot>) {
    tokio::spawn(async move {
        let mut ticker = tokio::time::interval(whio_metadata::capabilities::CAPABILITY_TTL / 2);
        ticker.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Delay);

        loop {
            ticker.tick().await;

            if let Err(error) = capabilities.current(chrono::Utc::now()).await {
                tracing::debug!(%error, "the metadata capability advertisement is unavailable");
            }
        }
    });
}

pub fn build_w4(
    config: &Config,
    pool: sqlx::PgPool,
    youtube_transport: &Option<Arc<whio_resolver_api::apis::configuration::Configuration>>,
    listenbrainz: &Arc<ListenBrainzAdapter>,
    destinations: &Arc<whio_listens::destinations::DestinationService>,
    musicbrainz: Option<&Arc<MusicBrainzClient>>,
) -> Result<crate::music::W4Dependencies, ProviderError> {
    let mut providers: Vec<Arc<dyn whio_metadata::DocumentProvider>> = Vec::new();
    if let Some(transport) = youtube_transport {
        providers.push(Arc::new(
            whio_integrations::ytm::documents::ResolverDocuments::new(
                whio_metadata::selection::YOUTUBE_MUSIC.to_owned(),
                Arc::clone(transport),
            ),
        ));
    }
    if let Some(client) = musicbrainz {
        let documents = whio_integrations::musicbrainz::artist::MusicBrainzDocuments::with_client(
            Arc::clone(client),
        );
        for provider_id in [
            whio_metadata::selection::MUSICBRAINZ,
            whio_metadata::selection::WIKIPEDIA,
            whio_metadata::selection::COMMONS,
        ] {
            providers.push(Arc::new(documents.for_provider(provider_id)));
        }
    }
    if let Some(config) = config.integrations.audiodb.as_ref() {
        providers.push(Arc::new(
            whio_integrations::audiodb::AudioDbDocuments::new(config)
                .map_err(ProviderError::request)?,
        ));
    }
    if let Some(config) = config.integrations.listenbrainz_documents.as_ref() {
        providers.push(Arc::new(
            whio_integrations::listenbrainz::documents_artist::ListenBrainzDocuments::new(
                config,
                Arc::clone(listenbrainz.limiter()),
            )
            .map_err(ProviderError::request)?,
        ));
    }
    let documents =
        Arc::new(whio_metadata::DocumentProviders::new(providers).map_err(ProviderError::request)?);
    let capability_source: Arc<dyn whio_metadata::CapabilitySource> =
        Arc::clone(&documents) as Arc<dyn whio_metadata::CapabilitySource>;
    let capabilities = Arc::new(whio_metadata::CapabilitySnapshot::new(
        capability_source,
        whio_metadata::capabilities::CAPABILITY_TTL,
    ));
    spawn_capability_warmer(Arc::clone(&capabilities));

    let guard: Arc<dyn EnrichmentGuard> = Arc::new(PostgresTrackRepository::new(pool.clone()));
    let metadata = {
        let store = Arc::new(PostgresMetadataStore::new(
            pool.clone(),
            Arc::clone(&guard),
            config.metadata_store_budget_bytes,
        ));

        Some(crate::music::MetadataWiring {
            store,
            documents,
            capabilities,
            order: config.metadata_source_order.clone(),
            adapter_version: METADATA_ADAPTER_VERSION.to_owned(),
            jitter: Arc::new(whio_metadata::freshness::SystemJitter::new()),
        })
    };

    let artwork_store: Arc<PostgresTrackRepository> =
        Arc::new(PostgresTrackRepository::new(pool.clone()));
    let artwork_cache = Some(crate::music::ArtworkCacheWiring {
        store: Arc::clone(&artwork_store) as Arc<dyn ArtworkStore>,
        root: config.artwork_cache_dir.clone(),
        budget_bytes: config.artwork_cache_bytes,
    });

    let delivery_store: Arc<dyn DeliveryStore> =
        Arc::new(whio_listens::PostgresDeliveryStore::new(pool.clone()));
    let delivery_source: Arc<dyn whio_listens::delivery::ListenSource> =
        Arc::new(whio_listens::delivery::LibraryListenSource::new(Arc::new(
            PostgresTrackRepository::new(pool.clone()),
        )));
    let sender: Arc<dyn whio_listens::delivery::ListenSender> = listen_sender(listenbrainz);
    let delivery_destinations: Arc<dyn whio_listens::delivery::DeliveryDestinations> =
        Arc::new(IdentityDestinations::new(Arc::clone(destinations)));

    Ok(crate::music::W4Dependencies {
        metadata,
        artwork_cache,
        delivery: Some(crate::music::DeliveryWiring {
            store: delivery_store,
            source: delivery_source,
            sender,
            destinations: delivery_destinations,
        }),
    })
}

struct IdentityDestinations {
    destinations: Arc<whio_listens::destinations::DestinationService>,
}

impl IdentityDestinations {
    fn new(destinations: Arc<whio_listens::destinations::DestinationService>) -> Self {
        Self { destinations }
    }
}

#[async_trait::async_trait]
impl whio_listens::delivery::DeliveryDestinations for IdentityDestinations {
    async fn enabled_destinations(
        &self,
        user_id: uuid::Uuid,
    ) -> Result<Vec<(uuid::Uuid, String)>, whio_listens::delivery::DeliveryError> {
        self.destinations
            .enabled_destinations(user_id)
            .await
            .map_err(destination_failure)
    }

    async fn enabled_credential(
        &self,
        user_id: uuid::Uuid,
        provider_id: &str,
    ) -> Result<
        Option<whio_listens::destinations::DestinationCredential>,
        whio_listens::delivery::DeliveryError,
    > {
        self.destinations
            .enabled_credential(user_id, provider_id)
            .await
            .map_err(destination_failure)
    }
}

pub fn destination_failure(
    error: whio_listens::destinations::DestinationError,
) -> whio_listens::delivery::DeliveryError {
    use whio_listens::delivery::DeliveryError;

    match error {
        whio_listens::destinations::DestinationError::Disabled => DeliveryError::Unavailable,
        whio_listens::destinations::DestinationError::Unavailable => {
            DeliveryError::ProviderUnavailable
        }
        whio_listens::destinations::DestinationError::InvalidCredential => {
            DeliveryError::CredentialRejected
        }
        whio_listens::destinations::DestinationError::Repository(_)
        | whio_listens::destinations::DestinationError::NotFound
        | whio_listens::destinations::DestinationError::AlreadyConnected
        | whio_listens::destinations::DestinationError::Unsupported => DeliveryError::Disabled,
    }
}

pub async fn register_then_scan<T>(
    registration: impl Future<Output = Result<T, LibraryRegistrationError>>,
    start_scan: impl FnOnce(),
) -> Result<(), LibraryRegistrationError> {
    registration.await?;
    start_scan();
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
    use whio_library::test_support::TrackRepositoryError;
    use whio_metadata::{CapabilityError, CapabilitySource, Snapshot};

    struct CountingCapabilities(Arc<AtomicUsize>);

    #[async_trait::async_trait]
    impl CapabilitySource for CountingCapabilities {
        async fn fetch(&self) -> Result<Snapshot, CapabilityError> {
            self.0.fetch_add(1, Ordering::SeqCst);

            Ok(Snapshot::new(Vec::new()))
        }
    }

    #[tokio::test]
    async fn the_capability_warmer_holds_an_advertisement_before_any_read() {
        let calls = Arc::new(AtomicUsize::new(0));
        let snapshot = Arc::new(whio_metadata::CapabilitySnapshot::new(
            Arc::new(CountingCapabilities(Arc::clone(&calls))),
            whio_metadata::capabilities::CAPABILITY_TTL,
        ));

        spawn_capability_warmer(Arc::clone(&snapshot));

        for _ in 0..10_000 {
            if calls.load(Ordering::SeqCst) > 0 {
                break;
            }
            tokio::task::yield_now().await;
        }

        assert!(calls.load(Ordering::SeqCst) > 0);
        assert!(snapshot.held(chrono::Utc::now()).is_some());
    }

    #[tokio::test]
    async fn a_failed_registration_stops_startup_before_the_scanner_starts() {
        let started = Arc::new(AtomicBool::new(false));
        let flag = Arc::clone(&started);

        let result = register_then_scan(
            async {
                Err::<Vec<whio_library::library::Library>, _>(LibraryRegistrationError::Store(
                    TrackRepositoryError::Unavailable,
                ))
            },
            move || flag.store(true, Ordering::SeqCst),
        )
        .await;

        assert!(matches!(
            result,
            Err(LibraryRegistrationError::Store(
                TrackRepositoryError::Unavailable
            ))
        ));
        assert!(!started.load(Ordering::SeqCst));
    }

    #[tokio::test]
    async fn a_successful_registration_starts_the_scanner_afterwards() {
        let started = Arc::new(AtomicBool::new(false));
        let flag = Arc::clone(&started);

        let result =
            register_then_scan(async { Ok(()) }, move || flag.store(true, Ordering::SeqCst)).await;

        assert!(result.is_ok());
        assert!(started.load(Ordering::SeqCst));
    }

    #[test]
    fn the_destination_validator_and_listen_sender_share_one_adapter_allocation() {
        let adapter = Arc::new(ListenBrainzAdapter::new().unwrap());
        let validator = destination_validator(&adapter);
        let sender = listen_sender(&adapter);

        assert_eq!(Arc::strong_count(&adapter), 3);
        assert_eq!(
            Arc::as_ptr(&validator) as *const (),
            Arc::as_ptr(&sender) as *const ()
        );
        assert!(Arc::ptr_eq(adapter.limiter(), adapter.limiter()));
    }

    #[cfg(feature = "postgres-integration")]
    #[sqlx::test(migrator = "whio_db::MIGRATOR")]
    async fn the_startup_sequence_registers_before_a_real_scan(pool: sqlx::PgPool) {
        use whio_library::{
            library::{LibraryRegistration, LibraryRegistry, ScanMode, ScanService},
            test_support::{
                CatalogueWrite, LibraryStore, PostgresLibraryStore, PostgresTrackRepository,
                SourceLookup,
            },
        };

        let migrated: bool = sqlx::query_scalar("SELECT to_regclass('libraries') IS NOT NULL")
            .fetch_one(&pool)
            .await
            .unwrap();
        assert!(migrated);
        let registered_before: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM libraries")
            .fetch_one(&pool)
            .await
            .unwrap();
        assert_eq!(registered_before, 0);

        let root = std::env::temp_dir().join(format!("whio-startup-{}", uuid::Uuid::now_v7()));
        std::fs::create_dir_all(&root).unwrap();
        std::fs::copy(
            std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
                .join("../library/tests/fixtures/tagged.flac"),
            root.join("a.flac"),
        )
        .unwrap();

        let registrations = [LibraryRegistration::new(
            "music".to_owned(),
            vec![root.clone()],
        )];
        let library_store: Arc<dyn LibraryStore> =
            Arc::new(PostgresLibraryStore::new(pool.clone()));
        let registry = LibraryRegistry::new(library_store);
        let tracks = Arc::new(PostgresTrackRepository::new(pool.clone()));
        let scanner = ScanService::new(
            Arc::clone(&tracks) as Arc<dyn CatalogueWrite>,
            Arc::clone(&tracks) as Arc<dyn SourceLookup>,
            registry.scan_roots(&registrations),
        );

        register_then_scan(registry.register(&registrations), || {
            scanner.start();
            scanner.trigger(ScanMode::Incremental);
        })
        .await
        .unwrap();

        let libraries = registry.libraries().await.unwrap();
        assert_eq!(libraries.len(), 1);
        assert_eq!(libraries[0].label(), "music");
        assert_eq!(libraries[0].numeric_id(), 1);

        let mut report = None;
        for _ in 0..1_000_000 {
            if let Some(last) = scanner.status().last_report {
                report = Some(last);
                break;
            }
            tokio::task::yield_now().await;
        }
        let report = report.expect("the started scanner completed a scan");
        assert_eq!(report.indexed, 1);

        let recorded: String = sqlx::query_scalar(
            "SELECT source_scope FROM track_sources WHERE provider_id = 'local'",
        )
        .fetch_one(&pool)
        .await
        .unwrap();
        assert_eq!(recorded, format!("named:{}", root.display()));
        assert_eq!(registry.scopes_for("music").await.unwrap(), vec![recorded]);

        std::fs::remove_dir_all(&root).unwrap();
    }
}
