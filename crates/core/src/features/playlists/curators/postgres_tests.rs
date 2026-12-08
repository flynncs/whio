use std::sync::Arc;

use async_trait::async_trait;
use chrono::{DateTime, TimeDelta, Utc};
use serde_json::json;
use sqlx::PgPool;
use uuid::Uuid;

use crate::features::listens::{
    ListenExtent, ListenOrigin, ListenSessionId, ListenStore, ListenSubmission,
};
use crate::{
    app::music::{LibraryWiring, W4Dependencies, construct},
    features::{
        music_library::{
            PostgresTrackRepository,
            catalogue::{CatalogueCandidate, DedupMode, ProviderError},
            domain::{
                ArtistCredit, LOCAL_PROVIDER_ID, ProviderId, SourceIdentity, SourceScope, Track,
                TrackMetadata, YOUTUBE_MUSIC_PROVIDER_ID,
            },
            storage::contracts::CatalogueWrite,
        },
        playlists::{
            managed::{
                ManagedPlaylistKind, ManagedPlaylistProvision, ManagedPlaylistService, ManagedTags,
                NamingGroup, PostgresManagedPlaylistStore, RefreshCadence, RefreshRunStatus,
                TemplateKey, TrackMaterializer,
                editorial::{
                    ChartCountry, Charts, EditorialCatalogue, EditorialPlaylist,
                    EditorialPlaylistTracks, EditorialTrack, MoodCategory, MoodParams, MoodSection,
                    PlaylistSearch, PlaylistTrackLimit, VideoType, WatchRadioLimit,
                },
            },
            taste::TasteProfileService,
        },
    },
};
use whio_platform::{clock::Clock, request::RequestContext};

use super::PersonalizedRefresher;

fn ts(raw: &str) -> DateTime<Utc> {
    raw.parse().unwrap()
}

async fn insert_user(pool: &PgPool, id: Uuid, username: &str) {
    sqlx::query("INSERT INTO users (id, username, display_name) VALUES ($1, $2, $3)")
        .bind(id)
        .bind(username)
        .bind(username)
        .execute(pool)
        .await
        .unwrap();
}

async fn create_track(
    repo: &PostgresTrackRepository,
    provider: &str,
    scope: SourceScope,
    external_id: &str,
    title: &str,
    artist: &str,
) -> Track {
    let source = SourceIdentity::new(
        ProviderId::new(provider.to_owned()).unwrap(),
        scope,
        external_id.to_owned(),
    )
    .unwrap();
    let meta = TrackMetadata::from_names(title.to_owned(), vec![artist.to_owned()], Some(200_000))
        .unwrap();
    repo.get_or_create(source, meta).await.unwrap()
}

fn ytm_candidate(ext: &str, title: &str, artist: &str) -> EditorialTrack {
    let source = SourceIdentity::new(
        ProviderId::new(YOUTUBE_MUSIC_PROVIDER_ID.to_owned()).unwrap(),
        SourceScope::Global,
        ext.to_owned(),
    )
    .unwrap();
    let candidate = CatalogueCandidate::new(
        source,
        TrackMetadata::new(
            title.to_owned(),
            vec![ArtistCredit::new(artist.to_owned(), None).unwrap()],
            Some(210_000),
        )
        .unwrap(),
    );
    EditorialTrack {
        candidate,
        video_type: Some(VideoType::Atv),
    }
}

struct FakeEditorial {
    playlist_tracks: Vec<EditorialTrack>,
    radio_tracks: Vec<EditorialTrack>,
}

#[async_trait]
impl EditorialCatalogue for FakeEditorial {
    async fn charts(
        &self,
        _country: &ChartCountry,
        _context: &RequestContext,
    ) -> Result<Charts, ProviderError> {
        unreachable!()
    }

    async fn mood_categories(
        &self,
        _context: &RequestContext,
    ) -> Result<Vec<MoodSection>, ProviderError> {
        Ok(vec![MoodSection {
            title: "Moods".to_owned(),
            categories: vec![MoodCategory {
                title: "Workout".to_owned(),
                params: MoodParams::new("ggMPworkout".to_owned()).unwrap(),
            }],
        }])
    }

    async fn mood_playlists(
        &self,
        _params: &MoodParams,
        _context: &RequestContext,
    ) -> Result<Vec<EditorialPlaylist>, ProviderError> {
        Ok(vec![EditorialPlaylist {
            source: SourceIdentity::new(
                ProviderId::new(YOUTUBE_MUSIC_PROVIDER_ID.to_owned()).unwrap(),
                SourceScope::Global,
                "RDCLAK5uy_gym".to_owned(),
            )
            .unwrap(),
            title: "Gym Music".to_owned(),
            author: Some("YouTube Music".to_owned()),
            item_count: Some(self.playlist_tracks.len() as u32),
            artwork: None,
        }])
    }

    async fn search_playlists(
        &self,
        _search: &PlaylistSearch,
        _context: &RequestContext,
    ) -> Result<Vec<EditorialPlaylist>, ProviderError> {
        unreachable!()
    }

    async fn fetch_playlist(
        &self,
        source: &SourceIdentity,
        _limit: PlaylistTrackLimit,
        _context: &RequestContext,
    ) -> Result<EditorialPlaylistTracks, ProviderError> {
        Ok(EditorialPlaylistTracks {
            playlist: EditorialPlaylist {
                source: source.clone(),
                title: "Gym Music".to_owned(),
                author: Some("YouTube Music".to_owned()),
                item_count: Some(self.playlist_tracks.len() as u32),
                artwork: None,
            },
            tracks: self.playlist_tracks.clone(),
        })
    }

    async fn watch_radio(
        &self,
        _seed: &SourceIdentity,
        _limit: WatchRadioLimit,
        _context: &RequestContext,
    ) -> Result<Vec<EditorialTrack>, ProviderError> {
        Ok(self.radio_tracks.clone())
    }
}

