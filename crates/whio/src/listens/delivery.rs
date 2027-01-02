//! Listen delivery ledger & worker execution directly over PostgreSQL.

use std::{sync::Arc, time::Duration};

use async_trait::async_trait;
use chrono::{DateTime, Utc};
use serde::{Serialize, Serializer};
use sqlx::{PgConnection, PgPool};
use uuid::Uuid;

use crate::library::domain::{Album, ArtistCredit, Track, TrackId};
use crate::library::storage::contracts::{LibraryRead, TrackRepositoryError};
use crate::library::storage::postgres::{PostgresTrackRepository, decode::repository_error};
use crate::listens::destinations::{DestinationError, DestinationService};
use crate::listens::jobs::{
    LISTEN_DELIVERY_MAX_ATTEMPTS, LISTEN_DELIVERY_PRIORITY, LISTEN_DELIVERY_QUEUE,
    ListeningDeliveryV1,
};
use crate::platform::jobs::{JobsError, PendingJob, enqueue};

use super::ListenSubmission;

pub const LISTEN_MINIMUM_TS: i64 = 1_033_430_400;
pub const PROVIDER_IDEMPOTENCE: &str = "timestamp_only";
pub const SUBMISSION_CLIENT: &str = concat!("whio/", env!("CARGO_PKG_VERSION"));
pub const RATE_LIMIT_RETRY_AFTER: Duration = Duration::from_secs(60);
pub const SNOOZE_DEADLINE: Duration = Duration::from_secs(3_600);

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ListenIdentity {
    pub user_id: Uuid,
    pub origin: String,
    pub track_id: Uuid,
    pub listen_at: DateTime<Utc>,
    pub session_key: String,
}

