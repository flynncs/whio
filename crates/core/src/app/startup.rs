use std::{future::Future, net::SocketAddr, sync::Arc, time::Duration};

use async_trait::async_trait;
use tokio::net::TcpListener;

use super::config::Config;
use crate::features::listens::DeliveryStore;
use crate::{
    app::{AppState, database::Database},
    features::{
        auth::users,
        listens::destinations::DestinationValidator,
        metadata::{METADATA_ADAPTER_VERSION, storage::PostgresMetadataStore},
        music_library::{
            ArtworkStore, EnrichmentGuard, PostgresTrackRepository,
            catalogue::{CatalogueProvider, LibraryService},
            domain::{TrackId, YOUTUBE_MUSIC_PROVIDER_ID},
            library::LibraryRegistrationError,
        },
        playback::{
            CatalogueNextTracks, PlaybackProvider, StreamingService, TrackDurationError,
            TrackDurations,
            activity::PlaybackActivityService,
            delivery::StreamDelivery,
            media::{self, HttpMediaFetcher},
            providers::{LocalPlaybackProvider, ProviderError},
        },
    },
    integrations::{
        listenbrainz::ListenBrainzAdapter,
        musicbrainz::client::MusicBrainzClient,
        ytm::{
            catalogue::YtmCatalogue,
            editorial::{DEFAULT_EDITORIAL_CONCURRENCY, YtmEditorial},
            playback::YtmPlayback,
        },
    },
};