#[sqlx::test(migrator = "whio_db::MIGRATOR")]
async fn on_repeat_produces_deterministic_ordered_output_without_network(pool: PgPool) {
    let now = ts("2026-11-15T12:00:00Z");
    let user_id = Uuid::now_v7();
    insert_user(&pool, user_id, "repeat_user").await;

    let music = construct(LibraryWiring {
        pool: pool.clone(),
        providers: Vec::new(),
        enabled_providers: Vec::new(),
        dedup_mode: DedupMode::Off,
        search_response_budget: std::time::Duration::from_secs(2),
        media_roots: Vec::new(),
        artwork_host_suffixes: Vec::new(),
        w4: W4Dependencies {
            metadata: None,
            artwork_cache: None,
            delivery: None,
        },
    });
    let repo = Arc::new(PostgresTrackRepository::new(pool.clone()));
    let mut tracks = Vec::new();
    for i in 1..=7 {
        tracks.push(
            create_track(
                &repo,
                LOCAL_PROVIDER_ID,
                SourceScope::Named("/music".to_owned()),
                &format!("track-{i}.flac"),
                &format!("Song {i}"),
                &format!("Artist {i}"),
            )
            .await,
        );
    }

    // Track 0: 5 recent qualified plays (highest)
    for d in 0..5 {
        crate::features::listens::listens_over(&repo)
            .submit_listen(&ListenSubmission::new(
                user_id,
                ListenOrigin::Native,
                tracks[0].id().clone(),
                now - TimeDelta::days(d),
                None,
                Some(ListenExtent::new(0, 180_000, true)),
            ))
            .await
            .unwrap();
    }
    // Tracks 1..5: 2 recent plays each; Track 5 gets rating 1 (suppressed); Track 6 gets cooldown.
    for (idx, track) in tracks.iter().enumerate().skip(1) {
        for h in 1..=2 {
            crate::features::listens::listens_over(&repo)
                .submit_listen(&ListenSubmission::new(
                    user_id,
                    ListenOrigin::Native,
                    track.id().clone(),
                    now - TimeDelta::hours(h + idx as i64 * 3),
                    None,
                    Some(ListenExtent::new(0, 180_000, true)),
                ))
                .await
                .unwrap();
        }
    }
    sqlx::query("INSERT INTO track_ratings (user_id, track_id, rating) VALUES ($1, $2, 1)")
        .bind(user_id)
        .bind(tracks[5].id().as_uuid())
        .execute(&pool)
        .await
        .unwrap();

    // Two skips -> Track 6 enters cooldown_track_ids via TasteProfileService.
    for idx in 0..2 {
        crate::features::listens::listens_over(&repo)
            .submit_listen(&ListenSubmission::new(
                user_id,
                ListenOrigin::ReportPlayback,
                tracks[6].id().clone(),
                now - TimeDelta::hours(idx + 1),
                Some(ListenSessionId::new(format!("skip-{idx}")).unwrap()),
                Some(ListenExtent::new(0, 10_000, false)),
            ))
            .await
            .unwrap();
    }
    let taste = Arc::new(TasteProfileService::from_pool(
        pool.clone(),
        Clock::from_fn(move || now),
    ));
    taste.recompute_for_user(user_id).await.unwrap();

    let playlists_svc = Arc::new(ManagedPlaylistService::new(
        Arc::new(PostgresManagedPlaylistStore::new(pool.clone())),
        Clock::from_fn(move || now),
    ));
    let provisioned = playlists_svc
        .provision(&ManagedPlaylistProvision {
            owner_id: user_id,
            template_key: TemplateKey::new("personal.on_repeat").unwrap(),
            kind: ManagedPlaylistKind::OnRepeat,
            name: "On Repeat".to_owned(),
            comment: Some("Heavy rotation".to_owned()),
            naming_group: NamingGroup::optional(Some("Made for You")).unwrap(),
            tags: ManagedTags::from_raw(&["repeat".to_owned()]),
            source_spec: json!({"window_days": 30, "max_tracks": 10, "min_tracks": 5}),
            cadence: RefreshCadence::from_seconds(86_400).unwrap(),
            next_refresh_at: now,
            readonly: true,
            public: false,
        })
        .await
        .unwrap();

    let refresher = PersonalizedRefresher::new(
        pool.clone(),
        Arc::clone(&playlists_svc),
        taste,
        Clock::from_fn(move || now),
    );
    let outcome1 = refresher.refresh(&provisioned.playlist_id).await.unwrap();
    assert!(matches!(
        outcome1,
        crate::features::playlists::managed::RefreshOutcome::Refreshed {
            tracks: 5,
            status: RefreshRunStatus::Succeeded
        }
    ));

    let detail1 = music
        .playlists
        .detail(user_id, &provisioned.playlist_id)
        .await
        .unwrap()
        .unwrap();
    let ids1: Vec<_> = detail1
        .entries
        .iter()
        .map(|e| e.track().track().id().clone())
        .collect();
    assert_eq!(ids1[0], *tracks[0].id());
    assert!(!ids1.contains(tracks[5].id()));
    assert!(!ids1.contains(tracks[6].id()));

    // Deterministic second refresh preserves PlaylistId and track order.
    refresher.refresh(&provisioned.playlist_id).await.unwrap();
    let detail2 = music
        .playlists
        .detail(user_id, &provisioned.playlist_id)
        .await
        .unwrap()
        .unwrap();
    let ids2: Vec<_> = detail2
        .entries
        .iter()
        .map(|e| e.track().track().id().clone())
        .collect();
    assert_eq!(ids1, ids2);
}

