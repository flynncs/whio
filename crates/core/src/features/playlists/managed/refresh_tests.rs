use std::{
    collections::HashMap,
    sync::{
        Mutex,
        atomic::{AtomicUsize, Ordering},
    },
};

use async_trait::async_trait;
use serde_json::json;
use uuid::Uuid;

use super::*;
use crate::features::{
    music_library::{
        catalogue::CatalogueError,
        domain::{ArtistCredit, ArtworkRef, TrackMetadata},
    },
    playlists::managed::{
        domain::{
            ManagedPlaylistProvision, ManagedRefreshOutcome, ManagedTags, RefreshCadence,
            RefreshRunRecord, TemplateKey,
        },
        editorial::{ChartCountry, Charts, MoodCategory, MoodSection},
        ports::{LibraryRecording, ManagedPlaylistStore, ManagedPlaylistStoreError},
    },
};

fn now() -> DateTime<Utc> {
    DateTime::from_timestamp(1_700_000_000, 0).unwrap()
}

fn youtube(id: &str) -> SourceIdentity {
    SourceIdentity::new(
        ProviderId::new("youtube_music".to_owned()).unwrap(),
        SourceScope::Global,
        id.to_owned(),
    )
    .unwrap()
}

fn candidate(id: &str, title: &str, artist: &str, duration: Option<u64>) -> CatalogueCandidate {
    CatalogueCandidate::new(
        youtube(id),
        TrackMetadata::new(
            title.to_owned(),
            vec![ArtistCredit::new(artist.to_owned(), None).unwrap()],
            duration,
        )
        .unwrap(),
    )
}

fn track(
    id: &str,
    title: &str,
    artist: &str,
    duration: Option<u64>,
    kind: VideoType,
) -> EditorialTrack {
    EditorialTrack {
        candidate: candidate(id, title, artist, duration),
        video_type: Some(kind),
    }
}

fn source_playlist(id: &str, title: &str) -> EditorialPlaylist {
    EditorialPlaylist {
        source: youtube(id),
        title: title.to_owned(),
        author: Some("YouTube Music".to_owned()),
        item_count: None,
        artwork: Some(ArtworkRef::url(format!("https://art.test/{id}.jpg")).unwrap()),
    }
}

fn managed(spec: serde_json::Value, kind: ManagedPlaylistKind) -> ManagedPlaylist {
    ManagedPlaylist {
        playlist_id: PlaylistId::new(),
        owner_id: Uuid::now_v7(),
        name: "Gym Music".to_owned(),
        comment: None,
        public: true,
        revision: 0,
        track_count: 0,
        duration_ms: 0,
        template_key: TemplateKey::new("editorial.gym_music").unwrap(),
        kind,
        naming_group: None,
        tags: ManagedTags::default(),
        source_spec: spec,
        cadence: RefreshCadence::from_seconds(86_400).unwrap(),
        next_refresh_at: now(),
        last_refreshed_at: None,
        readonly: true,
        artwork_source_url: None,
        artwork_revision: 0,
        enabled: true,
        last_error: None,
    }
}

/// One managed playlist, its tracks and its runs, in memory.
struct MemoryStore {
    playlist: Mutex<ManagedPlaylist>,
    tracks: Mutex<Vec<TrackId>>,
    runs: Mutex<Vec<(Uuid, Option<RefreshRunFinish>)>>,
}

impl MemoryStore {
    fn new(playlist: ManagedPlaylist) -> Self {
        Self {
            playlist: Mutex::new(playlist),
            tracks: Mutex::new(Vec::new()),
            runs: Mutex::new(Vec::new()),
        }
    }

    fn last_finish(&self) -> RefreshRunFinish {
        self.runs
            .lock()
            .unwrap()
            .last()
            .and_then(|(_, finish)| finish.clone())
            .expect("the run finished")
    }
}

#[async_trait]
impl ManagedPlaylistStore for MemoryStore {
    async fn ensure_system_curator(&self) -> Result<Uuid, ManagedPlaylistStoreError> {
        Ok(self.playlist.lock().unwrap().owner_id)
    }

    async fn provision(
        &self,
        _spec: &ManagedPlaylistProvision,
    ) -> Result<ManagedPlaylist, ManagedPlaylistStoreError> {
        Ok(self.playlist.lock().unwrap().clone())
    }

