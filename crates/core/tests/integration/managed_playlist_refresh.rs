//! Editorial playlist refreshes over Postgres and a fake resolver: studio
//! upgrades in place, failure keeps the last tracks, and the worker runs a
//! queued refresh.

use std::{
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
    },
    time::Duration,
};

use axum::{
    Json, Router,
    extract::State,
    http::StatusCode,
    response::{IntoResponse, Response},
    routing::{get, post},
};
use chrono::Utc;
use serde_json::{Value, json};
use sqlx::PgPool;
use uuid::Uuid;
use whio_core::features::listens::{ListenExtent, ListenOrigin, ListenStore, ListenSubmission};
use whio_core::{
    app::{
        database::Database,
        music::{LibraryWiring, W4Dependencies, construct},
    },
    features::{
        music_library::{
            PostgresTrackRepository,
            catalogue::{CatalogueProvider, DedupMode},
            domain::{LOCAL_PROVIDER_ID, ProviderId, SourceIdentity, SourceScope, TrackMetadata},
            test_support::CatalogueWrite,
        },
        playlists::{
            jobs::{PLAYLISTS_QUEUE, enqueue_personalized_refresh, enqueue_refresh},
            managed::{
                EditorialRefresher, ManagedPlaylist, ManagedPlaylistKind, ManagedPlaylistProvision,
                ManagedPlaylistService, ManagedTags, NamingGroup, PostgresManagedPlaylistStore,
                PostgresRecordingLookup, RefreshCadence, RefreshError, RefreshOutcome,
                RefreshRunStatus, TemplateKey,
            },
        },
    },
    integrations::ytm::{catalogue::YtmCatalogue, editorial::YtmEditorial, transport},
};
use whio_platform::clock::Clock;
use whio_resolver_api::apis::configuration::Configuration;

use crate::support::worker::Worker;

#[derive(Clone, Default)]
struct Fake {
    songs_found: Arc<AtomicBool>,
    playlist_down: Arc<AtomicBool>,
}

fn row(id: &str, title: &str, artist: &str, duration: u64, video_type: &str) -> Value {
    json!({
        "source": {"provider_id": "youtube_music", "external_id": id},
        "title": title,
        "artists": [{"name": artist}],
        "duration_ms": duration,
        "video_type": video_type,
    })
}

fn hot_hits() -> Value {
    json!({
        "source": {"provider_id": "youtube_music", "external_id": "RDCLAK5uy_hot"},
        "title": "Hot Hits",
        "author": "YouTube Music",
        "item_count": 2,
        "artwork_url": "https://art.test/hot.jpg",
    })
}

async fn capabilities() -> Json<Value> {
    Json(json!({
        "contract_version": "1",
        "providers": [{"provider_id": "youtube_music", "capabilities": [
            "catalogue.search",
            "catalogue.playlist-search",
            "catalogue.playlist",
        ]}],
    }))
}

async fn playlist_search() -> Json<Value> {
    Json(json!({"results": [hot_hits()]}))
}

async fn playlist(State(fake): State<Fake>) -> Response {
    if fake.playlist_down.load(Ordering::SeqCst) {
        return (
            StatusCode::SERVICE_UNAVAILABLE,
            Json(json!({"code": "provider_unavailable", "message": "down", "request_id": "r"})),
        )
            .into_response();
    }
    Json(json!({
        "playlist": hot_hits(),
        "results": [
            row("ATVsong", "Song A", "Artist A", 200_000, "atv"),
            row("OMV1", "Espresso (Official Video)", "Sabrina Carpenter", 185_000, "omv"),
        ],
    }))
    .into_response()
}

async fn search(State(fake): State<Fake>) -> Json<Value> {
    let results = if fake.songs_found.load(Ordering::SeqCst) {
        vec![row("ATV1", "Espresso", "Sabrina Carpenter", 175_000, "atv")]
    } else {
        Vec::new()
    };
    Json(json!({"results": results}))
}