#[sqlx::test(migrator = "whio_db::MIGRATOR")]
async fn discover_weekly_contains_zero_played_starred_or_cooldown_tracks(pool: PgPool) {
    let now = ts("2026-11-15T12:00:00Z");
    let user_id = Uuid::now_v7();
    insert_user(&pool, user_id, "discover_user").await;

    let music = construct(LibraryWiring {
        pool: pool.clone(),
        providers: Vec::new(),
        enabled_providers: vec![YOUTUBE_MUSIC_PROVIDER_ID],
        dedup_mode: DedupMode::Off,
        search_response_budget: std::time::Duration::from_secs(2),
        media_roots: Vec::new(),
        artwork_host_suffixes: Vec::new(),
        w4: W4Dependencies {
            metadata: None,
            artwork_cache: None,
            delivery: None,
        },
    });
    let repo = Arc::new(PostgresTrackRepository::new(pool.clone()));

    let played_seed = create_track(
        &repo,
        YOUTUBE_MUSIC_PROVIDER_ID,
        SourceScope::Global,
        "YTM_SEED_1",
        "Already Played",
        "Seed Artist",
    )
    .await;
    let starred_track = create_track(
        &repo,
        LOCAL_PROVIDER_ID,
        SourceScope::Named("/music".to_owned()),
        "starred.flac",
        "Starred Song",
        "Other Artist",
    )
    .await;
    let cooldown_track = create_track(
        &repo,
        LOCAL_PROVIDER_ID,
        SourceScope::Named("/music".to_owned()),
        "cooldown.flac",
        "Cooldown Song",
        "Cooldown Artist",
    )
    .await;
    let unplayed_local = create_track(
        &repo,
        LOCAL_PROVIDER_ID,
        SourceScope::Named("/music".to_owned()),
        "fresh.flac",
        "Fresh Local",
        "Seed Artist",
    )
    .await;

    crate::features::listens::listens_over(&repo)
        .submit_listen(&ListenSubmission::new(
            user_id,
            ListenOrigin::Native,
            played_seed.id().clone(),
            now - TimeDelta::days(1),
            None,
            Some(ListenExtent::new(0, 180_000, true)),
        ))
        .await
        .unwrap();
    sqlx::query("INSERT INTO track_favorites (user_id, track_id) VALUES ($1, $2)")
        .bind(user_id)
        .bind(starred_track.id().as_uuid())
        .execute(&pool)
        .await
        .unwrap();
    for idx in 0..2 {
        crate::features::listens::listens_over(&repo)
            .submit_listen(&ListenSubmission::new(
                user_id,
                ListenOrigin::ReportPlayback,
                cooldown_track.id().clone(),
                now - TimeDelta::hours(idx + 1),
                Some(ListenSessionId::new(format!("cd-{idx}")).unwrap()),
                Some(ListenExtent::new(0, 8_000, false)),
            ))
            .await
            .unwrap();
    }

    let taste = Arc::new(TasteProfileService::from_pool(
        pool.clone(),
        Clock::from_fn(move || now),
    ));
    taste.recompute_for_user(user_id).await.unwrap();

    let fake_editorial = Arc::new(FakeEditorial {
        playlist_tracks: Vec::new(),
        radio_tracks: vec![
            ytm_candidate("YTM_DUP", "Already Played", "Seed Artist"),
            ytm_candidate("YTM_NEW_1", "Radio Gem 1", "Radio Artist 1"),
            ytm_candidate("YTM_NEW_2", "Radio Gem 2", "Radio Artist 2"),
            ytm_candidate("YTM_NEW_3", "Radio Gem 3", "Radio Artist 3"),
            ytm_candidate("YTM_NEW_4", "Radio Gem 4", "Radio Artist 4"),
        ],
    });

    let playlists_svc = Arc::new(ManagedPlaylistService::new(
        Arc::new(PostgresManagedPlaylistStore::new(pool.clone())),
        Clock::from_fn(move || now),
    ));
    let provisioned = playlists_svc
        .provision(&ManagedPlaylistProvision {
            owner_id: user_id,
            template_key: TemplateKey::new("personal.discover_weekly").unwrap(),
            kind: ManagedPlaylistKind::DiscoverWeekly,
            name: "Discover Weekly".to_owned(),
            comment: None,
            naming_group: NamingGroup::optional(Some("Made for You")).unwrap(),
            tags: ManagedTags::from_raw(&["discovery".to_owned()]),
            source_spec: json!({"max_tracks": 10, "min_tracks": 5}),
            cadence: RefreshCadence::from_seconds(604_800).unwrap(),
            next_refresh_at: now,
            readonly: true,
            public: false,
        })
        .await
        .unwrap();

    let refresher = PersonalizedRefresher::new(
        pool.clone(),
        Arc::clone(&playlists_svc),
        taste,
        Clock::from_fn(move || now),
    )
    .with_editorial(
        fake_editorial,
        Arc::clone(&music.materializer) as Arc<dyn TrackMaterializer>,
    );

    refresher.refresh(&provisioned.playlist_id).await.unwrap();

    let detail = music
        .playlists
        .detail(user_id, &provisioned.playlist_id)
        .await
        .unwrap()
        .unwrap();
    assert_eq!(detail.entries.len(), 5);
    let result_ids: Vec<_> = detail
        .entries
        .iter()
        .map(|e| e.track().track().id().clone())
        .collect();
    assert!(!result_ids.contains(played_seed.id()));
    assert!(!result_ids.contains(starred_track.id()));
    assert!(!result_ids.contains(cooldown_track.id()));
    assert!(result_ids.contains(unplayed_local.id()));
}

