use std::sync::Arc;

use chrono::{DateTime, TimeDelta, Utc};
use sqlx::PgPool;
use uuid::Uuid;

use crate::features::listens::{ListenExtent, ListenOrigin, ListenStore, ListenSubmission};
use crate::features::music_library::{
    PostgresTrackRepository,
    domain::{ProviderId, SourceIdentity, SourceScope, Track, TrackMetadata},
    storage::contracts::CatalogueWrite,
};
use whio_platform::clock::Clock;

use super::domain::TimeBucketKey;
use super::service::TasteProfileService;
use super::store::PostgresTasteStore;

async fn insert_user(pool: &PgPool, id: Uuid, username: &str, timezone: &str) {
    sqlx::query("INSERT INTO users (id, username, display_name, timezone) VALUES ($1, $2, $3, $4)")
        .bind(id)
        .bind(username)
        .bind(username)
        .bind(timezone)
        .execute(pool)
        .await
        .unwrap();
}

async fn create_track(repo: &PostgresTrackRepository, title: &str, artist: &str) -> Track {
    let source = SourceIdentity::new(
        ProviderId::new("local".to_owned()).unwrap(),
        SourceScope::Named("/music".to_owned()),
        format!("{artist}-{title}"),
    )
    .unwrap();
    let meta = TrackMetadata::from_names(title.to_owned(), vec![artist.to_owned()], Some(200_000))
        .unwrap();
    repo.get_or_create(source, meta).await.unwrap()
}

fn ts(raw: &str) -> DateTime<Utc> {
    raw.parse().unwrap()
}

#[sqlx::test(migrator = "whio_db::MIGRATOR")]
async fn time_buckets_respect_user_timezone(pool: PgPool) {
    let repo = Arc::new(PostgresTrackRepository::new(pool.clone()));
    let user_id = Uuid::now_v7();
    insert_user(&pool, user_id, "auckland_user", "Pacific/Auckland").await;

    let morning_track = create_track(&repo, "Morning Coffee", "Artist M").await;
    let weekend_track = create_track(&repo, "Saturday Walk", "Artist W").await;

    // 2026-09-07T21:00:00Z in Pacific/Auckland (+12h NZST) is Tue 2026-09-08 09:00 -> WeekdayMorning.
    // (In UTC it would be Mon 21:00 -> WeekdayEvening!)
    crate::features::listens::listens_over(&repo)
        .submit_listen(&ListenSubmission::new(
            user_id,
            ListenOrigin::ReportPlayback,
            morning_track.id().clone(),
            ts("2026-09-07T21:00:00Z"),
            Some(crate::features::listens::ListenSessionId::new("s-morn".to_owned()).unwrap()),
            Some(ListenExtent::new(0, 180_000, true)),
        ))
        .await
        .unwrap();

    // 2026-09-05T02:00:00Z in Pacific/Auckland (+12h NZST) is Sat 2026-09-05 14:00 -> WeekendAfternoon.
    // (In UTC it would be Sat 02:00 -> WeekendLateNight!)
    crate::features::listens::listens_over(&repo)
        .submit_listen(&ListenSubmission::new(
            user_id,
            ListenOrigin::ReportPlayback,
            weekend_track.id().clone(),
            ts("2026-09-05T02:00:00Z"),
            Some(crate::features::listens::ListenSessionId::new("s-wknd".to_owned()).unwrap()),
            Some(ListenExtent::new(0, 180_000, true)),
        ))
        .await
        .unwrap();

    let now = ts("2026-09-08T00:00:00Z");
    let store = Arc::new(PostgresTasteStore::new(pool.clone()));
    let service = TasteProfileService::new(
        store,
        Arc::new(crate::features::listens::listens_over(&repo))
            as Arc<dyn crate::features::listens::ListenStore>,
        Clock::from_fn(move || now),
    );

    let profile = service.recompute_for_user(user_id).await.unwrap();
    assert_eq!(profile.source_stats.timezone, "Pacific/Auckland");

    let weekday_morning = profile
        .time_buckets
        .get(&TimeBucketKey::WeekdayMorning)
        .expect("weekday_morning bucket");
    assert_eq!(weekday_morning.listen_count, 1);
    assert_eq!(
        weekday_morning.top_tracks[0].track_id,
        *morning_track.id().as_uuid()
    );

    let weekend_afternoon = profile
        .time_buckets
        .get(&TimeBucketKey::WeekendAfternoon)
        .expect("weekend_afternoon bucket");
    assert_eq!(weekend_afternoon.listen_count, 1);
    assert_eq!(
        weekend_afternoon.top_tracks[0].track_id,
        *weekend_track.id().as_uuid()
    );
    assert!(
        !profile
            .time_buckets
            .contains_key(&TimeBucketKey::WeekdayEvening)
    );
    assert!(
        !profile
            .time_buckets
            .contains_key(&TimeBucketKey::WeekendLateNight)
    );
}

