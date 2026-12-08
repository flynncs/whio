//! The editorial resolver adapter against a fake resolver: conversion,
//! response bounds, timeouts and its own concurrency budget.

use std::{
    sync::{
        Arc,
        atomic::{AtomicUsize, Ordering},
    },
    time::{Duration, Instant},
};

use axum::{
    Json, Router,
    extract::State,
    http::StatusCode,
    response::{IntoResponse, Response},
    routing::{get, post},
};
use serde_json::{Value, json};
use whio_core::{
    features::{
        music_library::{
            catalogue::{
                CatalogueProvider, CatalogueSearch, ProviderError, SearchLimit, SearchQuery,
            },
            domain::{ProviderId, SourceIdentity, SourceScope},
        },
        playlists::managed::editorial::{
            ChartCountry, EditorialCatalogue, PlaylistSearch, PlaylistSearchScope,
            PlaylistTrackLimit, VideoType, WatchRadioLimit,
        },
    },
    integrations::ytm::{catalogue::YtmCatalogue, editorial::YtmEditorial, transport},
};
use whio_platform::request::{RequestContext, RequestId};
use whio_resolver_api::apis::configuration::Configuration;

const ALL_CAPABILITIES: &[&str] = &[
    "catalogue.search",
    "catalogue.charts",
    "catalogue.mood-categories",
    "catalogue.mood-playlists",
    "catalogue.playlist-search",
    "catalogue.playlist",
    "catalogue.watch-radio",
];

#[derive(Clone)]
struct Fake {
    capabilities: Vec<&'static str>,
    requests: Arc<AtomicUsize>,
    in_flight: Arc<AtomicUsize>,
    max_in_flight: Arc<AtomicUsize>,
    playlist_delay: Duration,
    playlist_status: StatusCode,
    search_results: usize,
}

impl Fake {
    fn new() -> Self {
        Self {
            capabilities: ALL_CAPABILITIES.to_vec(),
            requests: Arc::default(),
            in_flight: Arc::default(),
            max_in_flight: Arc::default(),
            playlist_delay: Duration::ZERO,
            playlist_status: StatusCode::OK,
            search_results: 1,
        }
    }
}

fn playlist_row(id: &str, title: &str, artwork: &str) -> Value {
    json!({
        "source": {"provider_id": "youtube_music", "external_id": id},
        "title": title,
        "author": "YouTube Music",
        "item_count": 100,
        "artwork_url": artwork,
    })
}

async fn capabilities(State(fake): State<Fake>) -> Json<Value> {
    Json(json!({
        "contract_version": "1",
        "providers": [{"provider_id": "youtube_music", "capabilities": fake.capabilities}],
    }))
}

async fn charts(State(fake): State<Fake>, Json(body): Json<Value>) -> Json<Value> {
    fake.requests.fetch_add(1, Ordering::SeqCst);
    Json(json!({
        "country": body["country"],
        "playlists": [playlist_row("PLtop100", "Top 100 Songs", "https://art.test/top.jpg")],
        "genres": [playlist_row("PLhiphop", "Hip Hop", "file:///etc/passwd")],
        "artists": [{
            "source": {"provider_id": "youtube_music", "external_id": "UCsabrina"},
            "name": "Sabrina Carpenter",
        }],
    }))
}

async fn mood_categories(State(fake): State<Fake>) -> Json<Value> {
    fake.requests.fetch_add(1, Ordering::SeqCst);
    Json(json!({
        "sections": [{
            "title": "Moods & moments",
            "categories": [{"title": "Workout", "params": "ggMPworkout"}],
        }],
    }))
}

async fn mood_playlists(State(fake): State<Fake>, Json(body): Json<Value>) -> Json<Value> {
    fake.requests.fetch_add(1, Ordering::SeqCst);
    assert_eq!(body["params"], "ggMPworkout");
    Json(
        json!({"results": [playlist_row("RDCLAK5uy_beast", "Beast Mode", "https://art.test/b.jpg")]}),
    )
}

async fn playlist_search(State(fake): State<Fake>, Json(body): Json<Value>) -> Json<Value> {
    fake.requests.fetch_add(1, Ordering::SeqCst);
    assert_eq!(body["scope"], "featured");
    let rows = (0..fake.search_results)
        .map(|index| {
            playlist_row(
                &format!("RDCLAK5uy_{index}"),
                "Gym Music",
                "https://art.test/g.jpg",
            )
        })
        .collect::<Vec<_>>();
    Json(json!({"results": rows}))
}