#[sqlx::test(migrator = "whio_db::MIGRATOR")]
async fn algotorial_gym_retains_anchors_and_surfaces_user_affinities(pool: PgPool) {
    let now = ts("2026-11-15T12:00:00Z");
    let user_id = Uuid::now_v7();
    insert_user(&pool, user_id, "gym_user").await;

    let music = construct(LibraryWiring {
        pool: pool.clone(),
        providers: Vec::new(),
        enabled_providers: vec![YOUTUBE_MUSIC_PROVIDER_ID],
        dedup_mode: DedupMode::Off,
        search_response_budget: std::time::Duration::from_secs(2),
        media_roots: Vec::new(),
        artwork_host_suffixes: Vec::new(),
        w4: W4Dependencies {
            metadata: None,
            artwork_cache: None,
            delivery: None,
        },
    });
    let repo = Arc::new(PostgresTrackRepository::new(pool.clone()));

    let owned_gym_track = create_track(
        &repo,
        LOCAL_PROVIDER_ID,
        SourceScope::Named("/music".to_owned()),
        "pump.flac",
        "Pump It",
        "Fav Gym Artist",
    )
    .await;
    for _ in 0..4 {
        crate::features::listens::listens_over(&repo)
            .submit_listen(&ListenSubmission::new(
                user_id,
                ListenOrigin::Native,
                owned_gym_track.id().clone(),
                now - TimeDelta::hours(2),
                None,
                Some(ListenExtent::new(0, 180_000, true)),
            ))
            .await
            .unwrap();
    }

    let taste = Arc::new(TasteProfileService::from_pool(
        pool.clone(),
        Clock::from_fn(move || now),
    ));
    taste.recompute_for_user(user_id).await.unwrap();

    let fake_editorial = Arc::new(FakeEditorial {
        playlist_tracks: vec![
            ytm_candidate("ed0", "Anchor 1", "Anchor Artist 1"),
            ytm_candidate("ed1", "Anchor 2", "Anchor Artist 2"),
            ytm_candidate("ed2", "Anchor 3", "Anchor Artist 3"),
            ytm_candidate("ed3", "Tail 1", "Unrelated Artist 1"),
            ytm_candidate("ed4", "Tail 2", "Unrelated Artist 2"),
        ],
        radio_tracks: Vec::new(),
    });

    let playlists_svc = Arc::new(ManagedPlaylistService::new(
        Arc::new(PostgresManagedPlaylistStore::new(pool.clone())),
        Clock::from_fn(move || now),
    ));
    let provisioned = playlists_svc
        .provision(&ManagedPlaylistProvision {
            owner_id: user_id,
            template_key: TemplateKey::new("algotorial.gym").unwrap(),
            kind: ManagedPlaylistKind::Algotorial,
            name: "Gym Music".to_owned(),
            comment: None,
            naming_group: NamingGroup::optional(Some("Moods")).unwrap(),
            tags: ManagedTags::from_raw(&["gym".to_owned(), "workout".to_owned()]),
            source_spec: json!({"origin": "mood", "category": "Workout", "max_tracks": 6, "min_tracks": 5, "anchor_count": 3}),
            cadence: RefreshCadence::from_seconds(86_400).unwrap(),
            next_refresh_at: now,
            readonly: true,
            public: false,
        })
        .await
        .unwrap();

    let refresher = PersonalizedRefresher::new(
        pool.clone(),
        Arc::clone(&playlists_svc),
        taste,
        Clock::from_fn(move || now),
    )
    .with_editorial(
        fake_editorial,
        Arc::clone(&music.materializer) as Arc<dyn TrackMaterializer>,
    );

    refresher.refresh(&provisioned.playlist_id).await.unwrap();

    let detail = music
        .playlists
        .detail(user_id, &provisioned.playlist_id)
        .await
        .unwrap()
        .unwrap();
    let titles: Vec<&str> = detail
        .entries
        .iter()
        .map(|e| e.track().track().metadata().title())
        .collect();
    assert_eq!(&titles[..3], &["Anchor 1", "Anchor 2", "Anchor 3"]);
    assert_eq!(titles[3], "Pump It");
}

