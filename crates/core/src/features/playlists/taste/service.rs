use std::sync::Arc;

use chrono::{DateTime, Utc};
use serde::Deserialize;
use sqlx::PgPool;
use uuid::Uuid;

use crate::features::listens::{
    ListenExtent, ListenOrigin, ListenOutcome, ListenStore, ListenSubmission,
};
use crate::features::music_library::domain::TrackId;
use crate::integrations::llm::client::LlmChatClient;
use crate::platform::clock::Clock;

use super::clusters::{TasteCluster, synthesize_clusters};
use super::domain::{HistoryImportSummary, TasteError, UserTasteProfile};
use super::scoring::compute_profile;
use super::store::PostgresTasteStore;

pub struct TasteProfileService {
    store: Arc<PostgresTasteStore>,
    listens: Arc<dyn ListenStore>,
    clock: Clock,
    llm: Option<Arc<dyn LlmChatClient>>,
}

impl TasteProfileService {
    pub fn new(
        store: Arc<PostgresTasteStore>,
        listens: Arc<dyn ListenStore>,
        clock: Clock,
    ) -> Self {
        Self {
            store,
            listens,
            clock,
            llm: None,
        }
    }

    pub fn from_pool(pool: PgPool, clock: Clock) -> Self {
        let store = Arc::new(PostgresTasteStore::new(pool.clone()));
        let listens = Arc::new(crate::features::listens::PostgresListenStore::new(pool))
            as Arc<dyn ListenStore>;
        Self {
            store,
            listens,
            clock,
            llm: None,
        }
    }

    pub fn with_llm(mut self, llm: Arc<dyn LlmChatClient>) -> Self {
        self.llm = Some(llm);
        self
    }

    pub async fn resolve_user_id(&self, user: &str) -> Result<Uuid, TasteError> {
        self.store.resolve_user_id(user).await
    }

    pub async fn recompute_for_user(&self, user_id: Uuid) -> Result<UserTasteProfile, TasteError> {
        let now = self.clock.now();
        let signals = self.store.load_signals(user_id, now).await?;
        let mut profile = compute_profile(&signals);
        let clusters_empty = !profile
            .clusters_json
            .as_array()
            .is_some_and(|items| !items.is_empty());
        if clusters_empty {
            let track_genres = signals
                .tracks
                .iter()
                .map(|(&id, meta)| (id, meta.genres.clone()))
                .collect();
            let clusters = synthesize_clusters(&profile, &track_genres, self.llm.as_deref()).await;
            if !clusters.is_empty() {
                profile.clusters_json = serde_json::to_value(&clusters)
                    .map_err(|error| TasteError::Store(error.to_string()))?;
            }
        }
        self.store.save_profile(&profile).await?;
        Ok(profile)
    }

    /// Unconditionally recomputes and persists weekly artist/vibe clusters in
    /// `user_taste_profiles.clusters_json`.
    pub async fn recompute_clusters_for_user(
        &self,
        user_id: Uuid,
    ) -> Result<Vec<TasteCluster>, TasteError> {
        let now = self.clock.now();
        let signals = self.store.load_signals(user_id, now).await?;
        let mut profile = compute_profile(&signals);
        let track_genres = signals
            .tracks
            .iter()
            .map(|(&id, meta)| (id, meta.genres.clone()))
            .collect();
        let clusters = synthesize_clusters(&profile, &track_genres, self.llm.as_deref()).await;
        profile.clusters_json = serde_json::to_value(&clusters)
            .map_err(|error| TasteError::Store(error.to_string()))?;
        self.store.save_profile(&profile).await?;
        Ok(clusters)
    }

    pub async fn recompute_all(&self) -> Result<Vec<UserTasteProfile>, TasteError> {
        let user_ids = self.store.list_user_ids().await?;
        let mut profiles = Vec::with_capacity(user_ids.len());
        for user_id in user_ids {
            profiles.push(self.recompute_for_user(user_id).await?);
        }
        Ok(profiles)
    }

    pub async fn get_profile(&self, user_id: Uuid) -> Result<Option<UserTasteProfile>, TasteError> {
        self.store.get_profile(user_id).await
    }

