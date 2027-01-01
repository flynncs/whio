//! Minimal durable Postgres job queue (`FOR UPDATE SKIP LOCKED` + `LISTEN/NOTIFY`).
//!
//! Zero idle database writes: workers sleep on `LISTEN whio_jobs` with a slow
//! fallback poll, and claiming against an empty queue executes a single read-only
//! index lookup.

use std::{
    any::{Any, TypeId},
    collections::HashMap,
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
    },
    time::Duration,
};

use chrono::{DateTime, Timelike, Utc};
use serde::Serialize;
use sqlx::{PgConnection, PgPool, postgres::PgListener};
use thiserror::Error;
use tokio::{sync::watch, task::JoinSet};
use uuid::Uuid;

pub const NOTIFY_CHANNEL: &str = "whio_jobs";

#[derive(Debug, Error)]
pub enum JobsError {
    #[error("job payload serialization failed")]
    Serialize(#[source] serde_json::Error),

    #[error("job database operation failed")]
    Query(#[source] sqlx::Error),
}

pub trait JobArgs: Serialize {
    fn kind() -> &'static str;
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum JobPhase {
    Scheduled,
    Available,
    Running,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ObservedJob {
    pub job_id: i64,
    pub phase: JobPhase,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Enqueued {
    Inserted { job_id: i64 },
    Coalesced,
}

pub struct PendingJob<'a, T> {
    pub queue: &'a str,
    pub payload: &'a T,
    pub priority: i16,
    pub max_attempts: i16,
    pub operation_id: Uuid,
    pub coalesce: bool,
}

pub async fn enqueue<T: JobArgs>(
    conn: &mut PgConnection,
    job: PendingJob<'_, T>,
) -> Result<Enqueued, JobsError> {
    let args = serde_json::to_value(job.payload).map_err(JobsError::Serialize)?;
    let dedup_key = job.coalesce.then(|| job.operation_id.to_string());

    let id: Option<i64> = sqlx::query_scalar(
        "INSERT INTO jobs (queue, kind, args, dedup_key, priority, max_attempts) \
         VALUES ($1, $2, $3, $4, $5, $6) \
         ON CONFLICT (queue, kind, dedup_key) \
         WHERE dedup_key IS NOT NULL AND status IN ('pending', 'running') \
         DO NOTHING \
         RETURNING id",
    )
    .bind(job.queue)
    .bind(T::kind())
    .bind(args)
    .bind(dedup_key)
    .bind(job.priority)
    .bind(job.max_attempts)
    .fetch_optional(&mut *conn)
    .await
    .map_err(JobsError::Query)?;

    match id {
        Some(job_id) => {
            let _ = sqlx::query("SELECT pg_notify($1, $2)")
                .bind(NOTIFY_CHANNEL)
                .bind(job.queue)
                .execute(&mut *conn)
                .await;
            Ok(Enqueued::Inserted { job_id })
        }
        None => Ok(Enqueued::Coalesced),
    }
}

pub async fn enqueue_coalesced<T: JobArgs>(
    pool: &PgPool,
    job: PendingJob<'_, T>,
) -> Result<Enqueued, JobsError> {
    let mut conn = pool.acquire().await.map_err(JobsError::Query)?;
    enqueue(&mut conn, job).await
}

pub async fn phase(
    pool: &PgPool,
    queue: &str,
    kind: &str,
    operation_id: Uuid,
) -> Result<Option<ObservedJob>, JobsError> {
    let op = operation_id.to_string();
    let row = sqlx::query_as::<_, (i64, String, bool)>(
        "SELECT id, status, run_at > now() \
         FROM jobs \
         WHERE queue = $1 AND kind = $2 \
           AND (dedup_key = $3 OR args->>'operation_id' = $3) \
           AND status IN ('pending', 'running') \
         ORDER BY id DESC LIMIT 1",
    )
    .bind(queue)
    .bind(kind)
    .bind(op)
    .fetch_optional(pool)
    .await
    .map_err(JobsError::Query)?;

    Ok(row.and_then(|(job_id, status, future)| {
        let phase = match (status.as_str(), future) {
            ("running", _) => JobPhase::Running,
            ("pending", true) => JobPhase::Scheduled,
            ("pending", false) => JobPhase::Available,
            _ => return None,
        };
        Some(ObservedJob { job_id, phase })
    }))
}

#[derive(Clone, Copy, Debug)]
pub struct RetryPolicy {
    base_delay: Duration,
    max_delay: Duration,
}

impl RetryPolicy {
    pub fn new(base_delay: Duration, max_delay: Duration) -> Self {
        Self {
            base_delay,
            max_delay,
        }
    }

    pub fn delay(self, attempt: i16) -> Duration {
        let exponent = i32::from(attempt.max(0));
        let base = self.base_delay.as_secs_f64() * 2_f64.powi(exponent);
        let jitter = (Uuid::now_v7().as_u128() as u64 % 1_000_001) as f64 / 1_000_000.0;
        Duration::from_secs_f64((base * (1.0 + jitter * 0.25)).min(self.max_delay.as_secs_f64()))
    }
}

impl Default for RetryPolicy {
    fn default() -> Self {
        Self::new(Duration::from_secs(1), Duration::from_secs(24 * 60 * 60))
    }
}

#[derive(Debug, Clone)]
pub struct JobRow {
    pub id: i64,
    pub queue: String,
    pub kind: String,
    pub args: serde_json::Value,
    pub attempt: i16,
    pub max_attempts: i16,
    pub created_at: DateTime<Utc>,
}

#[derive(Debug)]
pub enum JobOutcome {
    Completed,
    Snooze(Duration),
    Cancel(String),
    Retry(String),
    Terminal(String),
}

pub struct JobContext {
    pub job: JobRow,
    state: Arc<HashMap<TypeId, Arc<dyn Any + Send + Sync>>>,
}

impl JobContext {
    pub fn extract<T: Clone + Send + Sync + 'static>(&self) -> Option<T> {
        self.state
            .get(&TypeId::of::<T>())
            .and_then(|v| v.downcast_ref::<T>())
            .cloned()
    }
}

#[async_trait::async_trait]
pub trait JobHandler: Send + Sync + 'static {
    fn kind(&self) -> &'static str;
    async fn perform(&self, ctx: &JobContext) -> JobOutcome;
}

#[derive(Debug, Clone)]
pub struct QueueSpec {
    pub name: String,
    pub max_workers: usize,
    pub lease_duration: Duration,
    pub poll_interval: Duration,
}

#[derive(Debug, Clone)]
pub enum PeriodicCadence {
    EverySeconds(u64),
    DailyUtc { hour: u32, minute: u32 },
}

#[derive(Debug, Clone)]
pub struct PeriodicTask {
    pub name: &'static str,
    pub queue: &'static str,
    pub kind: &'static str,
    pub args: serde_json::Value,
    pub priority: i16,
    pub max_attempts: i16,
    pub cadence: PeriodicCadence,
}

impl PeriodicTask {
    pub fn slot_key(&self, now: DateTime<Utc>) -> Option<String> {
        match self.cadence {
            PeriodicCadence::EverySeconds(secs) => {
                let secs = secs.max(1) as i64;
                let slot = now.timestamp().div_euclid(secs);
                Some(format!("cron:{}:{slot}", self.name))
            }
            PeriodicCadence::DailyUtc { hour, minute } => {
                let target_secs = hour * 3600 + minute * 60;
                let now_secs = now.hour() * 3600 + now.minute() * 60 + now.second();
                if now_secs >= target_secs && now_secs < target_secs + 300 {
                    Some(format!("cron:{}:{}", self.name, now.format("%Y-%m-%d")))
                } else {
                    None
                }
            }
        }
    }
}

pub struct RunnerBuilder {
    pool: PgPool,
    retry_policy: RetryPolicy,
    rescue_interval: Duration,
    state: HashMap<TypeId, Arc<dyn Any + Send + Sync>>,
    queues: Vec<QueueSpec>,
    handlers: HashMap<&'static str, Arc<dyn JobHandler>>,
    periodic: Vec<PeriodicTask>,
}

impl RunnerBuilder {
    pub fn new(pool: PgPool) -> Self {
        Self {
            pool,
            retry_policy: RetryPolicy::default(),
            rescue_interval: Duration::from_secs(30),
            state: HashMap::new(),
            queues: Vec::new(),
            handlers: HashMap::new(),
            periodic: Vec::new(),
        }
    }

    pub fn retry_policy(mut self, policy: RetryPolicy) -> Self {
        self.retry_policy = policy;
        self
    }

    pub fn rescue_interval(mut self, interval: Duration) -> Self {
        self.rescue_interval = interval;
        self
    }

    pub fn state<T: Clone + Send + Sync + 'static>(mut self, value: T) -> Self {
        self.state.insert(TypeId::of::<T>(), Arc::new(value));
        self
    }

    pub fn queue(mut self, spec: QueueSpec) -> Self {
        self.queues.push(spec);
        self
    }

    pub fn handler<H: JobHandler>(mut self, handler: H) -> Self {
        self.handlers.insert(handler.kind(), Arc::new(handler));
        self
    }

    pub fn periodic(mut self, task: PeriodicTask) -> Self {
        self.periodic.push(task);
        self
    }

    pub fn start(self) -> JobRunner {
        let (shutdown_tx, shutdown_rx) = watch::channel(false);
        let (notify_tx, _) = tokio::sync::broadcast::channel::<String>(64);
        let shutting_down = Arc::new(AtomicBool::new(false));
        let alive = Arc::new(AtomicBool::new(true));
        let state = Arc::new(self.state);
        let handlers = Arc::new(self.handlers);
        let mut tasks = JoinSet::new();

        // Single Postgres LISTEN task waking queue workers immediately on enqueue.
        {
            let pool = self.pool.clone();
            let notify_tx = notify_tx.clone();
            let mut shutdown = shutdown_rx.clone();
            tasks.spawn(async move {
                loop {
                    if *shutdown.borrow() {
                        break;
                    }
                    let Ok(mut listener) = PgListener::connect_with(&pool).await else {
                        tokio::select! {
                            _ = tokio::time::sleep(Duration::from_secs(5)) => continue,
                            _ = shutdown.changed() => break,
                        }
                    };
                    if listener.listen(NOTIFY_CHANNEL).await.is_err() {
                        tokio::select! {
                            _ = tokio::time::sleep(Duration::from_secs(5)) => continue,
                            _ = shutdown.changed() => break,
                        }
                    }
                    loop {
                        tokio::select! {
                            msg = listener.recv() => match msg {
                                Ok(n) => { let _ = notify_tx.send(n.payload().to_owned()); }
                                Err(_) => break,
                            },
                            _ = shutdown.changed() => return,
                        }
                    }
                }
            });
        }

        // Stale lease rescue + periodic cron tick (zero writes when idle).
        {
            let pool = self.pool.clone();
            let rescue_interval = self.rescue_interval.max(Duration::from_secs(1));
            let periodic = self.periodic;
            let mut shutdown = shutdown_rx.clone();
            tasks.spawn(async move {
                let mut ticker = tokio::time::interval(rescue_interval);
                ticker.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Delay);
                loop {
                    tokio::select! {
                        _ = ticker.tick() => {
                            let _ = rescue_stale_leases(&pool).await;
                            enqueue_periodic(&pool, &periodic).await;
                        }
                        _ = shutdown.changed() => break,
                    }
                }
            });
        }

        // Per-queue worker loops.
        for spec in self.queues {
            let sem = Arc::new(tokio::sync::Semaphore::new(spec.max_workers.max(1)));
            let pool = self.pool.clone();
            let state = Arc::clone(&state);
            let handlers = Arc::clone(&handlers);
            let retry_policy = self.retry_policy;
            let mut notify_rx = notify_tx.subscribe();
            let mut shutdown = shutdown_rx.clone();
            tasks.spawn(async move {
                let mut in_flight = JoinSet::new();
                let lease_secs = spec.lease_duration.as_secs().clamp(1, i32::MAX as u64) as i32;
                loop {
                    if *shutdown.borrow() {
                        break;
                    }
                    let Ok(permit) = Arc::clone(&sem).acquire_owned().await else {
                        break;
                    };
                    if *shutdown.borrow() {
                        break;
                    }
                    match claim_next(&pool, &spec.name, lease_secs).await {
                        Ok(Some(job)) => {
                            let pool = pool.clone();
                            let state = Arc::clone(&state);
                            let handlers = Arc::clone(&handlers);
                            in_flight.spawn(async move {
                                execute_job(&pool, job, &state, &handlers, retry_policy).await;
                                drop(permit);
                            });
                            continue;
                        }
                        Ok(None) => drop(permit),
                        Err(error) => {
                            tracing::warn!(%error, queue = %spec.name, "job claim failed");
                            drop(permit);
                        }
                    }
                    let sleep = tokio::time::sleep(spec.poll_interval);
                    tokio::pin!(sleep);
                    loop {
                        tokio::select! {
                            _ = &mut sleep => break,
                            msg = notify_rx.recv() => match msg {
                                Ok(q) if q == spec.name => break,
                                Err(tokio::sync::broadcast::error::RecvError::Lagged(_)) => break,
                                _ => {}
                            },
                            _ = shutdown.changed() => break,
                        }
                    }
                }
                while in_flight.join_next().await.is_some() {}
            });
        }

        JobRunner {
            pool: self.pool,
            shutdown_tx,
            shutting_down,
            alive,
            tasks: tokio::sync::Mutex::new(tasks),
        }
    }
}

