//! End-to-end worker test for hyper-contextual *Daylist* refresh over
//! `whio-worker`, Postgres, a fake YTM resolver, and a fake OpenAI-compat LLM
//! server.

use std::{
    sync::{
        Arc,
        atomic::{AtomicUsize, Ordering},
    },
    time::Duration,
};

use axum::{
    Json, Router,
    extract::State,
    routing::{get, post},
};
use chrono::Utc;
use serde_json::{Value, json};
use sqlx::PgPool;
use uuid::Uuid;
use whio_core::features::listens::{ListenExtent, ListenOrigin, ListenStore, ListenSubmission};
use whio_core::{
    app::database::Database,
    features::{
        music_library::{
            PostgresTrackRepository,
            domain::{LOCAL_PROVIDER_ID, ProviderId, SourceIdentity, SourceScope, TrackMetadata},
            test_support::CatalogueWrite,
        },
        playlists::{
            jobs::{PLAYLISTS_QUEUE, enqueue_personalized_refresh},
            managed::{ManagedPlaylistService, PostgresManagedPlaylistStore, RefreshRunStatus},
            templates::daylist_provision,
        },
    },
};
use whio_platform::clock::Clock;

use crate::support::worker::Worker;

async fn ytm_capabilities() -> Json<Value> {
    Json(json!({
        "contract_version": "1",
        "providers": [{"provider_id": "youtube_music", "capabilities": [
            "catalogue.search",
            "catalogue.playlist-search",
            "catalogue.playlist",
        ]}],
    }))
}

async fn serve_fake_ytm() -> String {
    let app = Router::new().route("/v1/capabilities", get(ytm_capabilities));
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let base = format!("http://{}", listener.local_addr().unwrap());
    tokio::spawn(async move {
        axum::serve(listener, app).await.unwrap();
    });
    base
}

async fn fake_llm_chat(State(calls): State<Arc<AtomicUsize>>) -> Json<Value> {
    calls.fetch_add(1, Ordering::SeqCst);
    Json(json!({
        "model": "gpt-worker-daylist",
        "choices": [{
            "index": 0,
            "message": {
                "role": "assistant",
                "content": null,
                "tool_calls": [{
                    "id": "call_fin",
                    "type": "function",
                    "function": {
                        "name": "finalize_playlist",
                        "arguments": serde_json::json!({
                            "handles": ["c_01", "c_02", "c_03", "c_04", "c_05"],
                            "title": "Worker Kinetic Morning",
                            "description": "Handpicked via worker LLM session",
                            "rationale": "Morning energy boost"
                        }).to_string()
                    }
                }]
            },
            "finish_reason": "tool_calls"
        }],
        "usage": {
            "prompt_tokens": 111,
            "completion_tokens": 29,
            "total_tokens": 140
        }
    }))
}

async fn serve_fake_llm() -> (String, Arc<AtomicUsize>) {
    let calls = Arc::new(AtomicUsize::new(0));
    let app = Router::new()
        .route("/v1/chat/completions", post(fake_llm_chat))
        .with_state(Arc::clone(&calls));
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let base = format!("http://{}/v1", listener.local_addr().unwrap());
    tokio::spawn(async move {
        axum::serve(listener, app).await.unwrap();
    });
    (base, calls)
}

#[sqlx::test(migrator = "whio_db::MIGRATOR")]
async fn worker_refreshes_daylist_in_place_and_records_llm_telemetry(pool: PgPool) {
    Database::connect(&crate::support::worker::database_url(&pool))
        .await
        .expect("worker migrations");

    let ytm_base = serve_fake_ytm().await;
    let (llm_base, llm_calls) = serve_fake_llm().await;

    let user_id = Uuid::now_v7();
    sqlx::query("INSERT INTO users (id, username, display_name, timezone) VALUES ($1, $2, $3, $4)")
        .bind(user_id)
        .bind("worker_daylist_user")
        .bind("Worker Daylist User")
        .bind("Pacific/Auckland")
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
                    format!("worker-dl-{i}.flac"),
                )
                .unwrap(),
                TrackMetadata::from_names(
                    format!("Worker Song {i}"),
                    vec![format!("Worker Artist {i}")],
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

    let playlists = ManagedPlaylistService::new(
        Arc::new(PostgresManagedPlaylistStore::new(pool.clone())),
        Clock::system(),
    );
    let provisioned = playlists
        .provision(&daylist_provision(user_id, now).unwrap())
        .await
        .unwrap();
    let initial_artwork_rev = provisioned.artwork_revision;

    let mut worker = Worker::start_with(
        &pool,
        PLAYLISTS_QUEUE,
        &[
            ("WHIO_YOUTUBE_ENABLED", "true"),
            ("WHIO_YOUTUBE_RESOLVER_URL", ytm_base.as_str()),
            ("WHIO_LLM_ENABLED", "true"),
            ("WHIO_LLM_BASE_URL", llm_base.as_str()),
            ("WHIO_LLM_MODEL", "gpt-worker-daylist"),
            ("WHIO_LLM_API_KEY", "test-secret-never-logged"),
        ],
    );
    worker.await_health("/health/ready", 200).await;

    enqueue_personalized_refresh(&pool, *provisioned.playlist_id.as_uuid())
        .await
        .unwrap();

    let deadline = tokio::time::Instant::now() + Duration::from_secs(30);
    loop {
        let runs = playlists
            .list_runs(&provisioned.playlist_id, 5)
            .await
            .unwrap();
        if let Some(run) = runs.first()
            && run.status != RefreshRunStatus::Running
        {
            assert_eq!(run.status, RefreshRunStatus::Succeeded, "{}", worker.log());
            assert_eq!(run.tracks_written, Some(5));
            assert_eq!(run.llm_model.as_deref(), Some("gpt-worker-daylist"));
            assert_eq!(run.llm_tokens_in, Some(111));
            assert_eq!(run.llm_tokens_out, Some(29));
            assert_eq!(run.tool_calls_count, Some(1));
            assert!(run.summary_json.is_some());
            break;
        }
        assert!(
            tokio::time::Instant::now() < deadline,
            "worker daylist refresh timed out:\n{}",
            worker.log()
        );
        tokio::time::sleep(Duration::from_millis(50)).await;
    }

    assert!(llm_calls.load(Ordering::SeqCst) >= 1);

    let refreshed = playlists
        .find(&provisioned.playlist_id)
        .await
        .unwrap()
        .unwrap();
    assert_eq!(refreshed.playlist_id, provisioned.playlist_id);
    assert_eq!(refreshed.name, "Worker Kinetic Morning");
    assert_eq!(
        refreshed.comment.as_deref(),
        Some("Handpicked via worker LLM session")
    );
    assert_eq!(refreshed.artwork_revision, initial_artwork_rev + 1);
    assert!(refreshed.next_refresh_at > now);
}