async fn serve(fake: Fake) -> String {
    let app = Router::new()
        .route("/v1/capabilities", get(capabilities))
        .route("/v1/catalogue/search", post(search))
        .route("/v1/catalogue/playlist-search", post(playlist_search))
        .route("/v1/catalogue/playlist", post(playlist))
        .with_state(fake);
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let base = format!("http://{}", listener.local_addr().unwrap());
    tokio::spawn(async move {
        axum::serve(listener, app).await.unwrap();
    });
    base
}

fn configuration(base: &str) -> Arc<Configuration> {
    transport::resolver_client(
        base.parse().unwrap(),
        Duration::from_secs(2),
        Duration::from_secs(5),
    )
    .unwrap()
}

fn service(pool: &PgPool) -> Arc<ManagedPlaylistService> {
    Arc::new(ManagedPlaylistService::new(
        Arc::new(PostgresManagedPlaylistStore::new(pool.clone())),
        Clock::system(),
    ))
}

fn refresher(pool: &PgPool, base: &str) -> EditorialRefresher {
    let music = construct(LibraryWiring {
        pool: pool.clone(),
        providers: Vec::new(),
        enabled_providers: Vec::new(),
        dedup_mode: DedupMode::Off,
        search_response_budget: Duration::from_secs(3),
        media_roots: Vec::new(),
        artwork_host_suffixes: Vec::new(),
        w4: W4Dependencies {
            metadata: None,
            artwork_cache: None,
            delivery: None,
        },
    });
    let transport = configuration(base);
    EditorialRefresher::new(
        service(pool),
        Arc::new(YtmEditorial::new(Some(Arc::clone(&transport)), 2)),
        Arc::new(PostgresRecordingLookup::new(pool.clone())),
        music.materializer,
        Clock::system(),
    )
    .with_song_search(Arc::new(YtmCatalogue::new(Some(transport))) as Arc<dyn CatalogueProvider>)
}

async fn provision_hot_hits(service: &ManagedPlaylistService) -> ManagedPlaylist {
    let curator = service.ensure_system_curator().await.unwrap();
    service
        .provision(
            &ManagedPlaylistProvision::new(
                curator,
                "Hot Hits",
                None,
                true,
                "test.hot_hits",
                ManagedPlaylistKind::EditorialChart,
                Some("Charts"),
                &[],
                json!({"origin": "search", "query": "Hot Hits", "max_tracks": 10}),
                86_400,
                Utc::now(),
                true,
            )
            .unwrap(),
        )
        .await
        .unwrap()
}

async fn entries(pool: &PgPool, playlist: &ManagedPlaylist) -> Vec<Uuid> {
    sqlx::query_scalar(
        "SELECT track_id FROM playlist_entries WHERE playlist_id = $1 ORDER BY position",
    )
    .bind(playlist.playlist_id.as_uuid())
    .fetch_all(pool)
    .await
    .unwrap()
}

async fn sources(pool: &PgPool, track: Uuid) -> Vec<String> {
    sqlx::query_scalar(
        "SELECT external_id FROM track_sources WHERE track_id = $1 ORDER BY external_id",
    )
    .bind(track)
    .fetch_all(pool)
    .await
    .unwrap()
}