    async fn find(
        &self,
        playlist_id: &PlaylistId,
    ) -> Result<Option<ManagedPlaylist>, ManagedPlaylistStoreError> {
        let playlist = self.playlist.lock().unwrap().clone();
        Ok((&playlist.playlist_id == playlist_id).then_some(playlist))
    }

    async fn apply_refresh(
        &self,
        _playlist_id: &PlaylistId,
        refresh: &ManagedPlaylistRefresh,
    ) -> Result<ManagedRefreshOutcome, ManagedPlaylistStoreError> {
        *self.tracks.lock().unwrap() = refresh.tracks.clone();
        let mut playlist = self.playlist.lock().unwrap();
        playlist.next_refresh_at = refresh.next_refresh_at;
        playlist.last_refreshed_at = Some(refresh.refreshed_at);
        playlist.last_error = None;
        playlist.track_count = u32::try_from(refresh.tracks.len()).unwrap();
        if let Some(url) = &refresh.artwork_source_url {
            playlist.artwork_source_url = url.clone();
        }
        if refresh.bump_artwork_revision {
            playlist.artwork_revision += 1;
        }
        Ok(ManagedRefreshOutcome::Applied(Box::new(playlist.clone())))
    }

    async fn record_refresh_error(
        &self,
        _playlist_id: &PlaylistId,
        error: Option<&str>,
    ) -> Result<bool, ManagedPlaylistStoreError> {
        self.playlist.lock().unwrap().last_error = error.map(str::to_owned);
        Ok(true)
    }

    async fn list_due(
        &self,
        _now: DateTime<Utc>,
        _limit: u32,
    ) -> Result<Vec<ManagedPlaylist>, ManagedPlaylistStoreError> {
        Ok(vec![self.playlist.lock().unwrap().clone()])
    }

    async fn start_run(
        &self,
        _playlist_id: &PlaylistId,
        _strategy: RefreshStrategy,
        _started_at: DateTime<Utc>,
    ) -> Result<Uuid, ManagedPlaylistStoreError> {
        let id = Uuid::now_v7();
        self.runs.lock().unwrap().push((id, None));
        Ok(id)
    }

    async fn finish_run(
        &self,
        run_id: Uuid,
        finish: &RefreshRunFinish,
    ) -> Result<(), ManagedPlaylistStoreError> {
        for (id, finished) in self.runs.lock().unwrap().iter_mut() {
            if *id == run_id {
                *finished = Some(finish.clone());
            }
        }
        Ok(())
    }

    async fn list_runs(
        &self,
        _playlist_id: &PlaylistId,
        _limit: u32,
    ) -> Result<Vec<RefreshRunRecord>, ManagedPlaylistStoreError> {
        Ok(Vec::new())
    }
}

/// A provider with one playlist behind every origin.
struct FakeEditorial {
    tracks: Vec<EditorialTrack>,
    fail: Option<fn() -> ProviderError>,
    fetched_limits: Mutex<Vec<u16>>,
}

impl FakeEditorial {
    fn with(tracks: Vec<EditorialTrack>) -> Self {
        Self {
            tracks,
            fail: None,
            fetched_limits: Mutex::new(Vec::new()),
        }
    }

    fn check(&self) -> Result<(), ProviderError> {
        match self.fail {
            Some(error) => Err(error()),
            None => Ok(()),
        }
    }
}

#[async_trait]
impl EditorialCatalogue for FakeEditorial {
    async fn charts(
        &self,
        country: &ChartCountry,
        _context: &RequestContext,
    ) -> Result<Charts, ProviderError> {
        self.check()?;
        Ok(Charts {
            country: country.clone(),
            playlists: vec![source_playlist("PLtop", "Top 100 Songs")],
            genres: vec![source_playlist("PLrap", "Hip Hop")],
            artists: Vec::new(),
        })
    }

    async fn mood_categories(
        &self,
        _context: &RequestContext,
    ) -> Result<Vec<MoodSection>, ProviderError> {
        self.check()?;
        Ok(vec![MoodSection {
            title: "Moods & moments".to_owned(),
            categories: vec![MoodCategory {
                title: "Workout".to_owned(),
                params: MoodParams::new("ggMPworkout".to_owned()).unwrap(),
            }],
        }])
    }

    async fn mood_playlists(
        &self,
        params: &MoodParams,
        _context: &RequestContext,
    ) -> Result<Vec<EditorialPlaylist>, ProviderError> {
        self.check()?;
        assert_eq!(params.as_str(), "ggMPworkout");
        Ok(vec![source_playlist("RDCLAK5uy_beast", "Beast Mode")])
    }

