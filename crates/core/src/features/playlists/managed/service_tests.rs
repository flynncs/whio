use std::sync::Arc;

use chrono::{DateTime, Duration, Utc};
use sqlx::PgPool;
use uuid::Uuid;

use crate::features::music_library::{
    domain::{PlaylistId, ProviderId, SourceIdentity, SourceScope, TrackId, TrackMetadata},
    test_support::{CatalogueWrite, PostgresTrackRepository},
};
use crate::features::playlists::managed::{
    ManagedPlaylistError, ManagedPlaylistKind, ManagedPlaylistProvision, ManagedPlaylistRefresh,
    ManagedPlaylistService, ManagedPlaylistStore, PostgresManagedPlaylistStore, RefreshRunFinish,
    RefreshRunStatus, RefreshStrategy,
};
use crate::features::playlists::{CommentPatch, PlaylistStore};
use whio_platform::clock::Clock;

fn local_source(external_id: &str) -> SourceIdentity {
    SourceIdentity::new(
        ProviderId::new("local".to_owned()).unwrap(),
        SourceScope::Named("/music".to_owned()),
        external_id.to_owned(),
    )
    .unwrap()
}

fn track_metadata(title: &str) -> TrackMetadata {
    TrackMetadata::from_names(title.to_owned(), vec!["Artist".to_owned()], Some(1_000)).unwrap()
}

async fn seed_track(pool: &PgPool, name: &str) -> TrackId {
    PostgresTrackRepository::new(pool.clone())
        .get_or_create(local_source(&format!("{name}.flac")), track_metadata(name))
        .await
        .unwrap()
        .id()
        .clone()
}

fn managed_service(pool: PgPool, now: DateTime<Utc>) -> ManagedPlaylistService {
    let store: Arc<dyn ManagedPlaylistStore> = Arc::new(PostgresManagedPlaylistStore::new(pool));
    ManagedPlaylistService::new(store, Clock::from_fn(move || now))
}

fn gym_provision(
    owner_id: Uuid,
    template_key: &str,
    name: &str,
    next_refresh_at: DateTime<Utc>,
) -> ManagedPlaylistProvision {
    ManagedPlaylistProvision::new(
        owner_id,
        name,
        Some("Auto-refreshed workout mix"),
        true,
        template_key,
        ManagedPlaylistKind::Algotorial,
        Some("Moods"),
        &["Gym".to_owned(), " workout ".to_owned(), "gym".to_owned()],
        serde_json::json!({ "query": "gym music" }),
        86_400,
        next_refresh_at,
        true,
    )
    .unwrap()
}

#[sqlx::test(migrator = "whio_db::MIGRATOR")]
async fn system_curator_and_managed_provisioning_are_idempotent(pool: PgPool) {
    let now = DateTime::from_timestamp(1_700_000_000, 0).unwrap();
    let service = managed_service(pool, now);

    let (first_curator, second_curator) = tokio::join!(
        service.ensure_system_curator(),
        service.ensure_system_curator()
    );
    let curator_id = first_curator.unwrap();
    assert_eq!(curator_id, second_curator.unwrap());

    let spec_a = gym_provision(curator_id, "mood.gym", "Gym Music", now);
    let spec_b = gym_provision(curator_id, "mood.gym", "Gym Music", now);
    let (left, right) = tokio::join!(service.provision(&spec_a), service.provision(&spec_b));
    let left = left.unwrap();
    let right = right.unwrap();
    assert_eq!(left.playlist_id, right.playlist_id);
    assert!(left.readonly);
    assert_eq!(
        left.tags.as_slice(),
        &["gym".to_owned(), "workout".to_owned()]
    );

    let third = service
        .provision(&gym_provision(curator_id, "mood.gym", "Gym Music", now))
        .await
        .unwrap();
    assert_eq!(third.playlist_id, left.playlist_id);
}