#[derive(Debug, Clone, Copy, serde::Serialize)]
pub struct RunnerHealth {
    pub healthy: bool,
    pub shutting_down: bool,
    pub postgres_connected: bool,
    pub alive: bool,
}

pub struct JobRunner {
    pool: PgPool,
    shutdown_tx: watch::Sender<bool>,
    shutting_down: Arc<AtomicBool>,
    alive: Arc<AtomicBool>,
    tasks: tokio::sync::Mutex<JoinSet<()>>,
}

impl JobRunner {
    pub async fn health(&self) -> RunnerHealth {
        let postgres_connected = sqlx::query("SELECT 1").execute(&self.pool).await.is_ok();
        let shutting_down = self.shutting_down.load(Ordering::Relaxed);
        let alive = self.alive.load(Ordering::Relaxed);
        RunnerHealth {
            healthy: postgres_connected && alive && !shutting_down,
            shutting_down,
            postgres_connected,
            alive,
        }
    }

    pub async fn shutdown(&self, drain_timeout: Duration) {
        self.shutting_down.store(true, Ordering::Relaxed);
        let _ = self.shutdown_tx.send(true);
        let mut tasks = self.tasks.lock().await;
        let _ = tokio::time::timeout(drain_timeout, async {
            while tasks.join_next().await.is_some() {}
        })
        .await;
        tasks.abort_all();
        self.alive.store(false, Ordering::Relaxed);
    }
}