#[sqlx::test(migrator = "whio_db::MIGRATOR")]
async fn llm_timeout_and_500_record_degraded_fallback_and_refresh_via_deterministic_curator(
    pool: PgPool,
) {
    use whio_llm::{
        client::LlmChatClient,
        types::{ChatRequest, ChatResponse, LlmError},
    };

    struct FailingLlm(LlmError);

    #[async_trait]
    impl LlmChatClient for FailingLlm {
        async fn complete(&self, _request: &ChatRequest) -> Result<ChatResponse, LlmError> {
            Err(self.0.clone())
        }

        fn model(&self) -> &str {
            "failing-mock"
        }

        fn max_turns(&self) -> u32 {
            2
        }

        fn max_tokens(&self) -> u32 {
            1024
        }
    }

    let now = ts("2026-10-20T12:00:00Z");
    let user_id = Uuid::now_v7();
    insert_user(&pool, user_id, "fallback_user").await;

    let music = construct(LibraryWiring {
        pool: pool.clone(),
        providers: Vec::new(),
        enabled_providers: vec![YOUTUBE_MUSIC_PROVIDER_ID],
        dedup_mode: DedupMode::Off,
        search_response_budget: std::time::Duration::from_secs(2),
        media_roots: Vec::new(),
        artwork_host_suffixes: Vec::new(),
        w4: W4Dependencies {
            metadata: None,
            artwork_cache: None,
            delivery: None,
        },
    });
    let repo = Arc::new(PostgresTrackRepository::new(pool.clone()));

    let taste_track = create_track(
        &repo,
        LOCAL_PROVIDER_ID,
        SourceScope::Named("/music".to_owned()),
        "seed.flac",
        "Seed Favorite",
        "Taste Artist",
    )
    .await;
    crate::features::listens::listens_over(&repo)
        .submit_listen(&ListenSubmission::new(
            user_id,
            ListenOrigin::Native,
            taste_track.id().clone(),
            now - TimeDelta::hours(2),
            None,
            Some(ListenExtent::new(0, 180_000, true)),
        ))
        .await
        .unwrap();

    for i in 1..=6 {
        create_track(
            &repo,
            LOCAL_PROVIDER_ID,
            SourceScope::Named("/music".to_owned()),
            &format!("unplayed_{i}.flac"),
            &format!("Fresh Pick {i}"),
            &format!("Fresh Artist {i}"),
        )
        .await;
    }

    let taste = Arc::new(TasteProfileService::from_pool(
        pool.clone(),
        Clock::from_fn(move || now),
    ));
    taste.recompute_for_user(user_id).await.unwrap();

    let playlists_svc = Arc::new(ManagedPlaylistService::new(
        Arc::new(PostgresManagedPlaylistStore::new(pool.clone())),
        Clock::from_fn(move || now),
    ));
    let provisioned = playlists_svc
        .provision(&ManagedPlaylistProvision {
            owner_id: user_id,
            template_key: TemplateKey::new("discover_weekly").unwrap(),
            kind: ManagedPlaylistKind::DiscoverWeekly,
            name: "Discover Weekly".to_owned(),
            comment: None,
            naming_group: None,
            tags: ManagedTags::default(),
            source_spec: json!({"max_tracks": 5, "min_tracks": 5}),
            cadence: RefreshCadence::from_seconds(604_800).unwrap(),
            next_refresh_at: now,
            readonly: true,
            public: false,
        })
        .await
        .unwrap();

    // 1. Timeout triggers degraded_fallback and populates tracks deterministically.
    let timeout_refresher = PersonalizedRefresher::new(
        pool.clone(),
        Arc::clone(&playlists_svc),
        Arc::clone(&taste),
        Clock::from_fn(move || now),
    )
    .with_llm(Arc::new(FailingLlm(LlmError::Timeout)));

    timeout_refresher
        .refresh(&provisioned.playlist_id)
        .await
        .unwrap();

    let runs_after_timeout = playlists_svc
        .list_runs(&provisioned.playlist_id, 5)
        .await
        .unwrap();
    assert_eq!(
        runs_after_timeout[0].status,
        RefreshRunStatus::DegradedFallback
    );
    assert_eq!(runs_after_timeout[0].tracks_written, Some(5));

    let detail = music
        .playlists
        .detail(user_id, &provisioned.playlist_id)
        .await
        .unwrap()
        .unwrap();
    assert_eq!(detail.entries.len(), 5);

    // 2. Upstream HTTP 500 also triggers degraded_fallback cleanly.
    let server_500_refresher = PersonalizedRefresher::new(
        pool.clone(),
        Arc::clone(&playlists_svc),
        taste,
        Clock::from_fn(move || now),
    )
    .with_llm(Arc::new(FailingLlm(LlmError::UpstreamStatus {
        status: 500,
    })));

    server_500_refresher
        .refresh(&provisioned.playlist_id)
        .await
        .unwrap();

    let runs_after_500 = playlists_svc
        .list_runs(&provisioned.playlist_id, 5)
        .await
        .unwrap();
    assert_eq!(runs_after_500[0].status, RefreshRunStatus::DegradedFallback);
    assert_eq!(runs_after_500[0].tracks_written, Some(5));
}

#[sqlx::test(migrator = "whio_db::MIGRATOR")]
async fn llm_happy_path_curates_via_tools_and_records_token_metrics(pool: PgPool) {
    use std::sync::atomic::{AtomicUsize, Ordering};

    use whio_llm::{
        client::LlmChatClient,
        types::{ChatMessage, ChatRequest, ChatResponse, LlmError, TokenUsage, ToolCall},
    };

    struct ToolUsingLlm(AtomicUsize);

    #[async_trait]
    impl LlmChatClient for ToolUsingLlm {
        async fn complete(&self, _request: &ChatRequest) -> Result<ChatResponse, LlmError> {
            let turn = self.0.fetch_add(1, Ordering::SeqCst);
            if turn == 0 {
                Ok(ChatResponse {
                    model: "gpt-curator-test".to_owned(),
                    message: ChatMessage::assistant(
                        None,
                        vec![ToolCall {
                            id: "call_1".to_owned(),
                            name: "search_local_library".to_owned(),
                            arguments: json!({ "limit": 10 }),
                            extra_content: None,
                        }],
                    ),
                    finish_reason: Some("tool_calls".to_owned()),
                    usage: TokenUsage {
                        prompt_tokens: 120,
                        completion_tokens: 25,
                        total_tokens: 145,
                    },
                })
            } else {
                Ok(ChatResponse {
                    model: "gpt-curator-test".to_owned(),
                    message: ChatMessage::assistant(
                        None,
                        vec![ToolCall {
                            id: "call_2".to_owned(),
                            name: "finalize_playlist".to_owned(),
                            arguments: json!({
                                "handles": ["c_01", "c_02", "c_03", "c_04", "c_05"],
                                "rationale": "Selected fresh local discoveries"
                            }),
                            extra_content: None,
                        }],
                    ),
                    finish_reason: Some("tool_calls".to_owned()),
                    usage: TokenUsage {
                        prompt_tokens: 180,
                        completion_tokens: 35,
                        total_tokens: 215,
                    },
                })
            }
        }

        fn model(&self) -> &str {
            "gpt-curator-test"
        }

        fn max_turns(&self) -> u32 {
            4
        }

        fn max_tokens(&self) -> u32 {
            1024
        }
    }

    let now = ts("2026-10-20T12:00:00Z");
    let user_id = Uuid::now_v7();
    insert_user(&pool, user_id, "llm_happy_user").await;

    let music = construct(LibraryWiring {
        pool: pool.clone(),
        providers: Vec::new(),
        enabled_providers: vec![YOUTUBE_MUSIC_PROVIDER_ID],
        dedup_mode: DedupMode::Off,
        search_response_budget: std::time::Duration::from_secs(2),
        media_roots: Vec::new(),
        artwork_host_suffixes: Vec::new(),
        w4: W4Dependencies {
            metadata: None,
            artwork_cache: None,
            delivery: None,
        },
    });
    let repo = Arc::new(PostgresTrackRepository::new(pool.clone()));

    for i in 1..=6 {
        create_track(
            &repo,
            LOCAL_PROVIDER_ID,
            SourceScope::Named("/music".to_owned()),
            &format!("happy_{i}.flac"),
            &format!("Happy Fresh {i}"),
            &format!("Happy Artist {i}"),
        )
        .await;
    }

    let taste = Arc::new(TasteProfileService::from_pool(
        pool.clone(),
        Clock::from_fn(move || now),
    ));
    taste.recompute_for_user(user_id).await.unwrap();

    let playlists_svc = Arc::new(ManagedPlaylistService::new(
        Arc::new(PostgresManagedPlaylistStore::new(pool.clone())),
        Clock::from_fn(move || now),
    ));
    let provisioned = playlists_svc
        .provision(&ManagedPlaylistProvision {
            owner_id: user_id,
            template_key: TemplateKey::new("discover_weekly").unwrap(),
            kind: ManagedPlaylistKind::DiscoverWeekly,
            name: "Discover Weekly".to_owned(),
            comment: None,
            naming_group: None,
            tags: ManagedTags::default(),
            source_spec: json!({"max_tracks": 5, "min_tracks": 5}),
            cadence: RefreshCadence::from_seconds(604_800).unwrap(),
            next_refresh_at: now,
            readonly: true,
            public: false,
        })
        .await
        .unwrap();

    let refresher = PersonalizedRefresher::new(
        pool.clone(),
        Arc::clone(&playlists_svc),
        taste,
        Clock::from_fn(move || now),
    )
    .with_llm(Arc::new(ToolUsingLlm(AtomicUsize::new(0))));

    refresher.refresh(&provisioned.playlist_id).await.unwrap();

    let runs = playlists_svc
        .list_runs(&provisioned.playlist_id, 5)
        .await
        .unwrap();
    assert_eq!(runs[0].status, RefreshRunStatus::Succeeded);
    assert_eq!(runs[0].llm_model.as_deref(), Some("gpt-curator-test"));
    assert_eq!(runs[0].llm_tokens_in, Some(300));
    assert_eq!(runs[0].llm_tokens_out, Some(60));
    assert_eq!(runs[0].tool_calls_count, Some(2));

    let detail = music
        .playlists
        .detail(user_id, &provisioned.playlist_id)
        .await
        .unwrap()
        .unwrap();
    assert_eq!(detail.entries.len(), 5);
}