#[sqlx::test(migrator = "whio_db::MIGRATOR")]
async fn managed_refresh_updates_in_place_serializes_concurrently_and_logs_runs(pool: PgPool) {
    let t0 = DateTime::from_timestamp(1_700_000_000, 0).unwrap();
    let service = managed_service(pool.clone(), t0);
    let playlist_store = crate::features::playlists::PostgresPlaylistStore::new(pool.clone());
    let curator = service.ensure_system_curator().await.unwrap();
    let first = seed_track(&pool, "First").await;
    let second = seed_track(&pool, "Second").await;
    let third = seed_track(&pool, "Third").await;

    let playlist = service
        .provision(&gym_provision(
            curator,
            "charts.global",
            "Top 50 Global",
            t0,
        ))
        .await
        .unwrap();
    let original_id = playlist.playlist_id.clone();

    assert!(
        service
            .record_refresh_error(&original_id, Some("transient upstream timeout"))
            .await
            .unwrap()
    );

    let t1 = t0 + Duration::hours(1);
    let next1 = t1 + Duration::days(1);
    let run_id = service
        .start_run_at(&original_id, RefreshStrategy::YtmEditorial, t1)
        .await
        .unwrap();

    let refresh1 = ManagedPlaylistRefresh::new(
        None,
        CommentPatch::Set(Some("Updated today".to_owned())),
        vec![first.clone(), second.clone()],
        t1,
        next1,
        Some(Some("https://example.invalid/cover.jpg")),
        true,
    )
    .unwrap();
    let refreshed = service
        .apply_refresh(&original_id, &refresh1)
        .await
        .unwrap();

    assert_eq!(refreshed.playlist_id, original_id);
    assert_eq!(refreshed.revision, 1);
    assert_eq!(refreshed.comment.as_deref(), Some("Updated today"));
    assert_eq!(refreshed.track_count, 2);
    assert_eq!(refreshed.last_refreshed_at, Some(t1));
    assert_eq!(refreshed.next_refresh_at, next1);
    assert_eq!(refreshed.artwork_revision, 1);
    assert_eq!(refreshed.last_error, None);

    service
        .finish_run(
            run_id,
            &RefreshRunFinish {
                finished_at: t1 + Duration::seconds(5),
                status: RefreshRunStatus::Succeeded,
                strategy: RefreshStrategy::YtmEditorial,
                tracks_written: Some(2),
                tracks_retained: Some(0),
                llm_model: None,
                llm_tokens_in: None,
                llm_tokens_out: None,
                tool_calls_count: None,
                summary_json: Some(serde_json::json!({ "source": "ytm_charts" })),
                error_message: None,
            },
        )
        .await
        .unwrap();

    let runs = service.list_runs(&original_id, 10).await.unwrap();
    assert_eq!(runs.len(), 1);
    assert_eq!(runs[0].status, RefreshRunStatus::Succeeded);
    assert_eq!(runs[0].tracks_written, Some(2));

    let t2 = t1 + Duration::hours(2);
    let patch_a = ManagedPlaylistRefresh::new(
        Some("Top 50 Global"),
        CommentPatch::Keep,
        vec![third.clone(), first.clone()],
        t2,
        t2 + Duration::days(1),
        None,
        false,
    )
    .unwrap();
    let patch_b = ManagedPlaylistRefresh::new(
        Some("Top 50 Global"),
        CommentPatch::Keep,
        vec![second.clone()],
        t2,
        t2 + Duration::days(1),
        None,
        false,
    )
    .unwrap();
    let (res_a, res_b) = tokio::join!(
        service.apply_refresh(&original_id, &patch_a),
        service.apply_refresh(&original_id, &patch_b),
    );
    res_a.unwrap();
    res_b.unwrap();

    let current = service.find(&original_id).await.unwrap().unwrap();
    assert_eq!(current.playlist_id, original_id);
    assert_eq!(current.revision, 3);

    let final_tracks: Vec<TrackId> = playlist_store
        .playlist_occurrences(&original_id)
        .await
        .unwrap()
        .into_iter()
        .map(|entry| entry.track_id().clone())
        .collect();
    assert!(final_tracks == vec![third, first] || final_tracks == vec![second]);

    assert!(service.list_due_at(t1, 10).await.unwrap().is_empty());
    let due_after = service
        .list_due_at(t2 + Duration::days(2), 10)
        .await
        .unwrap();
    assert_eq!(
        due_after
            .iter()
            .map(|p| p.playlist_id.clone())
            .collect::<Vec<_>>(),
        vec![original_id]
    );
}