    pub async fn import_history(
        &self,
        user_id: Uuid,
        json_bytes: &[u8],
    ) -> Result<HistoryImportSummary, TasteError> {
        let entries = parse_history_import(json_bytes)?;
        let mut imported = 0_u32;
        let mut duplicates = 0_u32;
        let mut unmatched = 0_u32;

        for entry in entries {
            let track_id = match entry.target {
                ImportTrackTarget::TrackId(id) => {
                    if self.store.track_exists(id).await? {
                        Some(TrackId::from_uuid(id))
                    } else {
                        None
                    }
                }
                ImportTrackTarget::TitleArtist { title, artist } => {
                    self.store
                        .find_track_by_title_artist(&title, &artist)
                        .await?
                }
            };

            let Some(track_id) = track_id else {
                unmatched += 1;
                continue;
            };

            let extent = entry
                .qualified
                .filter(|q| !*q)
                .map(|_| ListenExtent::new(0, 0, false));

            let submission = ListenSubmission::new(
                user_id,
                ListenOrigin::Native,
                track_id,
                entry.listened_at,
                None,
                extent,
            );

            match self.listens.submit_listen(&submission).await {
                Ok(ListenOutcome::Recorded) => imported += 1,
                Ok(ListenOutcome::Duplicate) => duplicates += 1,
                Err(error) => return Err(TasteError::Store(error.to_string())),
            }
        }

        Ok(HistoryImportSummary {
            imported,
            duplicates,
            unmatched,
        })
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum ImportTrackTarget {
    TrackId(Uuid),
    TitleArtist { title: String, artist: String },
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct ParsedHistoryEntry {
    pub target: ImportTrackTarget,
    pub listened_at: DateTime<Utc>,
    pub qualified: Option<bool>,
}

#[derive(Deserialize)]
#[serde(untagged)]
enum ImportEnvelope {
    Array(Vec<RawHistoryEntry>),
    Listens { listens: Vec<RawHistoryEntry> },
    Items { items: Vec<RawHistoryEntry> },
}

#[derive(Deserialize)]
struct RawHistoryEntry {
    track_id: Option<Uuid>,
    #[serde(alias = "track_name")]
    title: Option<String>,
    #[serde(alias = "artist_name")]
    artist: Option<String>,
    #[serde(alias = "played_at", alias = "timestamp")]
    listened_at: RawTimestamp,
    qualified: Option<bool>,
}

#[derive(Deserialize)]
#[serde(untagged)]
enum RawTimestamp {
    Iso(String),
    Epoch(i64),
}

pub(crate) fn parse_history_import(
    json_bytes: &[u8],
) -> Result<Vec<ParsedHistoryEntry>, TasteError> {
    let envelope: ImportEnvelope = serde_json::from_slice(json_bytes)
        .map_err(|error| TasteError::InvalidImportPayload(error.to_string()))?;

    let raw_entries = match envelope {
        ImportEnvelope::Array(items)
        | ImportEnvelope::Listens { listens: items }
        | ImportEnvelope::Items { items } => items,
    };

    let mut parsed = Vec::with_capacity(raw_entries.len());
    for (index, item) in raw_entries.into_iter().enumerate() {
        let listened_at = match item.listened_at {
            RawTimestamp::Iso(raw) => DateTime::parse_from_rfc3339(&raw)
                .map(|dt| dt.with_timezone(&Utc))
                .map_err(|error| {
                    TasteError::InvalidImportPayload(format!(
                        "entry {index} has invalid timestamp `{raw}`: {error}"
                    ))
                })?,
            RawTimestamp::Epoch(val) => {
                let dt = if val.abs() >= 10_000_000_000 {
                    DateTime::from_timestamp_millis(val)
                } else {
                    DateTime::from_timestamp(val, 0)
                };
                dt.ok_or_else(|| {
                    TasteError::InvalidImportPayload(format!(
                        "entry {index} has out-of-range epoch timestamp {val}"
                    ))
                })?
            }
        };

        let target = if let Some(id) = item.track_id {
            ImportTrackTarget::TrackId(id)
        } else {
            let title = item
                .title
                .map(|s| s.trim().to_owned())
                .filter(|s| !s.is_empty())
                .ok_or_else(|| {
                    TasteError::InvalidImportPayload(format!(
                        "entry {index} requires `track_id` or non-empty `title` + `artist`"
                    ))
                })?;
            let artist = item
                .artist
                .map(|s| s.trim().to_owned())
                .filter(|s| !s.is_empty())
                .ok_or_else(|| {
                    TasteError::InvalidImportPayload(format!(
                        "entry {index} requires `track_id` or non-empty `title` + `artist`"
                    ))
                })?;
            ImportTrackTarget::TitleArtist { title, artist }
        };

        parsed.push(ParsedHistoryEntry {
            target,
            listened_at,
            qualified: item.qualified,
        });
    }

    Ok(parsed)
}