#[sqlx::test(migrator = "whio_db::MIGRATOR")]
async fn a_music_video_upgrades_in_place_and_failures_keep_the_tracks(pool: PgPool) {
    let fake = Fake::default();
    let base = serve(fake.clone()).await;
    let refresher = refresher(&pool, &base);
    let playlists = refresher.playlists().clone();
    let playlist = provision_hot_hits(&playlists).await;

    // No studio recording yet: the music video is kept.
    let first = refresher.refresh(&playlist.playlist_id).await.unwrap();
    assert!(matches!(
        first,
        RefreshOutcome::Refreshed {
            tracks: 2,
            status: RefreshRunStatus::Succeeded
        }
    ));
    let tracks = entries(&pool, &playlist).await;
    assert_eq!(tracks.len(), 2);
    assert_eq!(sources(&pool, tracks[1]).await, ["OMV1"]);

    // The studio recording appears: the same track now plays it.
    fake.songs_found.store(true, Ordering::SeqCst);
    refresher.refresh(&playlist.playlist_id).await.unwrap();
    assert_eq!(entries(&pool, &playlist).await, tracks);
    assert_eq!(sources(&pool, tracks[1]).await, ["ATV1"]);

    let refreshed = playlists
        .find(&playlist.playlist_id)
        .await
        .unwrap()
        .unwrap();
    assert_eq!(refreshed.playlist_id, playlist.playlist_id);
    // daily cadence: the next refresh is the coming 00:00Z, not now + 24h
    assert!(refreshed.next_refresh_at > Utc::now());
    assert!(refreshed.next_refresh_at <= Utc::now() + chrono::TimeDelta::hours(24));
    assert_eq!(
        refreshed.next_refresh_at.time(),
        chrono::NaiveTime::MIN,
        "aligned to midnight UTC"
    );
    assert_eq!(
        refreshed
            .artwork_source_url
            .as_ref()
            .map(|url| url.as_str()),
        Some("https://art.test/hot.jpg")
    );
    assert_eq!(
        refreshed.artwork_revision, 1,
        "unchanged artwork is not bumped"
    );

    // The source goes away: the run fails and the tracks stay.
    fake.playlist_down.store(true, Ordering::SeqCst);
    let error = refresher.refresh(&playlist.playlist_id).await.unwrap_err();
    assert!(matches!(error, RefreshError::Unavailable(_)), "{error:?}");
    assert!(error.is_retryable());
    assert_eq!(entries(&pool, &playlist).await, tracks);
    let failed = playlists
        .find(&playlist.playlist_id)
        .await
        .unwrap()
        .unwrap();
    assert!(failed.last_error.is_some());
    assert_eq!(failed.track_count, 2);

    let runs = playlists
        .list_runs(&playlist.playlist_id, 10)
        .await
        .unwrap();
    assert_eq!(
        runs.iter().map(|run| run.status).collect::<Vec<_>>(),
        [
            RefreshRunStatus::Failed,
            RefreshRunStatus::Succeeded,
            RefreshRunStatus::Succeeded
        ]
    );
    let summary = runs[1].summary_json.as_ref().unwrap();
    assert_eq!(summary["music_videos"], 1);
    assert_eq!(summary["studio_matches"], 1);
    assert_eq!(runs[2].summary_json.as_ref().unwrap()["kept_videos"], 1);
}

#[sqlx::test(migrator = "whio_db::MIGRATOR")]
async fn the_worker_runs_a_queued_refresh(pool: PgPool) {
    Database::connect(&crate::support::worker::database_url(&pool))
        .await
        .expect("the worker's own migrations");
    let fake = Fake::default();
    fake.songs_found.store(true, Ordering::SeqCst);
    let base = serve(fake).await;
    let playlists = service(&pool);
    let playlist = provision_hot_hits(&playlists).await;

    let mut worker = Worker::start_with(
        &pool,
        PLAYLISTS_QUEUE,
        &[
            ("WHIO_YOUTUBE_ENABLED", "true"),
            ("WHIO_YOUTUBE_RESOLVER_URL", base.as_str()),
        ],
    );
    worker.await_health("/health/ready", 200).await;
    enqueue_refresh(&pool, *playlist.playlist_id.as_uuid())
        .await
        .unwrap();

    let deadline = tokio::time::Instant::now() + Duration::from_secs(30);
    loop {
        let runs = playlists.list_runs(&playlist.playlist_id, 5).await.unwrap();
        if let Some(run) = runs.first()
            && run.status != RefreshRunStatus::Running
        {
            assert_eq!(run.status, RefreshRunStatus::Succeeded, "{}", worker.log());
            assert_eq!(run.tracks_written, Some(2));
            break;
        }
        assert!(
            tokio::time::Instant::now() < deadline,
            "the refresh never finished:\n{}",
            worker.log()
        );
        tokio::time::sleep(Duration::from_millis(50)).await;
    }
    assert_eq!(entries(&pool, &playlist).await.len(), 2);
}