#[sqlx::test(migrator = "whio_db::MIGRATOR")]
async fn refresh_rejects_unknown_tracks_and_non_managed_playlists_without_mutation(pool: PgPool) {
    let now = DateTime::from_timestamp(1_700_000_000, 0).unwrap();
    let service = managed_service(pool.clone(), now);
    let playlist_store = crate::features::playlists::PostgresPlaylistStore::new(pool.clone());
    let curator = service.ensure_system_curator().await.unwrap();
    let known = seed_track(&pool, "Known").await;
    let unknown = TrackId::new();

    let managed = service
        .provision(&gym_provision(curator, "mood.gym", "Gym Music", now))
        .await
        .unwrap();

    let initial_refresh = ManagedPlaylistRefresh::new(
        None,
        CommentPatch::Keep,
        vec![known.clone()],
        now,
        now + Duration::days(1),
        None,
        false,
    )
    .unwrap();
    service
        .apply_refresh(&managed.playlist_id, &initial_refresh)
        .await
        .unwrap();

    let bad_refresh = ManagedPlaylistRefresh::new(
        None,
        CommentPatch::Keep,
        vec![unknown.clone()],
        now + Duration::hours(1),
        now + Duration::days(2),
        None,
        false,
    )
    .unwrap();
    let err = service
        .apply_refresh(&managed.playlist_id, &bad_refresh)
        .await
        .unwrap_err();
    assert!(matches!(err, ManagedPlaylistError::UnknownTrack { track_id } if track_id == unknown));

    let retained: Vec<TrackId> = playlist_store
        .playlist_occurrences(&managed.playlist_id)
        .await
        .unwrap()
        .into_iter()
        .map(|entry| entry.track_id().clone())
        .collect();
    assert_eq!(retained, vec![known]);

    let manual = playlist_store
        .create_playlist(curator, "Manual", None)
        .await
        .unwrap();
    let missing_err = service
        .apply_refresh(manual.id(), &initial_refresh)
        .await
        .unwrap_err();
    assert!(matches!(missing_err, ManagedPlaylistError::NotFound));
    assert!(matches!(
        service
            .apply_refresh(&PlaylistId::new(), &initial_refresh)
            .await,
        Err(ManagedPlaylistError::NotFound)
    ));
}

fn youtube_source(external_id: &str) -> SourceIdentity {
    SourceIdentity::new(
        ProviderId::new("youtube_music".to_owned()).unwrap(),
        SourceScope::Global,
        external_id.to_owned(),
    )
    .unwrap()
}

#[sqlx::test(migrator = "whio_db::MIGRATOR")]
async fn the_starter_catalog_provisions_once(pool: PgPool) {
    use crate::features::playlists::managed::starter::STARTER_TEMPLATES;

    let now = DateTime::from_timestamp(1_700_000_000, 0).unwrap();
    let service = managed_service(pool, now);

    let first = service.provision_starter().await.unwrap();
    let second = service.provision_starter().await.unwrap();

    assert_eq!(first.len(), STARTER_TEMPLATES.len());
    let ids = |playlists: &[crate::features::playlists::managed::ManagedPlaylist]| {
        playlists
            .iter()
            .map(|playlist| playlist.playlist_id.clone())
            .collect::<Vec<_>>()
    };
    assert_eq!(ids(&first), ids(&second));
    assert!(
        first
            .iter()
            .all(|playlist| playlist.readonly && playlist.public)
    );
    assert!(first.iter().all(|playlist| playlist.next_refresh_at <= now));
    assert_eq!(
        service.list_due(100).await.unwrap().len(),
        STARTER_TEMPLATES.len()
    );
}

#[sqlx::test(migrator = "whio_db::MIGRATOR")]
async fn recordings_are_tracks_with_another_source_owned_first(pool: PgPool) {
    use crate::features::playlists::managed::{PostgresRecordingLookup, RecordingLookup};

    let tracks = PostgresTrackRepository::new(pool.clone());
    let metadata = |title: &str, artists: &[&str]| {
        TrackMetadata::from_names(
            title.to_owned(),
            artists.iter().map(|name| (*name).to_owned()).collect(),
            Some(175_000),
        )
        .unwrap()
    };
    let streamed = tracks
        .get_or_create(
            youtube_source("ATV1"),
            metadata("Espresso", &["Sabrina Carpenter"]),
        )
        .await
        .unwrap();
    let owned = tracks
        .get_or_create(
            local_source("espresso.flac"),
            metadata("Espresso", &["Sabrina Carpenter", "Someone"]),
        )
        .await
        .unwrap();
    tracks
        .get_or_create(
            youtube_source("OMV1"),
            metadata("Espresso (Official Video)", &["Sabrina Carpenter"]),
        )
        .await
        .unwrap();
    tracks
        .get_or_create(
            youtube_source("ATVother"),
            metadata("Espresso", &["Another Artist"]),
        )
        .await
        .unwrap();

    let found = PostgresRecordingLookup::new(pool)
        .recordings("sabrina CARPENTER", "ESPRESSO", &youtube_source("OMV1"), 10)
        .await
        .unwrap();

    assert_eq!(
        found
            .iter()
            .map(|recording| (recording.track_id.clone(), recording.owned))
            .collect::<Vec<_>>(),
        vec![(owned.id().clone(), true), (streamed.id().clone(), false)],
        "the video's own track and other artists' tracks are not recordings"
    );
    assert_eq!(found[0].artists, ["Sabrina Carpenter", "Someone"]);
    assert_eq!(found[0].duration_ms, Some(175_000));
}