async fn claim_next(
    pool: &PgPool,
    queue: &str,
    lease_secs: i32,
) -> Result<Option<JobRow>, sqlx::Error> {
    let row = sqlx::query_as::<
        _,
        (
            i64,
            String,
            String,
            serde_json::Value,
            i16,
            i16,
            DateTime<Utc>,
        ),
    >(
        "UPDATE jobs \
         SET status = 'running', \
             locked_at = now(), \
             lease_secs = $2, \
             attempts = attempts + 1 \
         WHERE id = ( \
             SELECT id FROM jobs \
             WHERE queue = $1 AND status = 'pending' AND run_at <= now() \
             ORDER BY priority ASC, run_at ASC, id ASC \
             FOR UPDATE SKIP LOCKED \
             LIMIT 1 \
         ) \
         RETURNING id, queue, kind, args, attempts, max_attempts, created_at",
    )
    .bind(queue)
    .bind(lease_secs)
    .fetch_optional(pool)
    .await?;

    Ok(row.map(
        |(id, queue, kind, args, attempt, max_attempts, created_at)| JobRow {
            id,
            queue,
            kind,
            args,
            attempt,
            max_attempts,
            created_at,
        },
    ))
}

async fn execute_job(
    pool: &PgPool,
    job: JobRow,
    state: &Arc<HashMap<TypeId, Arc<dyn Any + Send + Sync>>>,
    handlers: &Arc<HashMap<&'static str, Arc<dyn JobHandler>>>,
    retry_policy: RetryPolicy,
) {
    let job_id = job.id;
    let kind = job.kind.clone();
    let attempt = job.attempt;
    let max_attempts = job.max_attempts;

    let outcome = match handlers.get(kind.as_str()) {
        Some(handler) => {
            let ctx = JobContext {
                job,
                state: Arc::clone(state),
            };
            handler.perform(&ctx).await
        }
        None => JobOutcome::Terminal(format!("no handler registered for job kind `{kind}`")),
    };

    let result = match outcome {
        JobOutcome::Completed => {
            tracing::info!(job_id, %kind, attempt, "job completed");
            sqlx::query(
                "UPDATE jobs SET status = 'completed', locked_at = NULL, finished_at = now() WHERE id = $1",
            )
            .bind(job_id)
            .execute(pool)
            .await
        }
        JobOutcome::Snooze(delay) => {
            let secs = delay.as_secs_f64().max(0.1);
            sqlx::query(
                "UPDATE jobs \
                 SET status = 'pending', locked_at = NULL, \
                     attempts = GREATEST(attempts - 1, 0), \
                     run_at = now() + make_interval(secs => $2) \
                 WHERE id = $1",
            )
            .bind(job_id)
            .bind(secs)
            .execute(pool)
            .await
        }
        JobOutcome::Cancel(reason) => {
            tracing::info!(job_id, %kind, %reason, "job cancelled");
            sqlx::query(
                "UPDATE jobs SET status = 'cancelled', locked_at = NULL, last_error = $2, finished_at = now() WHERE id = $1",
            )
            .bind(job_id)
            .bind(reason)
            .execute(pool)
            .await
        }
        JobOutcome::Retry(err) if attempt < max_attempts => {
            let secs = retry_policy.delay(attempt).as_secs_f64();
            tracing::warn!(job_id, %kind, attempt, max_attempts, retry_in_s = secs, error = %err, "job retrying");
            sqlx::query(
                "UPDATE jobs \
                 SET status = 'pending', locked_at = NULL, last_error = $2, \
                     run_at = now() + make_interval(secs => $3) \
                 WHERE id = $1",
            )
            .bind(job_id)
            .bind(err)
            .bind(secs)
            .execute(pool)
            .await
        }
        JobOutcome::Retry(err) | JobOutcome::Terminal(err) => {
            tracing::error!(job_id, %kind, attempt, error = %err, "job failed");
            sqlx::query(
                "UPDATE jobs SET status = 'failed', locked_at = NULL, last_error = $2, finished_at = now() WHERE id = $1",
            )
            .bind(job_id)
            .bind(err)
            .execute(pool)
            .await
        }
    };

    if let Err(error) = result {
        tracing::error!(job_id, %kind, %error, "failed to record job outcome");
    }
}

