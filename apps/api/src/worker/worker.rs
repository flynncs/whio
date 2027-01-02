use std::sync::Arc;
use std::time::Duration;

use axum::{Json, Router, extract::State, http::StatusCode, response::IntoResponse, routing::get};
use serde::Serialize;
use sqlx::PgPool;
use thiserror::Error;
use tokio::net::TcpListener;

use crate::worker::jobs::{self, QueueRegistration};
use whio::core::{
    config::{Config, ConfigError, WorkerConfig},
    database::{Database, DatabaseError},
    startup::{WorkerState, shutdown_signal},
};
use whio::platform::jobs::{JobRunner, QueueSpec, RunnerBuilder, RunnerHealth};

const DEPRECATED_PROBE_QUEUE: &str = "whio.jobs.probe";
const DEFAULT_LEASE_DURATION: Duration = Duration::from_secs(300);

#[derive(Debug, Error)]
pub(crate) enum WorkerError {
    #[error(transparent)]
    Config(#[from] ConfigError),

    #[error("missing required WHIO_WORKER_QUEUES")]
    MissingQueues,

    #[error("unknown queue `{queue}` in WHIO_WORKER_QUEUES")]
    UnknownQueue { queue: String },

    #[error("no job handler is registered for queue `{queue}`")]
    UnregisteredQueue { queue: String },

    #[error("queue `{queue}` requires {dependency}, which is not configured")]
    UnavailableDependency {
        queue: String,
        dependency: &'static str,
    },

    #[error(transparent)]
    Database(#[from] DatabaseError),

    #[error("worker listener failed")]
    Listen(#[source] std::io::Error),

    #[error("worker server failed")]
    Serve(#[source] std::io::Error),

    #[error("worker server task failed")]
    Join(#[source] tokio::task::JoinError),

    #[error("a required worker dependency could not be constructed")]
    Dependency(#[source] whio::playback::providers::ProviderError),
}

#[derive(Serialize)]
struct WorkerHealth {
    status: &'static str,
    shutting_down: bool,
    postgres_connected: bool,
    alive: bool,
}

impl WorkerHealth {
    fn of(health: &RunnerHealth, status: &'static str) -> Self {
        Self {
            status,
            shutting_down: health.shutting_down,
            postgres_connected: health.postgres_connected,
            alive: health.alive,
        }
    }
}

pub async fn run() -> Result<(), Box<dyn std::error::Error>> {
    let config = Config::from_env()?;

    whio::platform::telemetry::init(&config.telemetry);

    let worker = config.worker.clone();
    let registered = jobs::queues();
    let queues = check_queues(&worker.queues, &registered)?;
    check_queue_dependencies(&queues, &config.integrations, config.acquisition.enabled)?;
    let database = Database::connect(&config.database_url).await?;
    let state = whio::core::startup::worker_state(&config, database.pool())
        .map_err(WorkerError::Dependency)?;
    let runner = build(&database.pool(), &queues, &worker, &config, state).start();

    tracing::info!(queues = ?worker.queues, "job worker starting");

    let _sweeper = spawn_playback_cache_sweep(&config, database.pool()).await;

    serve_until_shutdown(runner, worker).await
}

const PLAYBACK_CACHE_SWEEP_INTERVAL: Duration = Duration::from_secs(60 * 60);

async fn spawn_playback_cache_sweep(
    config: &Config,
    pool: PgPool,
) -> Option<tokio::task::JoinHandle<()>> {
    use whio::playback::cache::{ORPHAN_GRACE, PgPlaybackCacheStore, SweepConfig, sweep};

    let settings = config.playback_cache.as_ref()?;
    let root = match whio::core::startup::prepare_cache_dir(&settings.dir).await {
        Ok(root) => root,
        Err(error) => {
            tracing::warn!(
                %error,
                path = %settings.dir.display(),
                "playback cache directory is unusable; the cache sweep is disabled"
            );
            return None;
        }
    };
    let store = PgPlaybackCacheStore::new(pool);
    let sweep_config = SweepConfig {
        root,
        ttl: settings.ttl,
        max_bytes: settings.max_bytes,
        orphan_grace: ORPHAN_GRACE,
    };
    Some(tokio::spawn(async move {
        let mut interval = tokio::time::interval(PLAYBACK_CACHE_SWEEP_INTERVAL);
        interval.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Delay);
        loop {
            interval.tick().await;
            match sweep(&store, &sweep_config).await {
                Ok(report) if report.skipped => {
                    tracing::debug!("playback cache sweep skipped; another worker holds it");
                }
                Ok(report) => tracing::info!(
                    expired = report.expired,
                    evicted = report.evicted,
                    orphans = report.orphans,
                    removed_bytes = report.removed_bytes,
                    remaining_bytes = report.remaining_bytes,
                    "playback cache swept"
                ),
                Err(error) => tracing::warn!(%error, "playback cache sweep failed"),
            }
        }
    }))
}

fn check_queues<'a>(
    configured: &[String],
    registered: &'a [QueueRegistration],
) -> Result<Vec<&'a QueueRegistration>, WorkerError> {
    let active: Vec<&String> = configured
        .iter()
        .filter(|q| q.as_str() != DEPRECATED_PROBE_QUEUE)
        .collect();
    if active.is_empty() {
        return Err(WorkerError::MissingQueues);
    }

    active
        .into_iter()
        .map(|name| {
            let queue = registered
                .iter()
                .find(|queue| queue.name == name)
                .ok_or_else(|| WorkerError::UnknownQueue {
                    queue: name.clone(),
                })?;

            if queue.kinds.is_empty() {
                return Err(WorkerError::UnregisteredQueue {
                    queue: name.clone(),
                });
            }

            Ok(queue)
        })
        .collect()
}

fn check_queue_dependencies(
    queues: &[&QueueRegistration],
    integrations: &whio::integrations::IntegrationsConfig,
    acquisition_enabled: bool,
) -> Result<(), WorkerError> {
    for queue in queues {
        if queue.name == whio::metadata::jobs::METADATA_REFRESH_QUEUE
            && !integrations.has_document_provider()
        {
            return Err(WorkerError::UnavailableDependency {
                queue: queue.name.to_owned(),
                dependency: "a metadata document provider (WHIO_MUSICBRAINZ_ENABLED, WHIO_AUDIODB_ENABLED, WHIO_LISTENBRAINZ_METADATA_ENABLED or WHIO_YOUTUBE_ENABLED)",
            });
        }

        if queue.name == whio::playlists::jobs::PLAYLISTS_QUEUE && integrations.ytm.is_none() {
            return Err(WorkerError::UnavailableDependency {
                queue: queue.name.to_owned(),
                dependency: "the YouTube Music resolver (WHIO_YOUTUBE_ENABLED)",
            });
        }

        if queue.name == whio::acquisition::jobs::ACQUISITION_QUEUE && !acquisition_enabled {
            return Err(WorkerError::UnavailableDependency {
                queue: queue.name.to_owned(),
                dependency: "WHIO_ACQUISITION_ENABLED",
            });
        }
    }

    Ok(())
}

fn queue_spec(
    worker: &WorkerConfig,
    queue: &QueueRegistration,
    beets_deadline: Option<Duration>,
) -> QueueSpec {
    let max_workers = match queue.name {
        // Run managed playlist refreshes one at a time so nightly batches
        // don't hammer YouTube Music in parallel from one residential IP.
        whio::playlists::jobs::PLAYLISTS_QUEUE => 1,
        _ => worker.max_workers.max(1) as usize,
    };
    QueueSpec {
        name: queue.name.to_owned(),
        max_workers,
        lease_duration: queue_deadline(queue.name, beets_deadline),
        poll_interval: worker.poll_interval,
    }
}

fn queue_deadline(name: &str, beets_deadline: Option<Duration>) -> Duration {
    match name {
        whio::listens::jobs::LISTEN_DELIVERY_QUEUE => whio::listens::jobs::LISTEN_DELIVERY_DEADLINE,
        whio::acquisition::jobs::ACQUISITION_QUEUE => beets_deadline
            .map(|deadline| deadline + Duration::from_secs(120))
            .unwrap_or(DEFAULT_LEASE_DURATION),
        _ => DEFAULT_LEASE_DURATION,
    }
}

fn build(
    pool: &PgPool,
    queues: &[&QueueRegistration],
    worker: &WorkerConfig,
    config: &Config,
    state: WorkerState,
) -> RunnerBuilder {
    let mut builder = RunnerBuilder::new(pool.clone())
        .retry_policy(worker.retry_policy)
        .rescue_interval(worker.heartbeat_rescue_interval)
        .state(Arc::clone(&state.metadata));

    if let Some(subjects) = state.subjects.as_ref() {
        builder = builder.state(Arc::clone(subjects));
    }
    if let Some(delivery) = state.delivery.as_ref() {
        builder = builder.state(Arc::clone(delivery));
    }
    if let Some(acquisition) = state.acquisition.as_ref() {
        builder = builder.state(Arc::clone(acquisition));
    }
    if let Some(playlists) = state.playlists.as_ref() {
        builder = builder.state(Arc::clone(playlists));
    }

    let beets_deadline = config
        .integrations
        .beets
        .as_ref()
        .map(|beets| beets.deadline);

    for queue in queues {
        builder = builder.queue(queue_spec(worker, queue, beets_deadline));
        for register in queue.kinds {
            builder = register(builder);
        }
    }

    builder
}

async fn serve_until_shutdown(
    runner: JobRunner,
    worker: WorkerConfig,
) -> Result<(), Box<dyn std::error::Error>> {
    let runner = Arc::new(runner);
    let listener = TcpListener::bind(worker.bind_address)
        .await
        .map_err(WorkerError::Listen)?;

    tracing::info!(
        address = %worker.bind_address,
        drain_timeout_seconds = worker.drain_timeout.as_secs(),
        "worker health listening"
    );

    let (drained, drained_rx) = tokio::sync::oneshot::channel();
    let router = health_router(Arc::clone(&runner));
    let mut server = tokio::spawn(async move {
        axum::serve(listener, router)
            .with_graceful_shutdown(async move {
                let _ = drained_rx.await;
            })
            .await
    });

    tokio::select! {
        joined = &mut server => joined.map_err(WorkerError::Join)?.map_err(WorkerError::Serve)?,
        () = shutdown_signal() => {
            runner.shutdown(worker.drain_timeout).await;
            let _ = drained.send(());
            server.await.map_err(WorkerError::Join)?.map_err(WorkerError::Serve)?;
        }
    }

    Ok(())
}

fn health_router(runner: Arc<JobRunner>) -> Router {
    Router::new()
        .route("/health/live", get(live))
        .route("/health/ready", get(ready))
        .with_state(runner)
}

async fn live(State(runner): State<Arc<JobRunner>>) -> impl IntoResponse {
    let health = runner.health().await;
    if health.postgres_connected && health.alive {
        (StatusCode::OK, Json(WorkerHealth::of(&health, "ok"))).into_response()
    } else {
        (
            StatusCode::SERVICE_UNAVAILABLE,
            Json(WorkerHealth::of(&health, "not_ready")),
        )
            .into_response()
    }
}

async fn ready(State(runner): State<Arc<JobRunner>>) -> impl IntoResponse {
    let health = runner.health().await;
    if health.healthy {
        (StatusCode::OK, Json(WorkerHealth::of(&health, "ready"))).into_response()
    } else {
        (
            StatusCode::SERVICE_UNAVAILABLE,
            Json(WorkerHealth::of(&health, "not_ready")),
        )
            .into_response()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::worker::jobs::{KindRegistration, QueueRegistration};

    fn handler(builder: RunnerBuilder) -> RunnerBuilder {
        builder
    }

    fn registered<'a>(name: &'static str, kinds: &'a [KindRegistration]) -> Vec<QueueRegistration>
    where
        'a: 'static,
    {
        Vec::from([QueueRegistration { name, kinds }])
    }

    #[test]
    fn configured_queues_are_selected_from_the_registry() {
        let registry = registered("whio.metadata.refresh", &[handler]);
        let selected = check_queues(&["whio.metadata.refresh".to_owned()], &registry).unwrap();
        assert_eq!(
            selected.iter().map(|queue| queue.name).collect::<Vec<_>>(),
            vec!["whio.metadata.refresh"]
        );
    }

    #[test]
    fn deprecated_probe_queue_is_ignored_when_other_queues_are_configured() {
        let registry = registered("whio.metadata.refresh", &[handler]);
        let selected = check_queues(
            &[
                DEPRECATED_PROBE_QUEUE.to_owned(),
                "whio.metadata.refresh".to_owned(),
            ],
            &registry,
        )
        .unwrap();
        assert_eq!(selected.len(), 1);
        assert_eq!(selected[0].name, "whio.metadata.refresh");
    }

    #[test]
    fn an_unknown_configured_queue_is_rejected_and_named() {
        let registry = registered("whio.metadata.refresh", &[handler]);
        let error = check_queues(&["whio.jobs.other".to_owned()], &registry).unwrap_err();
        assert!(matches!(
            &error,
            WorkerError::UnknownQueue { queue } if queue == "whio.jobs.other"
        ));
    }

    #[test]
    fn a_configured_queue_without_a_handler_is_rejected_and_named() {
        let registry = registered("whio.metadata.refresh", &[]);
        let error = check_queues(&["whio.metadata.refresh".to_owned()], &registry).unwrap_err();
        assert!(matches!(
            &error,
            WorkerError::UnregisteredQueue { queue } if queue == "whio.metadata.refresh"
        ));
    }

    #[test]
    fn an_absent_queue_set_is_rejected() {
        let registry = registered("whio.metadata.refresh", &[handler]);
        assert!(matches!(
            check_queues(&[], &registry),
            Err(WorkerError::MissingQueues)
        ));
    }

    #[test]
    fn the_registry_declares_every_queue_with_a_handler() {
        let queues = jobs::queues();
        let names = queues.iter().map(|queue| queue.name).collect::<Vec<_>>();
        assert_eq!(
            names,
            vec![
                whio::metadata::jobs::METADATA_REFRESH_QUEUE,
                whio::listens::jobs::LISTEN_DELIVERY_QUEUE,
                whio::acquisition::jobs::ACQUISITION_QUEUE,
                whio::playlists::jobs::PLAYLISTS_QUEUE,
            ]
        );
        assert!(queues.iter().all(|queue| !queue.kinds.is_empty()));
    }
}