async fn playlist(State(fake): State<Fake>, Json(body): Json<Value>) -> Response {
    fake.requests.fetch_add(1, Ordering::SeqCst);
    let now = fake.in_flight.fetch_add(1, Ordering::SeqCst) + 1;
    fake.max_in_flight.fetch_max(now, Ordering::SeqCst);
    tokio::time::sleep(fake.playlist_delay).await;
    fake.in_flight.fetch_sub(1, Ordering::SeqCst);
    if fake.playlist_status != StatusCode::OK {
        return (
            fake.playlist_status,
            Json(json!({"code": "source_not_found", "message": "The source is unavailable", "request_id": "r"})),
        )
            .into_response();
    }
    Json(json!({
        "playlist": playlist_row(body["source"]["external_id"].as_str().unwrap(), "Gym Music", "https://art.test/g.jpg"),
        "results": [
            {
                "source": {"provider_id": "youtube_music", "external_id": "ATVtrack001"},
                "title": "Studio Track",
                "artists": [{"name": "Doechii"}],
                "duration_ms": 192000,
                "video_type": "atv",
            },
            {
                "source": {"provider_id": "youtube_music", "external_id": "OMVtrack002"},
                "title": "Official Video",
                "artists": [{"name": "Kendrick Lamar"}],
                "video_type": "omv",
            },
        ],
    }))
    .into_response()
}

async fn search(State(fake): State<Fake>) -> Json<Value> {
    fake.requests.fetch_add(1, Ordering::SeqCst);
    Json(json!({
        "results": [{
            "source": {"provider_id": "youtube_music", "external_id": "song-1"},
            "title": "Instant Crush",
            "artists": [{"name": "Daft Punk"}],
        }],
    }))
}

async fn serve(fake: Fake) -> (String, tokio::task::JoinHandle<()>) {
    let app = Router::new()
        .route("/v1/capabilities", get(capabilities))
        .route("/v1/catalogue/search", post(search))
        .route("/v1/catalogue/charts", post(charts))
        .route("/v1/catalogue/mood-categories", get(mood_categories))
        .route("/v1/catalogue/mood-playlists", post(mood_playlists))
        .route("/v1/catalogue/playlist-search", post(playlist_search))
        .route("/v1/catalogue/playlist", post(playlist))
        .route("/v1/catalogue/watch-radio", post(playlist))
        .with_state(fake);
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let base = format!("http://{}", listener.local_addr().unwrap());
    let task = tokio::spawn(async move {
        axum::serve(listener, app).await.unwrap();
    });
    (base, task)
}

fn configuration(base: &str) -> Arc<Configuration> {
    transport::resolver_client(
        base.parse().unwrap(),
        Duration::from_secs(2),
        Duration::from_secs(5),
    )
    .unwrap()
}

fn context() -> RequestContext {
    RequestContext::new(RequestId::new("request-editorial".to_owned()).unwrap())
}

fn gym() -> SourceIdentity {
    SourceIdentity::new(
        ProviderId::new("youtube_music".to_owned()).unwrap(),
        SourceScope::Global,
        "RDCLAK5uy_gym".to_owned(),
    )
    .unwrap()
}

fn limit(tracks: u16) -> PlaylistTrackLimit {
    PlaylistTrackLimit::new(tracks).unwrap()
}