    async fn search_playlists(
        &self,
        _search: &PlaylistSearch,
        _context: &RequestContext,
    ) -> Result<Vec<EditorialPlaylist>, ProviderError> {
        self.check()?;
        Ok(vec![
            source_playlist("RDCLAK5uy_gym", "Gym Music"),
            source_playlist("RDCLAK5uy_other", "Other"),
        ])
    }

    async fn fetch_playlist(
        &self,
        source: &SourceIdentity,
        limit: PlaylistTrackLimit,
        _context: &RequestContext,
    ) -> Result<EditorialPlaylistTracks, ProviderError> {
        self.check()?;
        self.fetched_limits.lock().unwrap().push(limit.get());
        Ok(EditorialPlaylistTracks {
            playlist: source_playlist(source.external_id(), "Fetched"),
            tracks: self.tracks.clone(),
        })
    }

    async fn watch_radio(
        &self,
        _seed: &SourceIdentity,
        _limit: crate::features::playlists::managed::editorial::WatchRadioLimit,
        _context: &RequestContext,
    ) -> Result<Vec<EditorialTrack>, ProviderError> {
        self.check()?;
        Ok(self.tracks.clone())
    }
}

/// Song search that knows one studio recording per query word.
struct FakeSongs {
    results: Vec<CatalogueCandidate>,
    fail: bool,
    calls: AtomicUsize,
}

#[async_trait]
impl CatalogueProvider for FakeSongs {
    async fn search_tracks(
        &self,
        search: &CatalogueSearch,
        _context: &RequestContext,
    ) -> Result<Vec<CatalogueCandidate>, ProviderError> {
        self.calls.fetch_add(1, Ordering::SeqCst);
        if self.fail {
            return Err(ProviderError::ProviderUnavailable);
        }
        let query = search.query().as_str().to_lowercase();
        Ok(self
            .results
            .iter()
            .filter(|result| query.contains(&result.title().to_lowercase()))
            .cloned()
            .collect())
    }
}

struct FakeRecordings(Vec<LibraryRecording>);

#[async_trait]
impl RecordingLookup for FakeRecordings {
    async fn recordings(
        &self,
        artist: &str,
        _title_word: &str,
        _video: &SourceIdentity,
        _limit: u32,
    ) -> Result<Vec<LibraryRecording>, ManagedPlaylistStoreError> {
        Ok(self
            .0
            .iter()
            .filter(|recording| recording.artists.iter().any(|name| name == artist))
            .cloned()
            .collect())
    }
}

/// Materializes like the library: one track per source, and a candidate
/// whose alternate already has a track takes that track over.
#[derive(Default)]
struct FakeMaterializer {
    by_source: Mutex<HashMap<SourceIdentity, TrackId>>,
    seen: Mutex<Vec<CatalogueCandidate>>,
}

impl FakeMaterializer {
    fn track_of(&self, id: &str) -> Option<TrackId> {
        self.by_source.lock().unwrap().get(&youtube(id)).cloned()
    }
}

#[async_trait]
impl TrackMaterializer for FakeMaterializer {
    async fn materialize(
        &self,
        candidates: Vec<CatalogueCandidate>,
    ) -> Result<Vec<TrackId>, CatalogueError> {
        let mut by_source = self.by_source.lock().unwrap();
        self.seen.lock().unwrap().extend(candidates.iter().cloned());
        Ok(candidates
            .iter()
            .map(|candidate| {
                if let Some(track) = by_source.get(candidate.source()) {
                    return track.clone();
                }
                let moved = candidate
                    .alternates()
                    .iter()
                    .find_map(|alternate| by_source.remove(alternate));
                let track = moved.unwrap_or_default();
                by_source.insert(candidate.source().clone(), track.clone());
                track
            })
            .collect())
    }
}

struct Harness {
    store: Arc<MemoryStore>,
    editorial: Arc<FakeEditorial>,
    songs: Arc<FakeSongs>,
    materializer: Arc<FakeMaterializer>,
    refresher: EditorialRefresher,
    playlist_id: PlaylistId,
}