#[sqlx::test(migrator = "whio_db::MIGRATOR")]
async fn recompute_persists_profile_cooldowns_suppression_and_preserves_clusters(pool: PgPool) {
    let repo = Arc::new(PostgresTrackRepository::new(pool.clone()));
    let user_id = Uuid::now_v7();
    insert_user(&pool, user_id, "flynn", "UTC").await;

    let good = create_track(&repo, "Good Track", "Good Artist").await;
    let skipped = create_track(&repo, "Skipped Track", "Skip Artist").await;
    let hated = create_track(&repo, "Hated Track", "Bad Artist").await;

    let now = ts("2026-10-15T12:00:00Z");

    crate::features::listens::listens_over(&repo)
        .submit_listen(&ListenSubmission::new(
            user_id,
            ListenOrigin::Native,
            good.id().clone(),
            now - TimeDelta::hours(2),
            None,
            Some(ListenExtent::new(0, 180_000, true)),
        ))
        .await
        .unwrap();

    for idx in 0..2 {
        crate::features::listens::listens_over(&repo)
            .submit_listen(&ListenSubmission::new(
                user_id,
                ListenOrigin::ReportPlayback,
                skipped.id().clone(),
                now - TimeDelta::days(idx + 1),
                Some(
                    crate::features::listens::ListenSessionId::new(format!("skip-{idx}")).unwrap(),
                ),
                Some(ListenExtent::new(0, 12_000, false)),
            ))
            .await
            .unwrap();
    }

    sqlx::query("INSERT INTO track_ratings (user_id, track_id, rating) VALUES ($1, $2, 1)")
        .bind(user_id)
        .bind(hated.id().as_uuid())
        .execute(&pool)
        .await
        .unwrap();

    // Seed an existing cluster payload to verify recompute preserves clusters_json.
    let existing_clusters = serde_json::json!([{"label": "Synthwave", "artists": ["Good Artist"]}]);
    sqlx::query("INSERT INTO user_taste_profiles (user_id, clusters_json) VALUES ($1, $2)")
        .bind(user_id)
        .bind(&existing_clusters)
        .execute(&pool)
        .await
        .unwrap();

    let service = TasteProfileService::from_pool(pool.clone(), Clock::from_fn(move || now));
    let profile = service.recompute_for_user(user_id).await.unwrap();

    assert_eq!(profile.cooldown_track_ids, vec![*skipped.id().as_uuid()]);
    assert_eq!(profile.suppressed_track_ids, vec![*hated.id().as_uuid()]);
    assert_eq!(profile.clusters_json, existing_clusters);

    let loaded = service.get_profile(user_id).await.unwrap().unwrap();
    assert_eq!(loaded.clusters_json, existing_clusters);
    assert_eq!(
        loaded.short_term.top_tracks[0].track_id,
        *good.id().as_uuid()
    );
}

#[sqlx::test(migrator = "whio_db::MIGRATOR")]
async fn cold_start_user_with_zero_listens_and_no_genres_succeeds(pool: PgPool) {
    let repo = Arc::new(PostgresTrackRepository::new(pool.clone()));
    let user_id = Uuid::now_v7();
    insert_user(&pool, user_id, "newbie", "UTC").await;

    let track = create_track(&repo, "YTM Only Track", "YTM Artist").await;
    sqlx::query("INSERT INTO track_favorites (user_id, track_id) VALUES ($1, $2)")
        .bind(user_id)
        .bind(track.id().as_uuid())
        .execute(&pool)
        .await
        .unwrap();

    let service = TasteProfileService::from_pool(pool.clone(), Clock::system());
    let profile = service.recompute_for_user(user_id).await.unwrap();

    assert!(profile.source_stats.cold_start);
    assert_eq!(profile.source_stats.qualified_listens, 0);
    assert!(profile.long_term.top_genres.is_empty());
    assert_eq!(profile.long_term.top_tracks.len(), 1);
    assert_eq!(
        profile.long_term.top_tracks[0].track_id,
        *track.id().as_uuid()
    );
}

#[sqlx::test(migrator = "whio_db::MIGRATOR")]
async fn import_history_backfills_listens_idempotently(pool: PgPool) {
    let repo = Arc::new(PostgresTrackRepository::new(pool.clone()));
    let user_id = Uuid::now_v7();
    insert_user(&pool, user_id, "importer", "UTC").await;

    let t1 = create_track(&repo, "Track One", "Artist One").await;
    let _t2 = create_track(&repo, "Track Two", "Artist Two").await;

    let payload = serde_json::json!([
        {
            "track_id": t1.id().as_uuid(),
            "listened_at": "2026-08-01T10:00:00Z"
        },
        {
            "title": "track two",
            "artist": "ARTIST TWO",
            "listened_at": "2026-08-02T11:00:00Z"
        },
        {
            "title": "Unknown Song",
            "artist": "Ghost",
            "listened_at": "2026-08-03T12:00:00Z"
        }
    ]);
    let bytes = payload.to_string().into_bytes();

    let service = TasteProfileService::from_pool(pool.clone(), Clock::system());
    let first = service.import_history(user_id, &bytes).await.unwrap();
    assert_eq!(first.imported, 2);
    assert_eq!(first.duplicates, 0);
    assert_eq!(first.unmatched, 1);

    let second = service.import_history(user_id, &bytes).await.unwrap();
    assert_eq!(second.imported, 0);
    assert_eq!(second.duplicates, 2);
    assert_eq!(second.unmatched, 1);
}