#[tokio::test]
async fn editorial_operations_convert_resolver_results() {
    let fake = Fake::new();
    let (base, server) = serve(fake.clone()).await;
    let editorial = YtmEditorial::new(Some(configuration(&base)), 2);

    let charts = editorial
        .charts(&ChartCountry::new("nz").unwrap(), &context())
        .await
        .unwrap();
    assert_eq!(charts.country.as_str(), "NZ");
    assert_eq!(charts.playlists[0].source.external_id(), "PLtop100");
    assert_eq!(charts.playlists[0].item_count, Some(100));
    assert_eq!(
        charts.playlists[0]
            .artwork
            .as_ref()
            .map(|art| art.reference()),
        Some("https://art.test/top.jpg")
    );
    assert!(
        charts.genres[0].artwork.is_none(),
        "a non-web artwork URL is dropped"
    );
    assert_eq!(charts.artists[0].name(), "Sabrina Carpenter");

    let moods = editorial.mood_categories(&context()).await.unwrap();
    assert_eq!(moods[0].categories[0].params.as_str(), "ggMPworkout");

    let playlists = editorial
        .mood_playlists(&moods[0].categories[0].params, &context())
        .await
        .unwrap();
    assert_eq!(playlists[0].title, "Beast Mode");

    let found = editorial
        .search_playlists(
            &PlaylistSearch::new("gym", 5, PlaylistSearchScope::Featured).unwrap(),
            &context(),
        )
        .await
        .unwrap();
    assert_eq!(found[0].source.external_id(), "RDCLAK5uy_0");

    let tracks = editorial
        .fetch_playlist(&gym(), limit(100), &context())
        .await
        .unwrap();
    assert_eq!(tracks.playlist.title, "Gym Music");
    assert_eq!(
        tracks
            .tracks
            .iter()
            .map(|track| (track.candidate.source().external_id(), track.video_type))
            .collect::<Vec<_>>(),
        [
            ("ATVtrack001", Some(VideoType::Atv)),
            ("OMVtrack002", Some(VideoType::Omv)),
        ]
    );
    assert_eq!(tracks.tracks[0].candidate.duration_ms(), Some(192_000));
    server.abort();
}

#[tokio::test]
async fn unadvertised_operations_make_no_operation_request() {
    let mut fake = Fake::new();
    fake.capabilities = vec!["catalogue.search"];
    let (base, server) = serve(fake.clone()).await;
    let editorial = YtmEditorial::new(Some(configuration(&base)), 2);

    assert!(matches!(
        editorial.charts(&ChartCountry::global(), &context()).await,
        Err(ProviderError::UnsupportedProvider)
    ));
    assert!(matches!(
        editorial.mood_categories(&context()).await,
        Err(ProviderError::UnsupportedProvider)
    ));
    assert!(matches!(
        editorial
            .fetch_playlist(&gym(), limit(10), &context())
            .await,
        Err(ProviderError::UnsupportedProvider)
    ));
    assert_eq!(fake.requests.load(Ordering::SeqCst), 0);
    server.abort();
}

#[tokio::test]
async fn another_providers_playlist_is_refused_before_any_request() {
    let fake = Fake::new();
    let (base, server) = serve(fake.clone()).await;
    let editorial = YtmEditorial::new(Some(configuration(&base)), 2);
    let foreign = SourceIdentity::new(
        ProviderId::new("spotify".to_owned()).unwrap(),
        SourceScope::Global,
        "37i9dQZF1DX".to_owned(),
    )
    .unwrap();

    assert!(matches!(
        editorial
            .fetch_playlist(&foreign, limit(10), &context())
            .await,
        Err(ProviderError::UnsupportedProvider)
    ));
    assert_eq!(fake.requests.load(Ordering::SeqCst), 0);
    server.abort();
}

#[tokio::test]
async fn responses_longer_than_the_request_allows_are_rejected() {
    let mut fake = Fake::new();
    fake.search_results = 3;
    let (base, server) = serve(fake).await;
    let editorial = YtmEditorial::new(Some(configuration(&base)), 2);

    assert!(matches!(
        editorial
            .search_playlists(
                &PlaylistSearch::new("gym", 2, PlaylistSearchScope::Featured).unwrap(),
                &context(),
            )
            .await,
        Err(ProviderError::InvalidCatalogueData(_))
    ));
    assert!(matches!(
        editorial.fetch_playlist(&gym(), limit(1), &context()).await,
        Err(ProviderError::InvalidCatalogueData(_))
    ));
    server.abort();
}

#[tokio::test]
async fn a_missing_playlist_is_source_not_found() {
    let mut fake = Fake::new();
    fake.playlist_status = StatusCode::NOT_FOUND;
    let (base, server) = serve(fake).await;
    let editorial = YtmEditorial::new(Some(configuration(&base)), 2);

    assert!(matches!(
        editorial
            .fetch_playlist(&gym(), limit(10), &context())
            .await,
        Err(ProviderError::SourceNotFound)
    ));
    server.abort();
}