#[sqlx::test(migrator = "whio_db::MIGRATOR")]
async fn the_worker_runs_a_queued_personalized_on_repeat_refresh(pool: PgPool) {
    Database::connect(&crate::support::worker::database_url(&pool))
        .await
        .expect("the worker's own migrations");
    let base = serve(Fake::default()).await;

    let user_id = Uuid::now_v7();
    sqlx::query("INSERT INTO users (id, username, display_name) VALUES ($1, $2, $3)")
        .bind(user_id)
        .bind("worker_repeat")
        .bind("Worker Repeat")
        .execute(&pool)
        .await
        .unwrap();

    let repo = PostgresTrackRepository::new(pool.clone());
    let now = Utc::now();
    for i in 1..=5 {
        let track = repo
            .get_or_create(
                SourceIdentity::new(
                    ProviderId::new(LOCAL_PROVIDER_ID.to_owned()).unwrap(),
                    SourceScope::Named("/music".to_owned()),
                    format!("repeat-{i}.flac"),
                )
                .unwrap(),
                TrackMetadata::from_names(
                    format!("Repeat Song {i}"),
                    vec![format!("Repeat Artist {i}")],
                    Some(200_000),
                )
                .unwrap(),
            )
            .await
            .unwrap();
        whio_core::features::listens::PostgresListenStore::new(repo.pool().clone())
            .submit_listen(&ListenSubmission::new(
                user_id,
                ListenOrigin::Native,
                track.id().clone(),
                now - chrono::TimeDelta::hours(i),
                None,
                Some(ListenExtent::new(0, 180_000, true)),
            ))
            .await
            .unwrap();
    }

    let playlists = service(&pool);
    let playlist = playlists
        .provision(&ManagedPlaylistProvision {
            owner_id: user_id,
            template_key: TemplateKey::new("personal.on_repeat").unwrap(),
            kind: ManagedPlaylistKind::OnRepeat,
            name: "On Repeat".to_owned(),
            comment: None,
            naming_group: NamingGroup::optional(Some("Made for You")).unwrap(),
            tags: ManagedTags::from_raw(&["repeat".to_owned()]),
            source_spec: json!({"max_tracks": 10, "min_tracks": 5}),
            cadence: RefreshCadence::from_seconds(86_400).unwrap(),
            next_refresh_at: now,
            readonly: true,
            public: false,
        })
        .await
        .unwrap();

    let mut worker = Worker::start_with(
        &pool,
        PLAYLISTS_QUEUE,
        &[
            ("WHIO_YOUTUBE_ENABLED", "true"),
            ("WHIO_YOUTUBE_RESOLVER_URL", base.as_str()),
        ],
    );
    worker.await_health("/health/ready", 200).await;
    enqueue_personalized_refresh(&pool, *playlist.playlist_id.as_uuid())
        .await
        .unwrap();

    let deadline = tokio::time::Instant::now() + Duration::from_secs(30);
    loop {
        let runs = playlists.list_runs(&playlist.playlist_id, 5).await.unwrap();
        if let Some(run) = runs.first()
            && run.status != RefreshRunStatus::Running
        {
            assert_eq!(run.status, RefreshRunStatus::Succeeded, "{}", worker.log());
            assert_eq!(run.tracks_written, Some(5));
            break;
        }
        assert!(
            tokio::time::Instant::now() < deadline,
            "the personalized refresh never finished:\n{}",
            worker.log()
        );
        tokio::time::sleep(Duration::from_millis(50)).await;
    }
    assert_eq!(entries(&pool, &playlist).await.len(), 5);
}