impl ListenIdentity {
    pub fn from_submission(s: &ListenSubmission) -> Self {
        Self {
            user_id: s.principal(),
            origin: s.origin().as_str().to_owned(),
            track_id: *s.track_id().as_uuid(),
            listen_at: s.listen_at(),
            session_key: s
                .session_id()
                .map(|id| id.as_str().to_owned())
                .unwrap_or_default(),
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum DeliveryState {
    Pending,
    Delivered,
    Ignored,
    Rejected,
    Exhausted,
}

impl DeliveryState {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Pending => "pending",
            Self::Delivered => "delivered",
            Self::Ignored => "ignored",
            Self::Rejected => "rejected",
            Self::Exhausted => "exhausted",
        }
    }
    pub fn parse(value: &str) -> Option<Self> {
        match value {
            "pending" => Some(Self::Pending),
            "delivered" => Some(Self::Delivered),
            "ignored" => Some(Self::Ignored),
            "rejected" => Some(Self::Rejected),
            "exhausted" => Some(Self::Exhausted),
            _ => None,
        }
    }
    pub fn is_terminal(self) -> bool {
        !matches!(self, Self::Pending)
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DeliveryOutcome {
    Delivered,
    Ignored,
    Retryable,
    Rejected,
    AlreadyTerminal,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct DeliveryStatus {
    pub destination_id: Uuid,
    pub provider_id: String,
    pub state: DeliveryState,
    pub attempts: i32,
    pub provider_idempotence: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub last_error: Option<String>,
    #[serde(serialize_with = "timestamp")]
    pub updated_at: DateTime<Utc>,
}

#[derive(Debug, thiserror::Error)]
pub enum DeliveryError {
    #[error("the listen destination is disabled")]
    Disabled,
    #[error("listen delivery is not configured")]
    Unavailable,
    #[error("the accepted listen cannot be delivered as stored")]
    InvalidData,
    #[error("the destination credential is not configured")]
    CredentialMissing,
    #[error("the destination rejected the credential")]
    CredentialRejected,
    #[error("the listen provider is unavailable")]
    ProviderUnavailable,
    #[error("the listen provider rate limited the submission")]
    RateLimited { retry_after: Option<Duration> },
    #[error("listen delivery storage failed")]
    Repository(#[source] TrackRepositoryError),
}

impl From<JobsError> for DeliveryError {
    fn from(_: JobsError) -> Self {
        Self::Unavailable
    }
}

fn map_dest_err(err: DestinationError) -> DeliveryError {
    match err {
        DestinationError::Disabled => DeliveryError::Unavailable,
        DestinationError::Unavailable => DeliveryError::ProviderUnavailable,
        DestinationError::InvalidCredential => DeliveryError::CredentialRejected,
        DestinationError::Repository(_)
        | DestinationError::NotFound
        | DestinationError::AlreadyConnected
        | DestinationError::Unsupported => DeliveryError::Disabled,
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct ScrobbleListen {
    pub listened_at: i64,
    pub artist_name: String,
    pub track_name: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub recording_mbid: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub release_mbid: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub release_name: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub duration_ms: Option<u64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub client: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum SubmissionOutcome {
    Accepted,
    Filtered { message: String },
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum SubmissionError {
    CredentialRejected,
    Rejected { message: String },
    RateLimited { retry_after: Option<Duration> },
    Unavailable,
}

#[async_trait]
pub trait ListenSender: Send + Sync {
    async fn submit(
        &self,
        credential: &str,
        listen: &ScrobbleListen,
    ) -> Result<SubmissionOutcome, SubmissionError>;
}

#[derive(sqlx::FromRow)]
struct DeliveryRow {
    id: Uuid,
    user_id: Uuid,
    track_id: Uuid,
    listen_at: DateTime<Utc>,
    destination_id: Uuid,
    provider_id: String,
    state: String,
    attempts: i32,
    created_at: DateTime<Utc>,
}

pub struct DeliveryService {
    pool: PgPool,
    library: Arc<PostgresTrackRepository>,
    sender: Arc<dyn ListenSender>,
    destinations: Arc<DestinationService>,
}

impl DeliveryService {
    pub fn new(
        pool: PgPool,
        sender: Arc<dyn ListenSender>,
        destinations: Arc<DestinationService>,
    ) -> Self {
        let library = Arc::new(PostgresTrackRepository::new(pool.clone()));
        Self {
            pool,
            library,
            sender,
            destinations,
        }
    }

    pub async fn enabled_destinations(
        &self,
        user_id: Uuid,
    ) -> Result<Vec<(Uuid, String)>, DeliveryError> {
        self.destinations
            .enabled_destinations(user_id)
            .await
            .map_err(map_dest_err)
    }

    pub async fn record_accepted(
        &self,
        tx: &mut PgConnection,
        listen: &ListenIdentity,
        destinations: &[(Uuid, String)],
    ) -> Result<usize, DeliveryError> {
        let now = Utc::now();
        for (dest_id, provider_id) in destinations {
            let id = Uuid::now_v7();
            sqlx::query(
                "INSERT INTO listen_deliveries \
                 (id, user_id, origin, track_id, listen_at, session_key, destination_id, provider_id, \
                  state, attempts, provider_idempotence, created_at, updated_at) \
                 VALUES ($1, $2, $3, $4, $5, $6, $7, $8, 'pending', 0, $9, $10, $10)",
            )
            .bind(id)
            .bind(listen.user_id)
            .bind(&listen.origin)
            .bind(listen.track_id)
            .bind(listen.listen_at)
            .bind(&listen.session_key)
            .bind(dest_id)
            .bind(provider_id)
            .bind(PROVIDER_IDEMPOTENCE)
            .bind(now)
            .execute(&mut *tx)
            .await
            .map_err(|e| DeliveryError::Repository(repository_error(e)))?;

            let payload = ListeningDeliveryV1::for_delivery(listen, *dest_id, id);
            enqueue(
                &mut *tx,
                PendingJob {
                    queue: LISTEN_DELIVERY_QUEUE,
                    payload: &payload,
                    priority: LISTEN_DELIVERY_PRIORITY,
                    max_attempts: LISTEN_DELIVERY_MAX_ATTEMPTS,
                    operation_id: payload.operation_id,
                    coalesce: false,
                },
            )
            .await?;
        }
        Ok(destinations.len())
    }

    pub async fn deliver(&self, delivery_id: Uuid) -> Result<DeliveryOutcome, DeliveryError> {
        let row = sqlx::query_as::<_, DeliveryRow>(
            "SELECT id, user_id, track_id, listen_at, destination_id, provider_id, state, attempts, created_at \
             FROM listen_deliveries WHERE id = $1",
        )
        .bind(delivery_id)
        .fetch_optional(&self.pool)
        .await
        .map_err(|e| DeliveryError::Repository(repository_error(e)))?
        .ok_or(DeliveryError::InvalidData)?;

        let state = DeliveryState::parse(&row.state).ok_or(DeliveryError::InvalidData)?;
        if state.is_terminal() {
            return Ok(DeliveryOutcome::AlreadyTerminal);
        }

        let track_id = TrackId::from_uuid(row.track_id);
        let Some(track) = self
            .library
            .find_track(&track_id)
            .await
            .map_err(DeliveryError::Repository)?
        else {
            return self
                .reject(
                    &row,
                    state,
                    "track_missing",
                    "the listened track no longer exists",
                )
                .await;
        };
        let album = self
            .library
            .find_album_for_track(&track_id)
            .await
            .map_err(DeliveryError::Repository)?;
        let listened_at = row.listen_at.timestamp();
        if listened_at < LISTEN_MINIMUM_TS {
            return self
                .reject(
                    &row,
                    state,
                    "before_provider_minimum",
                    "the accepted listen predates the provider minimum timestamp",
                )
                .await;
        }
        let listen = build_scrobble(&track, album.as_ref(), listened_at)?;

        let credential = match self
            .destinations
            .enabled_credential(row.user_id, &row.provider_id)
            .await
            .map_err(map_dest_err)
        {
            Ok(Some(c)) if c.destination_id == row.destination_id => c,
            Ok(_) => return Err(DeliveryError::Disabled),
            Err(DeliveryError::Disabled) => return Err(DeliveryError::CredentialMissing),
            Err(e) => return Err(e),
        };

        match self.sender.submit(&credential.token, &listen).await {
            Ok(SubmissionOutcome::Accepted) => {
                let changed = self
                    .transition(
                        row.id,
                        state,
                        DeliveryState::Delivered,
                        row.attempts + 1,
                        None,
                    )
                    .await?;
                Ok(if changed {
                    DeliveryOutcome::Delivered
                } else {
                    DeliveryOutcome::AlreadyTerminal
                })
            }
            Ok(SubmissionOutcome::Filtered { message }) => {
                let changed = self
                    .transition(
                        row.id,
                        state,
                        DeliveryState::Ignored,
                        row.attempts + 1,
                        Some(("filtered", &message)),
                    )
                    .await?;
                Ok(if changed {
                    DeliveryOutcome::Ignored
                } else {
                    DeliveryOutcome::AlreadyTerminal
                })
            }
            Err(SubmissionError::CredentialRejected) => {
                self.transition(
                    row.id,
                    state,
                    DeliveryState::Rejected,
                    row.attempts + 1,
                    Some((
                        "credential_rejected",
                        "the destination rejected the stored credential",
                    )),
                )
                .await?;
                Err(DeliveryError::CredentialRejected)
            }
            Err(SubmissionError::Rejected { message }) => {
                self.transition(
                    row.id,
                    state,
                    DeliveryState::Rejected,
                    row.attempts + 1,
                    Some(("request_rejected", &message)),
                )
                .await?;
                Err(DeliveryError::InvalidData)
            }
            Err(SubmissionError::RateLimited { retry_after }) => {
                let delay = retry_after.unwrap_or(RATE_LIMIT_RETRY_AFTER);
                let deadline = chrono::Duration::from_std(SNOOZE_DEADLINE)
                    .map_err(|_| DeliveryError::InvalidData)?;
                if Utc::now().signed_duration_since(row.created_at) >= deadline {
                    self.transition(
                        row.id,
                        state,
                        DeliveryState::Exhausted,
                        row.attempts,
                        Some((
                            "rate_limited_deadline",
                            "the provider rate limit outlived the delivery deadline",
                        )),
                    )
                    .await?;
                    return Ok(DeliveryOutcome::Rejected);
                }
                let msg = format!(
                    "the provider rate limited the submission for {}s",
                    delay.as_secs()
                );
                self.transition(
                    row.id,
                    state,
                    DeliveryState::Pending,
                    row.attempts,
                    Some(("rate_limited", &msg)),
                )
                .await?;
                Err(DeliveryError::RateLimited {
                    retry_after: Some(delay),
                })
            }
            Err(SubmissionError::Unavailable) => {
                let attempts = row.attempts + 1;
                let next_state = if attempts >= i32::from(LISTEN_DELIVERY_MAX_ATTEMPTS) {
                    DeliveryState::Exhausted
                } else {
                    DeliveryState::Pending
                };
                self.transition(
                    row.id,
                    state,
                    next_state,
                    attempts,
                    Some(("provider_unavailable", "the listen provider did not answer")),
                )
                .await?;
                Ok(if next_state == DeliveryState::Exhausted {
                    DeliveryOutcome::Rejected
                } else {
                    DeliveryOutcome::Retryable
                })
            }
        }
    }

    pub async fn status(
        &self,
        user_id: Uuid,
        state: Option<DeliveryState>,
        limit: u32,
    ) -> Result<Vec<DeliveryStatus>, DeliveryError> {
        let rows = sqlx::query_as::<
            _,
            (Uuid, String, String, i32, String, Option<String>, DateTime<Utc>),
        >(
            "SELECT destination_id, provider_id, state, attempts, provider_idempotence, last_error, updated_at \
             FROM listen_deliveries \
             WHERE user_id = $1 AND ($2::TEXT IS NULL OR state = $2) \
             ORDER BY updated_at DESC, id DESC LIMIT $3",
        )
        .bind(user_id)
        .bind(state.map(DeliveryState::as_str))
        .bind(i64::from(limit))
        .fetch_all(&self.pool)
        .await
        .map_err(|e| DeliveryError::Repository(repository_error(e)))?;

        rows.into_iter()
            .map(
                |(destination_id, provider_id, st, attempts, idemp, last_error, updated_at)| {
                    Ok(DeliveryStatus {
                        destination_id,
                        provider_id,
                        state: DeliveryState::parse(&st).ok_or(DeliveryError::InvalidData)?,
                        attempts,
                        provider_idempotence: idemp,
                        last_error,
                        updated_at,
                    })
                },
            )
            .collect()
    }

    async fn reject(
        &self,
        row: &DeliveryRow,
        state: DeliveryState,
        class: &'static str,
        msg: &'static str,
    ) -> Result<DeliveryOutcome, DeliveryError> {
        self.transition(
            row.id,
            state,
            DeliveryState::Rejected,
            row.attempts,
            Some((class, msg)),
        )
        .await?;
        Ok(DeliveryOutcome::Rejected)
    }

    async fn transition(
        &self,
        id: Uuid,
        from: DeliveryState,
        to: DeliveryState,
        attempts: i32,
        failure: Option<(&str, &str)>,
    ) -> Result<bool, DeliveryError> {
        let rows = sqlx::query(
            "UPDATE listen_deliveries \
             SET state = $3, attempts = $4, last_error_class = $5, last_error = $6, \
                 updated_at = CURRENT_TIMESTAMP \
             WHERE id = $1 AND state = $2",
        )
        .bind(id)
        .bind(from.as_str())
        .bind(to.as_str())
        .bind(attempts)
        .bind(failure.map(|(c, _)| c))
        .bind(failure.map(|(_, m)| m))
        .execute(&self.pool)
        .await
        .map_err(|e| DeliveryError::Repository(repository_error(e)))?
        .rows_affected();
        Ok(rows == 1)
    }
}

fn build_scrobble(
    track: &Track,
    album: Option<&Album>,
    listened_at: i64,
) -> Result<ScrobbleListen, DeliveryError> {
    let artist_name = track
        .artists()
        .iter()
        .map(ArtistCredit::name)
        .collect::<Vec<_>>()
        .join(", ");
    if artist_name.is_empty() || track.title().is_empty() {
        return Err(DeliveryError::InvalidData);
    }
    Ok(ScrobbleListen {
        listened_at,
        artist_name,
        track_name: track.title().to_owned(),
        recording_mbid: track
            .musicbrainz_recording_id()
            .filter(|s| !s.is_empty())
            .map(str::to_owned),
        release_mbid: album
            .and_then(Album::musicbrainz_release_id)
            .filter(|s| !s.is_empty())
            .map(str::to_owned),
        release_name: album
            .map(Album::title)
            .filter(|s| !s.is_empty())
            .map(str::to_owned),
        duration_ms: track.duration_ms().filter(|d| *d > 0),
        client: Some(SUBMISSION_CLIENT.to_owned()),
    })
}

fn timestamp<S: Serializer>(value: &DateTime<Utc>, s: S) -> Result<S::Ok, S::Error> {
    s.serialize_str(&value.to_rfc3339())
}