#[sqlx::test(migrator = "whio_db::MIGRATOR")]
async fn weekly_clusters_populate_3_to_6_non_overlapping_artist_groups(pool: PgPool) {
    use std::collections::HashSet;
    use std::sync::atomic::{AtomicUsize, Ordering};

    use async_trait::async_trait;

    use crate::features::playlists::managed::studio_match::normalize_name;
    use crate::features::playlists::taste::TasteCluster;
    use whio_llm::{
        client::LlmChatClient,
        types::{ChatMessage, ChatRequest, ChatResponse, LlmError, TokenUsage, ToolCall},
    };

    struct MockLlm(AtomicUsize);

    #[async_trait]
    impl LlmChatClient for MockLlm {
        async fn complete(&self, _request: &ChatRequest) -> Result<ChatResponse, LlmError> {
            self.0.fetch_add(1, Ordering::SeqCst);
            Ok(ChatResponse {
                model: "mock-cluster-model".to_owned(),
                message: ChatMessage::assistant(
                    None,
                    vec![ToolCall {
                        id: "tc_1".to_owned(),
                        name: "submit_taste_clusters".to_owned(),
                        arguments: serde_json::json!({
                            "clusters": [
                                { "name": "Wave One", "vibe_tags": ["indie"], "artists": ["Cluster Artist 1", "Cluster Artist 2"] },
                                { "name": "Wave Two", "vibe_tags": ["synth"], "artists": ["Cluster Artist 3", "Cluster Artist 4"] },
                                { "name": "Wave Three", "vibe_tags": ["jazz"], "artists": ["Cluster Artist 5", "Cluster Artist 6"] }
                            ]
                        }),
                        extra_content: None,
                    }],
                ),
                finish_reason: Some("tool_calls".to_owned()),
                usage: TokenUsage::default(),
            })
        }

        fn model(&self) -> &str {
            "mock-cluster-model"
        }

        fn max_turns(&self) -> u32 {
            1
        }

        fn max_tokens(&self) -> u32 {
            1024
        }
    }

    let repo = Arc::new(PostgresTrackRepository::new(pool.clone()));
    let user_id = Uuid::now_v7();
    insert_user(&pool, user_id, "cluster_user", "UTC").await;
    let now = ts("2026-10-20T12:00:00Z");

    for i in 1..=6 {
        let track = create_track(
            &repo,
            &format!("Cluster Song {i}"),
            &format!("Cluster Artist {i}"),
        )
        .await;
        crate::features::listens::listens_over(&repo)
            .submit_listen(&ListenSubmission::new(
                user_id,
                ListenOrigin::Native,
                track.id().clone(),
                now - TimeDelta::hours(i as i64),
                None,
                Some(ListenExtent::new(0, 180_000, true)),
            ))
            .await
            .unwrap();
    }

    // 1. Deterministic cluster synthesis on initial recompute
    let det_service = TasteProfileService::from_pool(pool.clone(), Clock::from_fn(move || now));
    let profile = det_service.recompute_for_user(user_id).await.unwrap();
    let det_clusters: Vec<TasteCluster> =
        serde_json::from_value(profile.clusters_json.clone()).unwrap();
    assert!((3..=6).contains(&det_clusters.len()));

    // 2. LLM-assisted weekly recompute_clusters_for_user respects max_turns=1 and updates clusters_json
    let llm = Arc::new(MockLlm(AtomicUsize::new(0)));
    let llm_service = TasteProfileService::from_pool(pool.clone(), Clock::from_fn(move || now))
        .with_llm(Arc::clone(&llm) as Arc<dyn LlmChatClient>);
    let clusters = llm_service
        .recompute_clusters_for_user(user_id)
        .await
        .unwrap();
    assert_eq!(llm.0.load(Ordering::SeqCst), 1);
    assert_eq!(clusters.len(), 3);

    let mut seen = HashSet::new();
    for cluster in &clusters {
        assert!(!cluster.artists.is_empty());
        assert!(!cluster.seed_track_ids.is_empty());
        for a in &cluster.artists {
            assert!(seen.insert(normalize_name(a)));
        }
    }

    let loaded = llm_service.get_profile(user_id).await.unwrap().unwrap();
    let persisted: Vec<TasteCluster> = serde_json::from_value(loaded.clusters_json).unwrap();
    assert_eq!(persisted, clusters);
}