fn harness(
    playlist: ManagedPlaylist,
    editorial: FakeEditorial,
    songs: FakeSongs,
    recordings: Vec<LibraryRecording>,
) -> Harness {
    let playlist_id = playlist.playlist_id.clone();
    let store = Arc::new(MemoryStore::new(playlist));
    let service = Arc::new(ManagedPlaylistService::new(
        Arc::clone(&store) as Arc<dyn ManagedPlaylistStore>,
        Clock::from_fn(now),
    ));
    let editorial = Arc::new(editorial);
    let songs = Arc::new(songs);
    let materializer = Arc::new(FakeMaterializer::default());
    let refresher = EditorialRefresher::new(
        service,
        Arc::clone(&editorial) as Arc<dyn EditorialCatalogue>,
        Arc::new(FakeRecordings(recordings)),
        Arc::clone(&materializer) as Arc<dyn TrackMaterializer>,
        Clock::from_fn(now),
    )
    .with_song_search(Arc::clone(&songs) as Arc<dyn CatalogueProvider>);

    Harness {
        store,
        editorial,
        songs,
        materializer,
        refresher,
        playlist_id,
    }
}

fn search_spec() -> serde_json::Value {
    json!({"origin": "search", "query": "Gym Music", "max_tracks": 5})
}

fn video_heavy_tracks() -> Vec<EditorialTrack> {
    vec![
        track(
            "ATVstudio",
            "Studio Song",
            "Doechii",
            Some(180_000),
            VideoType::Atv,
        ),
        track(
            "OMVowned",
            "Owned Song (Official Video)",
            "Kendrick Lamar",
            Some(200_000),
            VideoType::Omv,
        ),
        track(
            "OMVsearch",
            "Espresso (Official Video)",
            "Sabrina Carpenter",
            Some(185_000),
            VideoType::Omv,
        ),
        track(
            "OMVnomatch",
            "Unique Song (Official Video)",
            "Nobody",
            Some(210_000),
            VideoType::Omv,
        ),
        track(
            "ATVstudio",
            "Studio Song",
            "Doechii",
            Some(180_000),
            VideoType::Atv,
        ),
        track(
            "ATVextra",
            "Extra Song",
            "Doechii",
            Some(170_000),
            VideoType::Atv,
        ),
        track(
            "ATVbeyond",
            "Beyond The Limit",
            "Doechii",
            Some(170_000),
            VideoType::Atv,
        ),
    ]
}

fn owned_recording() -> LibraryRecording {
    LibraryRecording {
        track_id: TrackId::new(),
        title: "Owned Song".to_owned(),
        artists: vec!["Kendrick Lamar".to_owned()],
        duration_ms: Some(195_000),
        owned: true,
    }
}

fn songs(fail: bool) -> FakeSongs {
    FakeSongs {
        results: vec![candidate(
            "ATVespresso",
            "Espresso",
            "Sabrina Carpenter",
            Some(175_000),
        )],
        fail,
        calls: AtomicUsize::new(0),
    }
}

#[tokio::test]
async fn music_videos_resolve_to_library_or_studio_tracks_and_the_rest_stay() {
    let owned = owned_recording();
    let h = harness(
        managed(search_spec(), ManagedPlaylistKind::EditorialMood),
        FakeEditorial::with(video_heavy_tracks()),
        songs(false),
        vec![owned.clone()],
    );

    let outcome = h.refresher.refresh(&h.playlist_id).await.unwrap();

    assert_eq!(
        outcome,
        RefreshOutcome::Refreshed {
            tracks: 5,
            status: RefreshRunStatus::Succeeded
        }
    );
    assert_eq!(
        *h.store.tracks.lock().unwrap(),
        vec![
            h.materializer.track_of("ATVstudio").unwrap(),
            owned.track_id.clone(),
            h.materializer.track_of("ATVespresso").unwrap(),
            h.materializer.track_of("OMVnomatch").unwrap(),
            h.materializer.track_of("ATVextra").unwrap(),
        ]
    );
    let studio = h
        .materializer
        .seen
        .lock()
        .unwrap()
        .iter()
        .find(|candidate| candidate.source() == &youtube("ATVespresso"))
        .cloned()
        .unwrap();
    assert_eq!(studio.alternates(), [youtube("OMVsearch")]);
    assert!(h.materializer.track_of("OMVsearch").is_none());
    assert_eq!(*h.editorial.fetched_limits.lock().unwrap(), [10]);

    let playlist = h.store.playlist.lock().unwrap().clone();
    assert_eq!(
        playlist.next_refresh_at,
        crate::features::playlists::managed::domain::next_refresh_at_utc(
            ManagedPlaylistKind::EditorialMood,
            now(),
            86_400
        )
    );
    assert_eq!(
        playlist.next_refresh_at,
        "2023-11-15T00:00:00Z".parse::<DateTime<Utc>>().unwrap()
    );
    assert_eq!(
        playlist.artwork_source_url.as_ref().map(|url| url.as_str()),
        Some("https://art.test/RDCLAK5uy_gym.jpg")
    );
    assert_eq!(playlist.artwork_revision, 1);

    let finish = h.store.last_finish();
    assert_eq!(finish.status, RefreshRunStatus::Succeeded);
    assert_eq!(finish.tracks_written, Some(5));
    let summary = finish.summary_json.unwrap();
    assert_eq!(summary["source"]["external_id"], "RDCLAK5uy_gym");
    assert_eq!(summary["music_videos"], 3);
    assert_eq!(summary["library_matches"], 1);
    assert_eq!(summary["studio_matches"], 1);
    assert_eq!(summary["kept_videos"], 1);
}