pub(crate) async fn shutdown_signal() {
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

pub async fn run() -> Result<(), Box<dyn std::error::Error>> {
    let config = Config::from_env()?;

    crate::platform::telemetry::init(&config.telemetry);

    let database = Arc::new(Database::connect(&config.database_url).await?);
    let _spool_directory =
        crate::features::playback::delivery::SpoolDirectory::open(&config.spool_dir).await?;
    let state = build_state(&config, database.clone()).await?;
    let listener = TcpListener::bind(config.bind_address).await?;

    tracing::info!(address = %config.bind_address, "listening");

    let scanner = state.scanner_handle();
    register_then_scan(state.library_registry().register(&config.libraries), || {
        scanner.start();
        scanner.trigger(crate::features::music_library::library::ScanMode::Incremental);
    })
    .await?;

    let media_roots = state.library_registry().scan_roots(&config.libraries);
    let _watcher = if media_roots.is_empty() {
        None
    } else {
        match crate::features::music_library::library::watch(&media_roots, Arc::clone(&scanner)) {
            Ok(watcher) => Some(watcher),
            Err(error) => {
                tracing::warn!(%error, "media watcher could not start");
                None
            }
        }
    };

    axum::serve(
        listener,
        crate::app::router(state).into_make_service_with_connect_info::<SocketAddr>(),
    )
    .with_graceful_shutdown(shutdown_signal())
    .await?;

    Ok(())
}

async fn build_state(config: &Config, database: Arc<Database>) -> Result<AppState, ProviderError> {
    let transport = ytm_transport(config)?;
    let ytm_playback = Arc::new(YtmPlayback::new(transport.clone()));
    let ytm_catalogue = Arc::new(YtmCatalogue::new(transport.clone()));

    let access = crate::features::auth::Access {
        directory: Arc::new(users::directory(database.pool())),
        native: Arc::new(match &config.oidc {
            Some(oidc) => crate::features::auth::sessions::service(database.pool())
                .with_trusted_origin(&oidc.public_url),
            None => crate::features::auth::sessions::service(database.pool()),
        }),
        facades: Arc::new(crate::features::auth::app_logins::credentials(
            database.pool(),
            config.credential_key.clone(),
            config.auth_failure_throttle,
        )),
    };
    let (catalogue_providers, enabled_providers): (
        Vec<Arc<dyn CatalogueProvider>>,
        Vec<&'static str>,
    ) = if config.integrations.ytm.is_some() {
        (
            vec![ytm_catalogue as Arc<dyn CatalogueProvider>],
            vec![YOUTUBE_MUSIC_PROVIDER_ID],
        )
    } else {
        (Vec::new(), Vec::new())
    };

    let listenbrainz = Arc::new(
        crate::integrations::listenbrainz::ListenBrainzAdapter::new()
            .map_err(ProviderError::request)?,
    );
    let musicbrainz = musicbrainz_client(config)?;
    let destinations = Arc::new(crate::features::listens::destinations::service(
        database.pool(),
        Some(config.credential_key.clone()),
        destination_validator(&listenbrainz),
    ));

    let w4 = build_w4(
        config,
        database.pool(),
        &transport,
        &listenbrainz,
        &destinations,
        musicbrainz.as_ref(),
    )?;

    let music = crate::app::music::construct(crate::app::music::LibraryWiring {
        pool: database.pool(),
        providers: catalogue_providers,
        enabled_providers,
        dedup_mode: config.dedup_mode,
        search_response_budget: config.search_response_budget,
        media_roots: config.media_roots(),
        artwork_host_suffixes: config.artwork_host_suffixes.clone(),
        w4,
    });

    let youtube_media_suffixes = vec![config.youtube_media_suffix.clone()];
    let fetcher = Arc::new(HttpMediaFetcher::with_allowed_host_suffixes(
        media::client(media::host_suffix_redirect_policy(
            youtube_media_suffixes.clone(),
        )),
        youtube_media_suffixes,
    ));
    let converter = Arc::new(
        crate::features::playback::media::FfmpegConverter::probe(
            config.ffmpeg_binary.clone(),
            config.max_playback_conversions,
        )
        .await
        .with_work_dir(config.spool_dir.clone()),
    );
    let media_cache = media_cache(config, database.pool()).await;
    let delivery = StreamDelivery::new(
        fetcher,
        config.spool_dir.clone(),
        config.max_playback_sessions,
    )
    .with_spool_limits(config.max_spool_bytes, config.spool_budget_bytes)
    .with_spool_idle(Duration::from_secs(config.playback_spool_idle_seconds))
    .with_hls_segmenter(converter.hls_segmenter())
    .with_converter(converter)
    .with_client_formats(config.client_formats.clone())
    .with_exact_length_wait(config.playback_exact_length_wait)
    .with_track_durations(Arc::new(LibraryTrackDurations(Arc::clone(&music.library))));
    let delivery = Arc::new(match media_cache.as_ref() {
        Some(cache) => delivery.with_media_cache(Arc::clone(cache)),
        None => delivery,
    });
    let local = Arc::new(LocalPlaybackProvider::new(Arc::clone(&music.sources)));
    let streaming = StreamingService::new(
        Arc::clone(&music.sources),
        vec![
            local as Arc<dyn PlaybackProvider>,
            ytm_playback as Arc<dyn PlaybackProvider>,
        ],
        delivery,
    );
    let streaming = match media_cache {
        Some(cache) => streaming.with_media_cache(cache),
        None => streaming,
    };
    let streaming = Arc::new(streaming.with_prefetch(
        Arc::new(CatalogueNextTracks::new(
            Arc::clone(&music.queue),
            Arc::clone(&music.library),
        )),
        config.playback_prefetch_tracks,
    ));

    let playback_activity = Arc::new(PlaybackActivityService::new(
        Arc::clone(&music.listen),
        Arc::clone(&music.library),
    ));
    let acquisition = crate::app::acquisition::build(
        config,
        database.pool(),
        Arc::clone(&music.library),
        Arc::clone(&music.completion),
        musicbrainz.as_ref(),
    )?;
    let transcode_signer = Arc::new(crate::features::playback::TranscodeSigner::from_key(
        config
            .credential_key
            .derive_subkey(b"whio-transcode-token-v1"),
    ));
    let mut state =
        AppState::with_database(access, music.search, music.library, streaming, database)
            .with_completion(music.completion)
            .with_playlists(music.playlists)
            .with_queue(music.queue)
            .with_listen(Arc::clone(&music.listen))
            .with_playback_activity(playback_activity)
            .with_artwork(music.artwork)
            .with_library_state(music.activity)
            .with_scanner(music.scanner)
            .with_library_registry(music.library_registry)
            .with_discovery(music.discovery)
            .with_metadata_defaults(
                config.metadata_artist_profile.clone(),
                config.metadata_language.clone(),
            )
            .with_destinations(destinations)
            .with_source_tags(config.source_tags)
            .with_playlist_naming(config.playlist_naming)
            .with_client_formats(config.client_formats.clone())
            .with_transcode_signer(transcode_signer)
            .with_acquisition(acquisition)
            .with_client_ip_policy(crate::platform::client_ip::ClientIpPolicy {
                trusted_proxies: config.trusted_proxies.clone(),
            });

    if let Some(delivery) = music.delivery.as_ref() {
        state = state.with_delivery(Arc::clone(delivery));
    }
    if let Some(metadata) = music.metadata.as_ref() {
        state = state.with_metadata_service(Arc::clone(metadata));
    }
    if let Some(oidc) = &config.oidc {
        let login = crate::features::auth::sessions::OidcLogin::new(
            crate::integrations::oidc::OidcClient::new(oidc.clone()),
            config.credential_key.clone(),
            state.access().native,
            crate::platform::clock::Clock::system(),
        );
        state = state.with_oidc_login(Arc::new(login));
    }
    if let Some(t) = transport.as_ref() {
        state = state.with_editorial(Arc::new(YtmEditorial::new(
            Some(Arc::clone(t)),
            DEFAULT_EDITORIAL_CONCURRENCY,
        )));
    }

    Ok(state)
}

struct LibraryTrackDurations(Arc<LibraryService>);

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

/// the persistent playback cache, when enabled and its directory is usable.
/// a directory that cannot be created disables the cache instead of failing
/// startup: playback still works, just without replays from disk.
async fn media_cache(
    config: &Config,
    pool: sqlx::PgPool,
) -> Option<Arc<crate::features::playback::cache::MediaCache>> {
    let settings = config.playback_cache.as_ref()?;
    let root = match prepare_cache_dir(&settings.dir).await {
        Ok(root) => root,
        Err(error) => {
            tracing::warn!(
                %error,
                path = %settings.dir.display(),
                "playback cache directory is unusable; the cache is disabled"
            );
            return None;
        }
    };
    tracing::info!(
        path = %root.display(),
        max_bytes = settings.max_bytes,
        ttl_days = settings.ttl.as_secs() / 86_400,
        "playback cache enabled"
    );
    Some(Arc::new(crate::features::playback::cache::MediaCache::new(
        root,
        Arc::new(crate::features::playback::cache::PgPlaybackCacheStore::new(
            pool,
        )),
    )))
}

pub(crate) async fn prepare_cache_dir(
    dir: &std::path::Path,
) -> std::io::Result<std::path::PathBuf> {
    tokio::fs::create_dir_all(dir).await?;
    let root = tokio::fs::canonicalize(dir).await?;
    // strip the verbatim prefix windows adds, so joined paths stay ordinary.
    Ok(dunce_path(root))
}

fn dunce_path(path: std::path::PathBuf) -> std::path::PathBuf {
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

pub(crate) struct WorkerState {
    pub(crate) metadata: Arc<crate::features::metadata::MetadataService>,
    pub(crate) subjects: Option<Arc<dyn crate::features::metadata::SubjectSource>>,
    pub(crate) delivery: Option<Arc<crate::features::listens::delivery::DeliveryService>>,
    pub(crate) acquisition: Option<Arc<crate::features::acquisition::service::AcquisitionService>>,
    pub(crate) playlists: Option<Arc<crate::app::playlists::PlaylistJobs>>,
}

pub(crate) fn worker_state(
    config: &Config,
    pool: sqlx::PgPool,
) -> Result<WorkerState, ProviderError> {
    let youtube_transport = ytm_transport(config)?;
    let listenbrainz = Arc::new(ListenBrainzAdapter::new().map_err(ProviderError::request)?);
    let musicbrainz = musicbrainz_client(config)?;
    let destinations = Arc::new(crate::features::listens::destinations::service(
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
    let catalogue_providers: Vec<
        Arc<dyn crate::features::music_library::catalogue::CatalogueProvider>,
    > = youtube_transport
        .as_ref()
        .map(|transport| {
            vec![
                Arc::new(crate::integrations::ytm::catalogue::YtmCatalogue::new(
                    Some(Arc::clone(transport)),
                ))
                    as Arc<dyn crate::features::music_library::catalogue::CatalogueProvider>,
            ]
        })
        .unwrap_or_default();
    let enabled_providers: Vec<&'static str> = if youtube_transport.is_some() {
        vec![crate::features::music_library::domain::YOUTUBE_MUSIC_PROVIDER_ID]
    } else {
        Vec::new()
    };
    let music = crate::app::music::construct(crate::app::music::LibraryWiring {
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
        let taste = crate::app::playlists::taste_service(pool.clone(), llm_client.clone());
        Arc::new(crate::app::playlists::PlaylistJobs {
            refresher: crate::app::playlists::refresher(
                pool.clone(),
                transport,
                Arc::clone(&music.materializer),
            ),
            personalized: crate::app::playlists::personalized_refresher(
                pool.clone(),
                transport,
                Arc::clone(&music.materializer),
                Arc::clone(&taste),
                llm_client.clone(),
            ),
            taste,
            pool: pool.clone(),
        })
    });
    let acquisition = crate::app::acquisition::build(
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

fn musicbrainz_client(config: &Config) -> Result<Option<Arc<MusicBrainzClient>>, ProviderError> {
    config
        .integrations
        .musicbrainz
        .as_ref()
        .map(|musicbrainz| MusicBrainzClient::new(musicbrainz).map(Arc::new))
        .transpose()
        .map_err(ProviderError::request)
}

fn ytm_transport(
    config: &Config,
) -> Result<Option<Arc<whio_resolver_api::apis::configuration::Configuration>>, ProviderError> {
    config
        .integrations
        .ytm
        .as_ref()
        .map(|ytm| {
            crate::integrations::ytm::transport::resolver_client(
                ytm.url.clone(),
                ytm.connect_timeout,
                ytm.total_timeout,
            )
        })
        .transpose()
}

fn llm_client(
    config: &Config,
) -> Result<Option<Arc<dyn crate::integrations::llm::client::LlmChatClient>>, ProviderError> {
    config
        .integrations
        .llm
        .as_ref()
        .map(|llm_cfg| {
            crate::integrations::llm::client::OpenAiCompatClient::new(llm_cfg.clone())
                .map(|client| {
                    Arc::new(client) as Arc<dyn crate::integrations::llm::client::LlmChatClient>
                })
                .map_err(ProviderError::request)
        })
        .transpose()
}

fn missing_metadata() -> ProviderError {
    ProviderError::request(std::io::Error::other(
        "the metadata service could not be constructed",
    ))
}

fn destination_validator(adapter: &Arc<ListenBrainzAdapter>) -> Arc<dyn DestinationValidator> {
    Arc::clone(adapter) as Arc<dyn DestinationValidator>
}

fn listen_sender(
    adapter: &Arc<ListenBrainzAdapter>,
) -> Arc<dyn crate::features::listens::delivery::ListenSender> {
    Arc::clone(adapter) as Arc<dyn crate::features::listens::delivery::ListenSender>
}

fn spawn_capability_warmer(capabilities: Arc<crate::features::metadata::CapabilitySnapshot>) {
    tokio::spawn(async move {
        let mut ticker =
            tokio::time::interval(crate::features::metadata::capabilities::CAPABILITY_TTL / 2);
        ticker.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Delay);

        loop {
            ticker.tick().await;

            if let Err(error) = capabilities.current(chrono::Utc::now()).await {
                tracing::debug!(%error, "the metadata capability advertisement is unavailable");
            }
        }
    });
}

fn build_w4(
    config: &Config,
    pool: sqlx::PgPool,
    youtube_transport: &Option<Arc<whio_resolver_api::apis::configuration::Configuration>>,
    listenbrainz: &Arc<ListenBrainzAdapter>,
    destinations: &Arc<crate::features::listens::destinations::DestinationService>,
    musicbrainz: Option<&Arc<MusicBrainzClient>>,
) -> Result<crate::app::music::W4Dependencies, ProviderError> {
    let mut providers: Vec<Arc<dyn crate::features::metadata::DocumentProvider>> = Vec::new();
    if let Some(transport) = youtube_transport {
        providers.push(Arc::new(
            crate::integrations::ytm::documents::ResolverDocuments::new(
                crate::features::metadata::selection::YOUTUBE_MUSIC.to_owned(),
                Arc::clone(transport),
            ),
        ));
    }
    if let Some(client) = musicbrainz {
        let documents = crate::integrations::musicbrainz::artist::MusicBrainzDocuments::with_client(
            Arc::clone(client),
        );
        for provider_id in [
            crate::features::metadata::selection::MUSICBRAINZ,
            crate::features::metadata::selection::WIKIPEDIA,
            crate::features::metadata::selection::COMMONS,
        ] {
            providers.push(Arc::new(documents.for_provider(provider_id)));
        }
    }
    if let Some(config) = config.integrations.audiodb.as_ref() {
        providers.push(Arc::new(
            crate::integrations::audiodb::AudioDbDocuments::new(config)
                .map_err(ProviderError::request)?,
        ));
    }
    if let Some(config) = config.integrations.listenbrainz_documents.as_ref() {
        providers.push(Arc::new(
            crate::integrations::listenbrainz::documents_artist::ListenBrainzDocuments::new(
                config,
                Arc::clone(listenbrainz.limiter()),
            )
            .map_err(ProviderError::request)?,
        ));
    }
    let documents = Arc::new(
        crate::features::metadata::DocumentProviders::new(providers)
            .map_err(ProviderError::request)?,
    );
    let capability_source: Arc<dyn crate::features::metadata::CapabilitySource> =
        Arc::clone(&documents) as Arc<dyn crate::features::metadata::CapabilitySource>;
    let capabilities = Arc::new(crate::features::metadata::CapabilitySnapshot::new(
        capability_source,
        crate::features::metadata::capabilities::CAPABILITY_TTL,
    ));
    spawn_capability_warmer(Arc::clone(&capabilities));

    let guard: Arc<dyn EnrichmentGuard> = Arc::new(PostgresTrackRepository::new(pool.clone()));
    let metadata = {
        let store = Arc::new(PostgresMetadataStore::new(
            pool.clone(),
            Arc::clone(&guard),
            config.metadata_store_budget_bytes,
        ));

        Some(crate::app::music::MetadataWiring {
            store,
            documents,
            capabilities,
            order: config.metadata_source_order.clone(),
            adapter_version: METADATA_ADAPTER_VERSION.to_owned(),
            jitter: Arc::new(crate::features::metadata::freshness::SystemJitter::new()),
        })
    };

    let artwork_store: Arc<PostgresTrackRepository> =
        Arc::new(PostgresTrackRepository::new(pool.clone()));
    let artwork_cache = Some(crate::app::music::ArtworkCacheWiring {
        store: Arc::clone(&artwork_store) as Arc<dyn ArtworkStore>,
        root: config.artwork_cache_dir.clone(),
        budget_bytes: config.artwork_cache_bytes,
    });

    let delivery_store: Arc<dyn DeliveryStore> = Arc::new(
        crate::features::listens::PostgresDeliveryStore::new(pool.clone()),
    );
    let delivery_source: Arc<dyn crate::features::listens::delivery::ListenSource> = Arc::new(
        crate::features::listens::delivery::LibraryListenSource::new(Arc::new(
            PostgresTrackRepository::new(pool.clone()),
        )),
    );
    let sender: Arc<dyn crate::features::listens::delivery::ListenSender> =
        listen_sender(listenbrainz);
    let delivery_destinations: Arc<dyn crate::features::listens::delivery::DeliveryDestinations> =
        Arc::new(IdentityDestinations::new(Arc::clone(destinations)));

    Ok(crate::app::music::W4Dependencies {
        metadata,
        artwork_cache,
        delivery: Some(crate::app::music::DeliveryWiring {
            store: delivery_store,
            source: delivery_source,
            sender,
            destinations: delivery_destinations,
        }),
    })
}

struct IdentityDestinations {
    destinations: Arc<crate::features::listens::destinations::DestinationService>,
}

impl IdentityDestinations {
    fn new(destinations: Arc<crate::features::listens::destinations::DestinationService>) -> Self {
        Self { destinations }
    }
}

#[async_trait::async_trait]
impl crate::features::listens::delivery::DeliveryDestinations for IdentityDestinations {
    async fn enabled_destinations(
        &self,
        user_id: uuid::Uuid,
    ) -> Result<Vec<(uuid::Uuid, String)>, crate::features::listens::delivery::DeliveryError> {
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
        Option<crate::features::listens::destinations::DestinationCredential>,
        crate::features::listens::delivery::DeliveryError,
    > {
        self.destinations
            .enabled_credential(user_id, provider_id)
            .await
            .map_err(destination_failure)
    }
}

fn destination_failure(
    error: crate::features::listens::destinations::DestinationError,
) -> crate::features::listens::delivery::DeliveryError {
    use crate::features::listens::delivery::DeliveryError;

    match error {
        crate::features::listens::destinations::DestinationError::Disabled => {
            DeliveryError::Unavailable
        }
        crate::features::listens::destinations::DestinationError::Unavailable => {
            DeliveryError::ProviderUnavailable
        }
        crate::features::listens::destinations::DestinationError::InvalidCredential => {
            DeliveryError::CredentialRejected
        }
        crate::features::listens::destinations::DestinationError::Repository(_)
        | crate::features::listens::destinations::DestinationError::NotFound
        | crate::features::listens::destinations::DestinationError::AlreadyConnected
        | crate::features::listens::destinations::DestinationError::Unsupported => {
            DeliveryError::Disabled
        }
    }
}

async fn register_then_scan<T>(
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
    use crate::features::metadata::{CapabilityError, CapabilitySource, Snapshot};
    use crate::features::music_library::test_support::TrackRepositoryError;
    use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};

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
        let snapshot = Arc::new(crate::features::metadata::CapabilitySnapshot::new(
            Arc::new(CountingCapabilities(Arc::clone(&calls))),
            crate::features::metadata::capabilities::CAPABILITY_TTL,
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
                Err::<Vec<crate::features::music_library::library::Library>, _>(
                    LibraryRegistrationError::Store(TrackRepositoryError::Unavailable),
                )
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
    #[sqlx::test]
    async fn the_startup_sequence_registers_before_a_real_scan(pool: sqlx::PgPool) {
        use crate::features::music_library::{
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
            std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/tagged.flac"),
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