#[sqlx::test(migrator = "whio_db::MIGRATOR")]
async fn daily_mix_1_and_2_pull_from_distinct_clusters_with_70_30_familiar_fresh_ratio(
    pool: PgPool,
) {
    use std::collections::HashSet;

    use crate::features::playlists::{
        taste::TasteCluster, templates::personalized_provisions_for_user,
    };

    let now = ts("2026-10-20T12:00:00Z");
    let user_id = Uuid::now_v7();
    insert_user(&pool, user_id, "daily_mix_user").await;

    let music = construct(LibraryWiring {
        pool: pool.clone(),
        providers: Vec::new(),
        enabled_providers: vec![YOUTUBE_MUSIC_PROVIDER_ID],
        dedup_mode: DedupMode::Off,
        search_response_budget: std::time::Duration::from_secs(2),
        media_roots: Vec::new(),
        artwork_host_suffixes: Vec::new(),
        w4: W4Dependencies {
            metadata: None,
            artwork_cache: None,
            delivery: None,
        },
    });
    let repo = Arc::new(PostgresTrackRepository::new(pool.clone()));

    let mut cluster1_familiar_ids = Vec::new();
    for i in 1..=8 {
        let artist = format!("Rock C1 Artist {i}");
        let t = create_track(
            &repo,
            LOCAL_PROVIDER_ID,
            SourceScope::Named("/music".to_owned()),
            &format!("c1_fam_{i}.flac"),
            &format!("C1 Familiar {i}"),
            &artist,
        )
        .await;
        crate::features::listens::listens_over(&repo)
            .submit_listen(&ListenSubmission::new(
                user_id,
                ListenOrigin::Native,
                t.id().clone(),
                now - TimeDelta::hours(i),
                None,
                Some(ListenExtent::new(0, 180_000, true)),
            ))
            .await
            .unwrap();
        cluster1_familiar_ids.push(*t.id().as_uuid());
    }
    let mut cluster1_fresh_ids = Vec::new();
    for i in 1..=4 {
        let t = create_track(
            &repo,
            LOCAL_PROVIDER_ID,
            SourceScope::Named("/music".to_owned()),
            &format!("c1_fresh_{i}.flac"),
            &format!("C1 Fresh {i}"),
            &format!("Rock C1 Artist {i}"),
        )
        .await;
        cluster1_fresh_ids.push(*t.id().as_uuid());
    }

    let mut cluster2_familiar_ids = Vec::new();
    for i in 1..=8 {
        let artist = format!("Synth C2 Artist {i}");
        let t = create_track(
            &repo,
            LOCAL_PROVIDER_ID,
            SourceScope::Named("/music".to_owned()),
            &format!("c2_fam_{i}.flac"),
            &format!("C2 Familiar {i}"),
            &artist,
        )
        .await;
        crate::features::listens::listens_over(&repo)
            .submit_listen(&ListenSubmission::new(
                user_id,
                ListenOrigin::Native,
                t.id().clone(),
                now - TimeDelta::hours(i),
                None,
                Some(ListenExtent::new(0, 180_000, true)),
            ))
            .await
            .unwrap();
        cluster2_familiar_ids.push(*t.id().as_uuid());
    }
    let mut cluster2_fresh_ids = Vec::new();
    for i in 1..=4 {
        let t = create_track(
            &repo,
            LOCAL_PROVIDER_ID,
            SourceScope::Named("/music".to_owned()),
            &format!("c2_fresh_{i}.flac"),
            &format!("C2 Fresh {i}"),
            &format!("Synth C2 Artist {i}"),
        )
        .await;
        cluster2_fresh_ids.push(*t.id().as_uuid());
    }

    let taste = Arc::new(TasteProfileService::from_pool(
        pool.clone(),
        Clock::from_fn(move || now),
    ));
    let mut profile = taste.recompute_for_user(user_id).await.unwrap();
    let clusters = vec![
        TasteCluster {
            id: "cluster_1".to_owned(),
            name: "Rock C1".to_owned(),
            vibe_tags: vec!["rock".to_owned()],
            artists: (1..=8).map(|i| format!("Rock C1 Artist {i}")).collect(),
            seed_track_ids: cluster1_familiar_ids[..2].to_vec(),
        },
        TasteCluster {
            id: "cluster_2".to_owned(),
            name: "Synth C2".to_owned(),
            vibe_tags: vec!["synth".to_owned()],
            artists: (1..=8).map(|i| format!("Synth C2 Artist {i}")).collect(),
            seed_track_ids: cluster2_familiar_ids[..2].to_vec(),
        },
    ];
    profile.clusters_json = serde_json::to_value(&clusters).unwrap();
    sqlx::query("UPDATE user_taste_profiles SET clusters_json = $2 WHERE user_id = $1")
        .bind(user_id)
        .bind(&profile.clusters_json)
        .execute(&pool)
        .await
        .unwrap();

    let playlists_svc = Arc::new(ManagedPlaylistService::new(
        Arc::new(PostgresManagedPlaylistStore::new(pool.clone())),
        Clock::from_fn(move || now),
    ));
    let provisions = personalized_provisions_for_user(user_id, Some(&profile), now).unwrap();
    let dm1_prov = provisions
        .into_iter()
        .filter(|p| p.kind == ManagedPlaylistKind::DailyMix)
        .map(|mut p| {
            p.source_spec["max_tracks"] = json!(10);
            p
        })
        .collect::<Vec<_>>();
    assert_eq!(dm1_prov.len(), 2);

    let dm1 = playlists_svc.provision(&dm1_prov[0]).await.unwrap();
    let dm2 = playlists_svc.provision(&dm1_prov[1]).await.unwrap();

    let refresher = PersonalizedRefresher::new(
        pool.clone(),
        Arc::clone(&playlists_svc),
        taste,
        Clock::from_fn(move || now),
    );
    refresher.refresh(&dm1.playlist_id).await.unwrap();
    refresher.refresh(&dm2.playlist_id).await.unwrap();

    let detail1 = music
        .playlists
        .detail(user_id, &dm1.playlist_id)
        .await
        .unwrap()
        .unwrap();
    let detail2 = music
        .playlists
        .detail(user_id, &dm2.playlist_id)
        .await
        .unwrap()
        .unwrap();

    assert_eq!(detail1.entries.len(), 10);
    assert_eq!(detail2.entries.len(), 10);

    let ids1: HashSet<Uuid> = detail1
        .entries
        .iter()
        .map(|e| *e.track().track().id().as_uuid())
        .collect();
    let ids2: HashSet<Uuid> = detail2
        .entries
        .iter()
        .map(|e| *e.track().track().id().as_uuid())
        .collect();
    assert!(
        ids1.is_disjoint(&ids2),
        "Daily Mix 1 and 2 must be disjoint"
    );

    let fam1: HashSet<Uuid> = cluster1_familiar_ids.into_iter().collect();
    let dm1_fam_count = ids1.intersection(&fam1).count();
    assert!(
        (6..=8).contains(&dm1_fam_count),
        "expected ~70% familiar in Daily Mix 1, got {dm1_fam_count}/10"
    );

    let fam2: HashSet<Uuid> = cluster2_familiar_ids.into_iter().collect();
    let dm2_fam_count = ids2.intersection(&fam2).count();
    assert!(
        (6..=8).contains(&dm2_fam_count),
        "expected ~70% familiar in Daily Mix 2, got {dm2_fam_count}/10"
    );
}