#[tokio::test]
async fn a_repeated_refresh_keeps_the_same_tracks_and_artwork_revision() {
    let h = harness(
        managed(search_spec(), ManagedPlaylistKind::EditorialMood),
        FakeEditorial::with(video_heavy_tracks()),
        songs(false),
        vec![owned_recording()],
    );

    h.refresher.refresh(&h.playlist_id).await.unwrap();
    let first = h.store.tracks.lock().unwrap().clone();
    h.refresher.refresh(&h.playlist_id).await.unwrap();

    assert_eq!(*h.store.tracks.lock().unwrap(), first);
    assert_eq!(h.store.playlist.lock().unwrap().artwork_revision, 1);
    assert_eq!(h.store.runs.lock().unwrap().len(), 2);
}

#[tokio::test]
async fn a_video_kept_once_is_upgraded_in_place_when_its_studio_track_appears() {
    let video = track(
        "OMVlater",
        "Later (Official Video)",
        "Artist",
        Some(200_000),
        VideoType::Omv,
    );
    let h = harness(
        managed(search_spec(), ManagedPlaylistKind::EditorialMood),
        FakeEditorial::with(vec![video]),
        FakeSongs {
            results: Vec::new(),
            fail: false,
            calls: AtomicUsize::new(0),
        },
        Vec::new(),
    );
    h.refresher.refresh(&h.playlist_id).await.unwrap();
    let kept = h.store.tracks.lock().unwrap()[0].clone();

    let with_studio = EditorialRefresher::new(
        Arc::clone(h.refresher.playlists()),
        Arc::clone(&h.editorial) as Arc<dyn EditorialCatalogue>,
        Arc::new(FakeRecordings(Vec::new())),
        Arc::clone(&h.materializer) as Arc<dyn TrackMaterializer>,
        Clock::from_fn(now),
    )
    .with_song_search(Arc::new(FakeSongs {
        results: vec![candidate("ATVlater", "Later", "Artist", Some(198_000))],
        fail: false,
        calls: AtomicUsize::new(0),
    }));
    with_studio.refresh(&h.playlist_id).await.unwrap();

    assert_eq!(*h.store.tracks.lock().unwrap(), vec![kept.clone()]);
    assert_eq!(h.materializer.track_of("ATVlater"), Some(kept));
}

#[tokio::test]
async fn an_unavailable_provider_keeps_the_tracks_and_records_the_failure() {
    let h = harness(
        managed(search_spec(), ManagedPlaylistKind::EditorialMood),
        FakeEditorial::with(video_heavy_tracks()),
        songs(false),
        Vec::new(),
    );
    h.refresher.refresh(&h.playlist_id).await.unwrap();
    let before = h.store.tracks.lock().unwrap().clone();
    let next_before = h.store.playlist.lock().unwrap().next_refresh_at;

    let failing = EditorialRefresher::new(
        Arc::clone(h.refresher.playlists()),
        Arc::new(FakeEditorial {
            tracks: Vec::new(),
            fail: Some(|| ProviderError::ProviderUnavailable),
            fetched_limits: Mutex::new(Vec::new()),
        }),
        Arc::new(FakeRecordings(Vec::new())),
        Arc::clone(&h.materializer) as Arc<dyn TrackMaterializer>,
        Clock::from_fn(now),
    );
    let error = failing.refresh(&h.playlist_id).await.unwrap_err();

    assert!(error.is_retryable(), "{error}");
    assert_eq!(*h.store.tracks.lock().unwrap(), before);
    let playlist = h.store.playlist.lock().unwrap().clone();
    assert_eq!(playlist.next_refresh_at, next_before);
    assert!(playlist.last_error.unwrap().contains("unavailable"));
    let finish = h.store.last_finish();
    assert_eq!(finish.status, RefreshRunStatus::Failed);
    assert!(finish.error_message.is_some());
}