#[tokio::test]
async fn a_slow_resolver_times_out_as_a_request_failure() {
    let mut fake = Fake::new();
    fake.playlist_delay = Duration::from_secs(3);
    let (base, server) = serve(fake).await;
    let client = transport::resolver_client(
        base.parse().unwrap(),
        Duration::from_secs(1),
        Duration::from_millis(300),
    )
    .unwrap();
    let editorial = YtmEditorial::new(Some(client), 2);

    let started = Instant::now();
    let result = editorial
        .fetch_playlist(&gym(), limit(10), &context())
        .await;

    assert!(
        matches!(result, Err(ProviderError::Request(_))),
        "{result:?}"
    );
    assert!(started.elapsed() < Duration::from_secs(2));
    server.abort();
}

#[tokio::test]
async fn editorial_calls_use_their_own_budget_and_never_block_interactive_search() {
    let mut fake = Fake::new();
    fake.playlist_delay = Duration::from_millis(600);
    let (base, server) = serve(fake.clone()).await;
    let transport = configuration(&base);
    let editorial = Arc::new(YtmEditorial::new(Some(Arc::clone(&transport)), 1));
    let interactive = YtmCatalogue::new(Some(transport));

    let first = tokio::spawn({
        let editorial = Arc::clone(&editorial);
        async move {
            editorial
                .fetch_playlist(&gym(), limit(10), &context())
                .await
        }
    });
    tokio::time::sleep(Duration::from_millis(150)).await;
    let second_started = Instant::now();
    let second = tokio::spawn({
        let editorial = Arc::clone(&editorial);
        async move {
            editorial
                .fetch_playlist(&gym(), limit(10), &context())
                .await
        }
    });

    let search_started = Instant::now();
    let found = interactive
        .search_tracks(
            &CatalogueSearch::new(
                SearchQuery::new("Instant Crush".to_owned()).unwrap(),
                SearchLimit::new(5).unwrap(),
            ),
            &context(),
        )
        .await
        .unwrap();
    assert_eq!(found.len(), 1);
    assert!(
        search_started.elapsed() < Duration::from_millis(300),
        "interactive search waited on editorial work"
    );
    assert!(
        !first.is_finished(),
        "the editorial call is still in flight"
    );

    first.await.unwrap().unwrap();
    second.await.unwrap().unwrap();
    assert!(
        second_started.elapsed() >= Duration::from_millis(900),
        "the second editorial call waited for the only permit"
    );
    assert_eq!(fake.max_in_flight.load(Ordering::SeqCst), 1);
    server.abort();
}

#[tokio::test]
async fn watch_radio_fetches_tracks_enforces_limits_and_maps_errors() {
    let mut fake = Fake::new();
    let (base, server) = serve(fake.clone()).await;
    let editorial = YtmEditorial::new(Some(configuration(&base)), 2);

    let seed = SourceIdentity::new(
        ProviderId::new("youtube_music".to_owned()).unwrap(),
        SourceScope::Global,
        "ATVseed001".to_owned(),
    )
    .unwrap();

    let tracks = editorial
        .watch_radio(&seed, WatchRadioLimit::new(10).unwrap(), &context())
        .await
        .unwrap();
    assert_eq!(tracks.len(), 2);
    assert_eq!(tracks[0].video_type, Some(VideoType::Atv));
    assert_eq!(tracks[1].video_type, Some(VideoType::Omv));

    // Fake returns 2 tracks, so limit=1 must be rejected at the adapter boundary.
    assert!(matches!(
        editorial
            .watch_radio(&seed, WatchRadioLimit::new(1).unwrap(), &context())
            .await,
        Err(ProviderError::InvalidCatalogueData(_))
    ));
    server.abort();

    fake.playlist_status = StatusCode::NOT_FOUND;
    let (base_not_found, server_not_found) = serve(fake.clone()).await;
    let editorial_nf = YtmEditorial::new(Some(configuration(&base_not_found)), 2);
    assert!(matches!(
        editorial_nf
            .watch_radio(&seed, WatchRadioLimit::new(10).unwrap(), &context())
            .await,
        Err(ProviderError::SourceNotFound)
    ));
    server_not_found.abort();

    fake.playlist_status = StatusCode::SERVICE_UNAVAILABLE;
    let (base_unavail, server_unavail) = serve(fake).await;
    let editorial_unavail = YtmEditorial::new(Some(configuration(&base_unavail)), 2);
    assert!(matches!(
        editorial_unavail
            .watch_radio(&seed, WatchRadioLimit::new(10).unwrap(), &context())
            .await,
        Err(ProviderError::ProviderUnavailable)
    ));
    server_unavail.abort();
}