async fn rescue_stale_leases(pool: &PgPool) -> Result<(), sqlx::Error> {
    sqlx::query(
        "UPDATE jobs \
         SET status = 'pending', locked_at = NULL, run_at = now() \
         WHERE status = 'running' \
           AND locked_at < now() - make_interval(secs => lease_secs)",
    )
    .execute(pool)
    .await?;
    Ok(())
}

async fn enqueue_periodic(pool: &PgPool, periodic: &[PeriodicTask]) {
    let now = Utc::now();
    for task in periodic {
        let Some(dedup_key) = task.slot_key(now) else {
            continue;
        };
        let inserted: Result<Option<i64>, _> = sqlx::query_scalar(
            "INSERT INTO jobs (queue, kind, args, dedup_key, priority, max_attempts) \
             VALUES ($1, $2, $3, $4, $5, $6) \
             ON CONFLICT (queue, kind, dedup_key) \
             WHERE dedup_key LIKE 'cron:%' \
             DO NOTHING \
             RETURNING id",
        )
        .bind(task.queue)
        .bind(task.kind)
        .bind(&task.args)
        .bind(dedup_key)
        .bind(task.priority)
        .bind(task.max_attempts)
        .fetch_optional(pool)
        .await;

        if let Ok(Some(job_id)) = inserted {
            let _ = sqlx::query("SELECT pg_notify($1, $2)")
                .bind(NOTIFY_CHANNEL)
                .bind(task.queue)
                .execute(pool)
                .await;
            tracing::info!(
                job_id,
                name = task.name,
                kind = task.kind,
                "enqueued periodic job"
            );
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn default_policy_matches_exponential_backoff_envelope() {
        let policy = RetryPolicy::default();
        for attempt in 1..=15 {
            let delay = policy.delay(attempt);
            let base = Duration::from_secs(2_u64.pow(attempt as u32));
            assert!(delay >= base);
            assert!(delay <= base.mul_f64(1.25));
        }
        assert!(policy.delay(16) <= Duration::from_secs(24 * 60 * 60));
    }

    #[test]
    fn periodic_slot_keys_are_stable_within_window() {
        let task = PeriodicTask {
            name: "due",
            queue: "q",
            kind: "k",
            args: serde_json::json!({}),
            priority: 3,
            max_attempts: 3,
            cadence: PeriodicCadence::EverySeconds(300),
        };
        let t1 = DateTime::from_timestamp(1_700_000_100, 0).unwrap();
        let t2 = DateTime::from_timestamp(1_700_000_150, 0).unwrap();
        assert_eq!(task.slot_key(t1), task.slot_key(t2));
    }
}