#[tokio::test]
async fn a_failing_song_search_degrades_to_the_music_video() {
    let h = harness(
        managed(search_spec(), ManagedPlaylistKind::EditorialMood),
        FakeEditorial::with(video_heavy_tracks()),
        songs(true),
        Vec::new(),
    );

    let outcome = h.refresher.refresh(&h.playlist_id).await.unwrap();

    assert_eq!(
        outcome,
        RefreshOutcome::Refreshed {
            tracks: 5,
            status: RefreshRunStatus::DegradedFallback
        }
    );
    assert!(h.materializer.track_of("OMVsearch").is_some());
    assert_eq!(h.songs.calls.load(Ordering::SeqCst), 3);
    assert_eq!(
        h.store.last_finish().status,
        RefreshRunStatus::DegradedFallback
    );
}

#[tokio::test]
async fn an_invalid_source_spec_fails_without_retrying() {
    let h = harness(
        managed(
            json!({"origin": "radio"}),
            ManagedPlaylistKind::EditorialChart,
        ),
        FakeEditorial::with(video_heavy_tracks()),
        songs(false),
        Vec::new(),
    );

    let error = h.refresher.refresh(&h.playlist_id).await.unwrap_err();

    assert!(!error.is_retryable());
    assert_eq!(h.store.last_finish().status, RefreshRunStatus::Failed);
    assert!(h.store.playlist.lock().unwrap().last_error.is_some());
}

#[tokio::test]
async fn disabled_and_non_editorial_playlists_are_skipped_without_a_run() {
    let mut disabled = managed(search_spec(), ManagedPlaylistKind::EditorialChart);
    disabled.enabled = false;
    let h = harness(
        disabled,
        FakeEditorial::with(Vec::new()),
        songs(false),
        Vec::new(),
    );
    assert_eq!(
        h.refresher.refresh(&h.playlist_id).await.unwrap(),
        RefreshOutcome::Skipped(SkipReason::Disabled)
    );

    let h = harness(
        managed(search_spec(), ManagedPlaylistKind::DailyMix),
        FakeEditorial::with(Vec::new()),
        songs(false),
        Vec::new(),
    );
    assert_eq!(
        h.refresher.refresh(&h.playlist_id).await.unwrap(),
        RefreshOutcome::Skipped(SkipReason::NotEditorial)
    );
    assert!(h.store.runs.lock().unwrap().is_empty());
    assert!(matches!(
        h.refresher.refresh(&PlaylistId::new()).await,
        Err(RefreshError::NotFound)
    ));
}

#[tokio::test]
async fn chart_genre_and_mood_origins_find_their_playlists() {
    for (spec, expected) in [
        (json!({"origin": "chart", "country": "ZZ"}), "PLtop"),
        (
            json!({"origin": "chart_genre", "country": "US", "genre": "hip hop"}),
            "PLrap",
        ),
        (
            json!({"origin": "mood", "category": "workout"}),
            "RDCLAK5uy_beast",
        ),
        (
            json!({"origin": "playlist", "playlist_id": "RDCLAK5uy_fixed"}),
            "RDCLAK5uy_fixed",
        ),
    ] {
        let h = harness(
            managed(spec.clone(), ManagedPlaylistKind::EditorialChart),
            FakeEditorial::with(vec![track("ATVone", "One", "Artist", None, VideoType::Atv)]),
            songs(false),
            Vec::new(),
        );

        h.refresher.refresh(&h.playlist_id).await.unwrap();

        assert_eq!(
            h.store.last_finish().summary_json.unwrap()["source"]["external_id"],
            expected,
            "{spec}"
        );
    }
}

#[tokio::test]
async fn a_source_with_no_playable_tracks_fails_and_keeps_the_playlist() {
    let h = harness(
        managed(search_spec(), ManagedPlaylistKind::EditorialMood),
        FakeEditorial::with(Vec::new()),
        songs(false),
        Vec::new(),
    );

    let error = h.refresher.refresh(&h.playlist_id).await.unwrap_err();

    assert!(matches!(error, RefreshError::Failed(_)));
    assert!(h.store.tracks.lock().unwrap().is_empty());
}