#[sqlx::test(migrator = "whio_db::MIGRATOR")]
async fn daylist_updates_title_comment_and_artwork_in_place_across_simulated_hours(pool: PgPool) {
    use std::sync::{
        Mutex,
        atomic::{AtomicUsize, Ordering},
    };

    use crate::features::playlists::PlaylistNaming;
    use crate::features::playlists::templates::daylist_provision;
    use whio_llm::{
        client::LlmChatClient,
        types::{ChatMessage, ChatRequest, ChatResponse, LlmError, TokenUsage, ToolCall},
    };

    struct DaylistMockLlm(AtomicUsize);

    #[async_trait]
    impl LlmChatClient for DaylistMockLlm {
        async fn complete(&self, request: &ChatRequest) -> Result<ChatResponse, LlmError> {
            let turn = self.0.fetch_add(1, Ordering::SeqCst);
            let prompt_text = request
                .messages
                .iter()
                .filter_map(|m| m.content.as_deref())
                .collect::<Vec<_>>()
                .join("\n");
            let (title, comment) = if prompt_text.contains("Sunday afternoon") {
                (
                    "Made for You/Lush Sunday afternoon",
                    "Warm jazz and down-tempo picks for Sunday.",
                )
            } else {
                (
                    "Bright Tuesday morning",
                    "High-spirit indie tracks for Tuesday morning.",
                )
            };
            let _ = turn;
            Ok(ChatResponse {
                model: "gpt-daylist-mock".to_owned(),
                message: ChatMessage::assistant(
                    None,
                    vec![ToolCall {
                        id: "tc_daylist".to_owned(),
                        name: "finalize_playlist".to_owned(),
                        arguments: json!({
                            "handles": ["c_01", "c_02", "c_03", "c_04", "c_05"],
                            "title": title,
                            "description": comment,
                            "rationale": "matched local time bucket"
                        }),
                        extra_content: None,
                    }],
                ),
                finish_reason: Some("tool_calls".to_owned()),
                usage: TokenUsage {
                    prompt_tokens: 90,
                    completion_tokens: 20,
                    total_tokens: 110,
                },
            })
        }

        fn model(&self) -> &str {
            "gpt-daylist-mock"
        }

        fn max_turns(&self) -> u32 {
            2
        }

        fn max_tokens(&self) -> u32 {
            1024
        }
    }

    let tue_utc = ts("2026-09-07T20:00:00Z"); // Tue 08:00 Pacific/Auckland (+12h)
    let sun_utc = ts("2026-09-13T02:00:00Z"); // Sun 14:00 Pacific/Auckland (+12h)
    let current_time = Arc::new(Mutex::new(tue_utc));
    let clock = {
        let shared = Arc::clone(&current_time);
        Clock::from_fn(move || *shared.lock().unwrap())
    };

    let user_id = Uuid::now_v7();
    sqlx::query("INSERT INTO users (id, username, display_name, timezone) VALUES ($1, $2, $3, $4)")
        .bind(user_id)
        .bind("daylist_user")
        .bind("Daylist User")
        .bind("Pacific/Auckland")
        .execute(&pool)
        .await
        .unwrap();

    let music = construct(LibraryWiring {
        pool: pool.clone(),
        providers: Vec::new(),
        enabled_providers: vec![YOUTUBE_MUSIC_PROVIDER_ID],
        dedup_mode: DedupMode::Off,
        search_response_budget: std::time::Duration::from_secs(2),
        media_roots: Vec::new(),
        artwork_host_suffixes: Vec::new(),
        w4: W4Dependencies {
            metadata: None,
            artwork_cache: None,
            delivery: None,
        },
    });
    let repo = Arc::new(PostgresTrackRepository::new(pool.clone()));

    for i in 1..=6 {
        let t = create_track(
            &repo,
            LOCAL_PROVIDER_ID,
            SourceScope::Named("/music".to_owned()),
            &format!("daylist_{i}.flac"),
            &format!("Daylist Cut {i}"),
            &format!("Daylist Artist {i}"),
        )
        .await;
        crate::features::listens::listens_over(&repo)
            .submit_listen(&ListenSubmission::new(
                user_id,
                ListenOrigin::Native,
                t.id().clone(),
                if i <= 3 { tue_utc } else { sun_utc } - TimeDelta::minutes(10),
                None,
                Some(ListenExtent::new(0, 180_000, true)),
            ))
            .await
            .unwrap();
    }

    let taste = Arc::new(TasteProfileService::from_pool(pool.clone(), clock.clone()));
    taste.recompute_for_user(user_id).await.unwrap();

    let playlists_svc = Arc::new(ManagedPlaylistService::new(
        Arc::new(PostgresManagedPlaylistStore::new(pool.clone())),
        clock.clone(),
    ));
    let provisioned = playlists_svc
        .provision(&daylist_provision(user_id, tue_utc).unwrap())
        .await
        .unwrap();

    let refresher =
        PersonalizedRefresher::new(pool.clone(), Arc::clone(&playlists_svc), taste, clock)
            .with_llm(Arc::new(DaylistMockLlm(AtomicUsize::new(0))));

    // 1. Refresh at Tuesday 08:00 local
    refresher.refresh(&provisioned.playlist_id).await.unwrap();

    let after_tue = playlists_svc
        .find(&provisioned.playlist_id)
        .await
        .unwrap()
        .unwrap();
    let detail_tue = music
        .playlists
        .detail(user_id, &provisioned.playlist_id)
        .await
        .unwrap()
        .unwrap();
    assert_eq!(after_tue.playlist_id, provisioned.playlist_id);
    assert_eq!(detail_tue.playlist.name(), "Bright Tuesday morning");
    assert_eq!(
        PlaylistNaming::Flat.display_name(&detail_tue.playlist),
        "Bright Tuesday morning"
    );
    assert_eq!(
        PlaylistNaming::Grouped.display_name(&detail_tue.playlist),
        "Made for You/Bright Tuesday morning"
    );
    let rev_after_tue = after_tue.artwork_revision;
    let valid_tue = after_tue.next_refresh_at;

    // 2. Advance simulated clock to Sunday 14:00 local and refresh again
    *current_time.lock().unwrap() = sun_utc;
    refresher.refresh(&provisioned.playlist_id).await.unwrap();

    let after_sun = playlists_svc
        .find(&provisioned.playlist_id)
        .await
        .unwrap()
        .unwrap();
    let detail_sun = music
        .playlists
        .detail(user_id, &provisioned.playlist_id)
        .await
        .unwrap()
        .unwrap();
    assert_eq!(after_sun.playlist_id, provisioned.playlist_id);
    // Strip accidental folder prefix while keeping naming_group = "Made for You"
    assert_eq!(detail_sun.playlist.name(), "Lush Sunday afternoon");
    assert_eq!(
        PlaylistNaming::Grouped.display_name(&detail_sun.playlist),
        "Made for You/Lush Sunday afternoon"
    );
    assert_eq!(after_sun.artwork_revision, rev_after_tue + 1);
    assert!(after_sun.next_refresh_at > valid_tue);

    let runs = playlists_svc
        .list_runs(&provisioned.playlist_id, 5)
        .await
        .unwrap();
    assert_eq!(runs[0].status, RefreshRunStatus::Succeeded);
    assert_eq!(runs[0].llm_model.as_deref(), Some("gpt-daylist-mock"));
    assert_eq!(runs[0].llm_tokens_in, Some(90));
    assert_eq!(runs[0].llm_tokens_out, Some(20));
    assert_eq!(runs[0].tool_calls_count, Some(1));
    assert_eq!(
        runs[0]
            .summary_json
            .as_ref()
            .and_then(|v| v["bucket"].as_str()),
        Some("weekend_afternoon")
    );
}
