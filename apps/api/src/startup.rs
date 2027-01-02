use crate::AppState;
use std::{net::SocketAddr, sync::Arc, time::Duration};
use tokio::net::TcpListener;
use whio::auth::users;
use whio::core::config::Config;
use whio::core::database::Database;
use whio::core::startup::*;
use whio::integrations::ytm::{
    catalogue::YtmCatalogue,
    editorial::{DEFAULT_EDITORIAL_CONCURRENCY, YtmEditorial},
    playback::YtmPlayback,
};
use whio::library::{catalogue::CatalogueProvider, domain::YOUTUBE_MUSIC_PROVIDER_ID};
use whio::playback::{
    CatalogueNextTracks, PlaybackProvider, StreamingService,
    activity::PlaybackActivityService,
    delivery::StreamDelivery,
    media::{self, HttpMediaFetcher},
    providers::{LocalPlaybackProvider, ProviderError},
};

pub async fn run() -> Result<(), Box<dyn std::error::Error>> {
    let config = Config::from_env()?;

    whio::platform::telemetry::init(&config.telemetry);

    let database = Arc::new(Database::connect(&config.database_url).await?);
    let _spool_directory =
        whio::playback::delivery::SpoolDirectory::open(&config.spool_dir).await?;
    let state = build_state(&config, database.clone()).await?;
    let listener = TcpListener::bind(config.bind_address).await?;

    tracing::info!(address = %config.bind_address, "listening");

    let scanner = state.scanner_handle();
    register_then_scan(state.library_registry().register(&config.libraries), || {
        scanner.start();
        scanner.trigger(whio::library::library::ScanMode::Incremental);
    })
    .await?;

    let media_roots = state.library_registry().scan_roots(&config.libraries);
    let _watcher = if media_roots.is_empty() {
        None
    } else {
        match whio::library::library::watch(&media_roots, Arc::clone(&scanner)) {
            Ok(watcher) => Some(watcher),
            Err(error) => {
                tracing::warn!(%error, "media watcher could not start");
                None
            }
        }
    };

    axum::serve(
        listener,
        crate::router(state).into_make_service_with_connect_info::<SocketAddr>(),
    )
    .with_graceful_shutdown(shutdown_signal())
    .await?;

    Ok(())
}

async fn build_state(config: &Config, database: Arc<Database>) -> Result<AppState, ProviderError> {
    let transport = ytm_transport(config)?;
    let ytm_playback = Arc::new(YtmPlayback::new(transport.clone()));
    let ytm_catalogue = Arc::new(YtmCatalogue::new(transport.clone()));

    let access = whio::auth::Access {
        directory: Arc::new(users::directory(database.pool())),
        native: Arc::new(match &config.oidc {
            Some(oidc) => {
                whio::auth::sessions::service(database.pool()).with_trusted_origin(&oidc.public_url)
            }
            None => whio::auth::sessions::service(database.pool()),
        }),
        facades: Arc::new(whio::auth::app_logins::credentials(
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
        whio::integrations::listenbrainz::ListenBrainzAdapter::new()
            .map_err(ProviderError::request)?,
    );
    let musicbrainz = musicbrainz_client(config)?;
    let destinations = Arc::new(whio::listens::destinations::service(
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

    let music = whio::core::music::construct(whio::core::music::LibraryWiring {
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
        whio::playback::media::FfmpegConverter::probe(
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
    let acquisition = whio::core::acquisition::build(
        config,
        database.pool(),
        Arc::clone(&music.library),
        Arc::clone(&music.completion),
        musicbrainz.as_ref(),
    )?;
    let transcode_signer = Arc::new(whio::playback::TranscodeSigner::from_key(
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
            .with_web_dir(config.web_dir.clone())
            .with_client_ip_policy(whio::platform::client_ip::ClientIpPolicy {
                trusted_proxies: config.trusted_proxies.clone(),
            });

    if let Some(delivery) = music.delivery.as_ref() {
        state = state.with_delivery(Arc::clone(delivery));
    }
    if let Some(metadata) = music.metadata.as_ref() {
        state = state.with_metadata_service(Arc::clone(metadata));
    }
    if let Some(oidc) = &config.oidc {
        let login = whio::auth::sessions::OidcLogin::new(
            whio::oidc::OidcClient::new(oidc.clone()),
            config.credential_key.clone(),
            state.access().native,
            whio::platform::clock::Clock::system(),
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

/// the persistent playback cache, when enabled and its directory is usable.
/// a directory that cannot be created disables the cache instead of failing
/// startup: playback still works, just without replays from disk.
async fn media_cache(
    config: &Config,
    pool: sqlx::PgPool,
) -> Option<Arc<whio::playback::cache::MediaCache>> {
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
    Some(Arc::new(whio::playback::cache::MediaCache::new(
        root,
        Arc::new(whio::playback::cache::PgPlaybackCacheStore::new(pool)),
    )))
}
