//! In-place managed playlist refresh helper preserving `PlaylistId` while
//! supporting dynamic *Daylist* titles/descriptions and respecting flat vs.
//! grouped (`Made for You/`) naming.

use chrono::{DateTime, Utc};
use serde_json::json;
use sqlx::PgPool;
use thiserror::Error;
use uuid::Uuid;

use crate::auth::users::domain::Principal;
use crate::library::domain::{PlaylistId, TrackId};
use crate::platform::{clock::Clock, jobs::Enqueued};
use crate::playlists::{CommentPatch, Playlist};
use crate::playlists::{
    jobs::{
        enqueue_generate_prompt, enqueue_generate_prompt_in_tx, enqueue_personalized_refresh,
        enqueue_refresh, enqueue_refresh_in_tx,
    },
    managed::{
        ManagedPlaylist, ManagedPlaylistError, ManagedPlaylistKind, ManagedPlaylistRefresh,
        ManagedPlaylistService, ManagedTags, NamingGroup, RefreshCadence, RefreshError,
        RefreshRunStatus, RefreshStrategy,
        mix_spec::{
            MAX_MIX_LIST_ITEMS, MAX_MIX_PROMPT_CHARS, MAX_MIX_TRACKS, MIN_MIX_TRACKS, MixSpec,
        },
        preferences::{UpdateCurationPreferences, UserCurationPreferences},
        refresh::is_editorial,
        source_spec::{EditorialOrigin, EditorialSourceSpec},
    },
};

const MAX_TITLE_CHARS: usize = 500;
pub const MAX_PROMPT_CHARS: usize = 500;
pub const MIN_PROMPT_CADENCE_SECONDS: u64 = 3_600;
pub const MAX_PROMPT_CADENCE_SECONDS: u64 = 30 * 24 * 3_600;
pub const DEFAULT_PROMPT_CADENCE_SECONDS: u64 = 7 * 24 * 3_600;
pub const MIN_PROMPT_TRACKS: u16 = 5;
pub const MAX_PROMPT_TRACKS: u16 = 200;
pub const DEFAULT_PROMPT_TRACKS: u16 = 35;

#[derive(Debug, Clone)]
pub struct InPlaceRefreshUpdate {
    pub name: Option<String>,
    pub comment: CommentPatch,
    pub tracks: Vec<TrackId>,
    pub artwork_url: Option<String>,
}

/// Normalizes a generated managed playlist title and strips any accidental
/// `"{group}/"` prefix so `PlaylistNaming::Flat` and `PlaylistNaming::Grouped`
/// remain the single presentation layer.
pub fn sanitize_managed_title(raw: &str, naming_group: Option<&str>) -> Option<String> {
    let mut trimmed = raw.trim();
    if let Some(group) = naming_group.map(str::trim).filter(|g| !g.is_empty()) {
        let prefix = format!("{group}/");
        if trimmed.len() >= prefix.len()
            && trimmed
                .get(..prefix.len())
                .is_some_and(|head| head.eq_ignore_ascii_case(&prefix))
        {
            trimmed = trimmed[prefix.len()..].trim();
        }
    }
    if trimmed.is_empty() {
        return None;
    }
    Some(trimmed.chars().take(MAX_TITLE_CHARS).collect())
}

/// Applies tracks and metadata updates to an existing managed playlist in place,
/// preserving `playlist.playlist_id`, bumping `artwork_revision`, and updating
/// `name`/`comment` only for kinds that adapt them dynamically (`Daylist`).
pub async fn apply_in_place_refresh(
    service: &ManagedPlaylistService,
    playlist: &ManagedPlaylist,
    update: InPlaceRefreshUpdate,
    now: DateTime<Utc>,
) -> Result<u32, RefreshError> {
    let next = service
        .next_refresh_at(
            playlist.owner_id,
            playlist.kind,
            now,
            playlist.cadence.seconds(),
        )
        .await?;

    let current = playlist.artwork_source_url.as_ref().map(|u| u.as_str());
    let artwork = match update.artwork_url.as_deref() {
        Some(url) if Some(url) != current => Some(Some(url)),
        _ => None,
    };

    let sanitized_name = if playlist.kind == ManagedPlaylistKind::Daylist {
        update.name.as_deref().and_then(|raw| {
            sanitize_managed_title(raw, playlist.naming_group.as_ref().map(|g| g.as_str()))
        })
    } else {
        None
    };

    let count = u32::try_from(update.tracks.len()).unwrap_or(u32::MAX);
    let refresh = ManagedPlaylistRefresh::new(
        sanitized_name.as_deref(),
        update.comment,
        update.tracks,
        now,
        next,
        artwork,
        true,
    )
    .map_err(|error| RefreshError::Failed(error.to_string()))?;

    service
        .apply_refresh(&playlist.playlist_id, &refresh)
        .await
        .map_err(|error| match error {
            ManagedPlaylistError::NotFound => RefreshError::NotFound,
            ManagedPlaylistError::UnknownTrack { track_id } => {
                RefreshError::Unavailable(format!("track {track_id} vanished during refresh"))
            }
            other => RefreshError::Store(other),
        })?;

    Ok(count)
}

#[derive(Debug, Error)]
pub enum ManagedControlError {
    #[error("invalid `{0}`")]
    InvalidInput(&'static str),

    #[error("managed playlist was not found")]
    NotFound,

    #[error("caller is not allowed to refresh this playlist")]
    Forbidden,

    #[error("managed playlist control failed: {0}")]
    Store(String),
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CurationMode {
    Llm,
    YtmEditorial,
    LocalStats,
}

impl CurationMode {
    pub fn from_kind(kind: ManagedPlaylistKind) -> Self {
        match kind {
            ManagedPlaylistKind::EditorialChart | ManagedPlaylistKind::EditorialMood => {
                Self::YtmEditorial
            }
            ManagedPlaylistKind::OnRepeat => Self::LocalStats,
            ManagedPlaylistKind::Algotorial
            | ManagedPlaylistKind::DailyMix
            | ManagedPlaylistKind::Daylist
            | ManagedPlaylistKind::DiscoverWeekly
            | ManagedPlaylistKind::Prompt => Self::Llm,
        }
    }

    pub fn as_str(self) -> &'static str {
        match self {
            Self::Llm => "llm",
            Self::YtmEditorial => "ytm_editorial",
            Self::LocalStats => "local_stats",
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LatestRefreshRunSummary {
    pub status: RefreshRunStatus,
    pub strategy: RefreshStrategy,
    pub tracks_written: Option<u32>,
    pub llm_model: Option<String>,
    pub llm_tokens_in: Option<u32>,
    pub llm_tokens_out: Option<u32>,
    pub finished_at: Option<DateTime<Utc>>,
    pub error_message: Option<String>,
}

#[derive(Debug, Clone)]
pub struct ManagedPlaylistSummary {
    pub playlist_id: PlaylistId,
    pub owner_id: Uuid,
    pub owner_username: String,
    pub name: String,
    pub comment: Option<String>,
    pub kind: ManagedPlaylistKind,
    pub curation_mode: CurationMode,
    pub template_key: String,
    pub naming_group: Option<String>,
    pub tags: Vec<String>,
    pub source_spec: serde_json::Value,
    pub cadence_seconds: u64,
    pub public: bool,
    pub readonly: bool,
    pub enabled: bool,
    pub entry_count: u32,
    pub subscribed: bool,
    pub last_refreshed_at: Option<DateTime<Utc>>,
    pub next_refresh_at: DateTime<Utc>,
    pub last_error: Option<String>,
    pub latest_run: Option<LatestRefreshRunSummary>,
}

#[derive(Debug, Clone)]
pub enum CreateManagedSource {
    Editorial(EditorialSourceSpec),
    Mix(MixSpec),
}

#[derive(Debug, Clone)]
pub struct CreateManagedPlaylistInput {
    pub name: String,
    pub comment: Option<String>,
    pub public: bool,
    pub naming_group: Option<String>,
    pub tags: Vec<String>,
    pub cadence_seconds: Option<u64>,
    pub source: CreateManagedSource,
}

#[derive(Debug, Clone, Default)]
pub struct UpdateManagedPlaylistPatch {
    pub name: Option<String>,
    pub comment: Option<Option<String>>,
    pub enabled: Option<bool>,
    pub cadence_seconds: Option<u64>,
    pub source_spec: Option<serde_json::Value>,
    pub tags: Option<Vec<String>>,
}

const MANAGED_SUMMARY_SELECT: &str = "SELECT m.playlist_id,
        m.owner_id,
        u.username AS owner_username,
        p.name,
        p.comment,
        m.kind,
        m.template_key,
        m.naming_group,
        m.tags,
        m.source_spec,
        m.refresh_cadence_seconds,
        p.public,
        m.readonly,
        m.enabled,
        (SELECT COUNT(*) FROM playlist_entries pe WHERE pe.playlist_id = p.id) AS entry_count,
        (s.user_id IS NOT NULL) AS subscribed,
        m.last_refreshed_at,
        m.next_refresh_at,
        m.last_error,
        lr.status AS lr_status,
        lr.strategy AS lr_strategy,
        lr.tracks_written AS lr_tracks_written,
        lr.llm_model AS lr_llm_model,
        lr.llm_tokens_in AS lr_llm_tokens_in,
        lr.llm_tokens_out AS lr_llm_tokens_out,
        lr.finished_at AS lr_finished_at,
        lr.error_message AS lr_error_message
 FROM managed_playlists m
 JOIN playlists p ON p.id = m.playlist_id
 JOIN users u ON u.id = m.owner_id
 LEFT JOIN user_playlist_subscriptions s
   ON s.playlist_id = m.playlist_id AND s.user_id = $1
 LEFT JOIN LATERAL (
     SELECT status, strategy, tracks_written, llm_model, llm_tokens_in,
            llm_tokens_out, finished_at, error_message
     FROM playlist_refresh_runs r
     WHERE r.playlist_id = m.playlist_id
     ORDER BY r.started_at DESC, r.id DESC
     LIMIT 1
 ) lr ON TRUE";

#[derive(sqlx::FromRow)]
struct ManagedSummaryRow {
    playlist_id: Uuid,
    owner_id: Uuid,
    owner_username: String,
    name: String,
    comment: Option<String>,
    kind: String,
    template_key: String,
    naming_group: Option<String>,
    tags: Vec<String>,
    source_spec: serde_json::Value,
    refresh_cadence_seconds: i64,
    public: bool,
    readonly: bool,
    enabled: bool,
    entry_count: i64,
    subscribed: bool,
    last_refreshed_at: Option<DateTime<Utc>>,
    next_refresh_at: DateTime<Utc>,
    last_error: Option<String>,
    lr_status: Option<String>,
    lr_strategy: Option<String>,
    lr_tracks_written: Option<i32>,
    lr_llm_model: Option<String>,
    lr_llm_tokens_in: Option<i32>,
    lr_llm_tokens_out: Option<i32>,
    lr_finished_at: Option<DateTime<Utc>>,
    lr_error_message: Option<String>,
}

fn decode_managed_summary(row: ManagedSummaryRow) -> Option<ManagedPlaylistSummary> {
    let kind = ManagedPlaylistKind::parse(&row.kind)?;
    let latest_run = match (row.lr_status, row.lr_strategy) {
        (Some(raw_status), Some(raw_strategy)) => {
            match (
                RefreshRunStatus::parse(&raw_status),
                RefreshStrategy::parse(&raw_strategy),
            ) {
                (Some(status), Some(strategy)) => Some(LatestRefreshRunSummary {
                    status,
                    strategy,
                    tracks_written: row.lr_tracks_written.and_then(|v| u32::try_from(v).ok()),
                    llm_model: row.lr_llm_model,
                    llm_tokens_in: row.lr_llm_tokens_in.and_then(|v| u32::try_from(v).ok()),
                    llm_tokens_out: row.lr_llm_tokens_out.and_then(|v| u32::try_from(v).ok()),
                    finished_at: row.lr_finished_at,
                    error_message: row.lr_error_message,
                }),
                _ => None,
            }
        }
        _ => None,
    };

    Some(ManagedPlaylistSummary {
        playlist_id: PlaylistId::from_uuid(row.playlist_id),
        owner_id: row.owner_id,
        owner_username: row.owner_username,
        name: row.name,
        comment: row.comment,
        kind,
        curation_mode: CurationMode::from_kind(kind),
        template_key: row.template_key,
        naming_group: row.naming_group,
        tags: row.tags,
        source_spec: row.source_spec,
        cadence_seconds: u64::try_from(row.refresh_cadence_seconds).unwrap_or(0),
        public: row.public,
        readonly: row.readonly,
        enabled: row.enabled,
        entry_count: u32::try_from(row.entry_count).unwrap_or(0),
        subscribed: row.subscribed,
        last_refreshed_at: row.last_refreshed_at,
        next_refresh_at: row.next_refresh_at,
        last_error: row.last_error,
        latest_run,
    })
}

fn validate_cadence_seconds(seconds: u64) -> Result<i64, ManagedControlError> {
    if !(MIN_PROMPT_CADENCE_SECONDS..=MAX_PROMPT_CADENCE_SECONDS).contains(&seconds) {
        return Err(ManagedControlError::InvalidInput("cadence_seconds"));
    }
    RefreshCadence::from_seconds(seconds)
        .map(|c| c.as_i64())
        .map_err(|_| ManagedControlError::InvalidInput("cadence_seconds"))
}

fn normalize_comment(raw: &str) -> Result<Option<String>, ManagedControlError> {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return Ok(None);
    }
    if trimmed.chars().count() > 2000 {
        return Err(ManagedControlError::InvalidInput("comment"));
    }
    Ok(Some(trimmed.to_owned()))
}

fn validate_source_spec_update(
    kind: ManagedPlaylistKind,
    existing: &serde_json::Value,
    incoming: serde_json::Value,
) -> Result<serde_json::Value, ManagedControlError> {
    if is_editorial(kind) {
        return EditorialSourceSpec::parse(&incoming)
            .map(|spec| spec.to_json())
            .map_err(|_| ManagedControlError::InvalidInput("source_spec"));
    }
    if kind == ManagedPlaylistKind::Prompt {
        return MixSpec::parse(&incoming)
            .map(|spec| spec.to_json())
            .map_err(|_| ManagedControlError::InvalidInput("source_spec"));
    }

    let Some(patch_obj) = incoming.as_object() else {
        return Err(ManagedControlError::InvalidInput("source_spec"));
    };
    let mut merged = existing.as_object().cloned().unwrap_or_default();

    for (key, value) in patch_obj {
        match key.as_str() {
            "max_tracks" => {
                let raw = value
                    .as_u64()
                    .and_then(|v| u16::try_from(v).ok())
                    .filter(|v| (MIN_MIX_TRACKS..=MAX_MIX_TRACKS).contains(v))
                    .ok_or(ManagedControlError::InvalidInput("source_spec"))?;
                merged.insert("max_tracks".to_owned(), json!(raw));
            }
            "min_tracks" => {
                let raw = value
                    .as_u64()
                    .and_then(|v| u16::try_from(v).ok())
                    .filter(|v| (1..=MAX_MIX_TRACKS).contains(v))
                    .ok_or(ManagedControlError::InvalidInput("source_spec"))?;
                merged.insert("min_tracks".to_owned(), json!(raw));
            }
            "familiar_ratio_min" | "familiar_ratio_max" | "obscurity_level" => {
                let raw = value
                    .as_f64()
                    .filter(|v| v.is_finite() && (0.0..=1.0).contains(v))
                    .ok_or(ManagedControlError::InvalidInput("source_spec"))?;
                merged.insert(key.clone(), json!(raw));
            }
            "prompt" => {
                if value.is_null() {
                    merged.remove("prompt");
                } else {
                    let s = value
                        .as_str()
                        .map(str::trim)
                        .ok_or(ManagedControlError::InvalidInput("source_spec"))?;
                    if s.is_empty() {
                        merged.remove("prompt");
                    } else if s.chars().count() <= MAX_MIX_PROMPT_CHARS {
                        merged.insert("prompt".to_owned(), json!(s));
                    } else {
                        return Err(ManagedControlError::InvalidInput("source_spec"));
                    }
                }
            }
            "seed_artists" | "vibe_tags" => {
                let arr = value
                    .as_array()
                    .ok_or(ManagedControlError::InvalidInput("source_spec"))?;
                if arr.len() > MAX_MIX_LIST_ITEMS {
                    return Err(ManagedControlError::InvalidInput("source_spec"));
                }
                let mut list = Vec::new();
                for item in arr {
                    let s = item
                        .as_str()
                        .map(str::trim)
                        .filter(|s| !s.is_empty())
                        .ok_or(ManagedControlError::InvalidInput("source_spec"))?;
                    list.push(s.to_owned());
                }
                merged.insert(key.clone(), json!(list));
            }
            "era" => {
                if value.is_null() {
                    merged.remove("era");
                } else {
                    let s = value
                        .as_str()
                        .map(str::trim)
                        .ok_or(ManagedControlError::InvalidInput("source_spec"))?;
                    if s.is_empty() {
                        merged.remove("era");
                    } else if s.chars().count() <= 64 {
                        merged.insert("era".to_owned(), json!(s));
                    } else {
                        return Err(ManagedControlError::InvalidInput("source_spec"));
                    }
                }
            }
            _ => return Err(ManagedControlError::InvalidInput("source_spec")),
        }
    }

    if let (Some(min), Some(max)) = (
        merged.get("min_tracks").and_then(|v| v.as_u64()),
        merged.get("max_tracks").and_then(|v| v.as_u64()),
    ) && min > max
    {
        return Err(ManagedControlError::InvalidInput("source_spec"));
    }
    if let (Some(fmin), Some(fmax)) = (
        merged.get("familiar_ratio_min").and_then(|v| v.as_f64()),
        merged.get("familiar_ratio_max").and_then(|v| v.as_f64()),
    ) && fmin > fmax
    {
        return Err(ManagedControlError::InvalidInput("source_spec"));
    }

    Ok(serde_json::Value::Object(merged))
}

#[derive(Debug, Clone)]
pub struct DiscoverFilter {
    pub query: Option<String>,
    pub kind: Option<ManagedPlaylistKind>,
    pub subscribed: Option<bool>,
    pub limit: u32,
    pub offset: u32,
}

#[derive(Debug, Clone)]
pub struct DiscoverablePlaylist {
    pub playlist_id: PlaylistId,
    pub owner_id: Uuid,
    pub owner_username: String,
    pub name: String,
    pub comment: Option<String>,
    pub kind: ManagedPlaylistKind,
    pub template_key: String,
    pub naming_group: Option<String>,
    pub tags: Vec<String>,
    pub public: bool,
    pub readonly: bool,
    pub entry_count: u32,
    pub subscribed: bool,
    pub last_refreshed_at: Option<DateTime<Utc>>,
    pub next_refresh_at: DateTime<Utc>,
}

#[derive(Debug, Clone)]
pub struct GeneratePromptInput {
    pub prompt: String,
    pub name: Option<String>,
    pub cadence_seconds: Option<u64>,
    pub max_tracks: Option<u16>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ValidatedPromptSpec {
    pub prompt: String,
    pub name: String,
    pub cadence_seconds: u64,
    pub max_tracks: u16,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct GeneratedPlaylist {
    pub playlist_id: PlaylistId,
    pub name: String,
    pub prompt: String,
    pub cadence_seconds: u64,
    pub max_tracks: u16,
}

pub fn validate_prompt_input(
    input: GeneratePromptInput,
) -> Result<ValidatedPromptSpec, ManagedControlError> {
    let prompt = input.prompt.trim().to_owned();
    if prompt.is_empty() || prompt.chars().count() > MAX_PROMPT_CHARS {
        return Err(ManagedControlError::InvalidInput("prompt"));
    }

    let cadence_seconds = input
        .cadence_seconds
        .unwrap_or(DEFAULT_PROMPT_CADENCE_SECONDS);
    if !(MIN_PROMPT_CADENCE_SECONDS..=MAX_PROMPT_CADENCE_SECONDS).contains(&cadence_seconds) {
        return Err(ManagedControlError::InvalidInput("cadence_seconds"));
    }

    let max_tracks = input.max_tracks.unwrap_or(DEFAULT_PROMPT_TRACKS);
    if !(MIN_PROMPT_TRACKS..=MAX_PROMPT_TRACKS).contains(&max_tracks) {
        return Err(ManagedControlError::InvalidInput("max_tracks"));
    }

    let raw_name = match input.name {
        Some(n) => {
            Playlist::validated_name(&n).map_err(|_| ManagedControlError::InvalidInput("name"))?
        }
        None => {
            let truncated: String = prompt.chars().take(80).collect();
            sanitize_managed_title(&truncated, Some("Made for You"))
                .ok_or(ManagedControlError::InvalidInput("prompt"))?
        }
    };

    Ok(ValidatedPromptSpec {
        prompt,
        name: raw_name,
        cadence_seconds,
        max_tracks,
    })
}

pub struct ManagedPlaylistControlService {
    pool: PgPool,
    clock: Clock,
}

impl ManagedPlaylistControlService {
    pub fn new(pool: PgPool, clock: Clock) -> Self {
        Self { pool, clock }
    }

    pub async fn discover(
        &self,
        principal: Uuid,
        filter: &DiscoverFilter,
    ) -> Result<(Vec<DiscoverablePlaylist>, u32), ManagedControlError> {
        let query = filter
            .query
            .as_deref()
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .map(|s| s.to_lowercase());
        let like_pattern = query.as_deref().map(contains_pattern);
        let kind_str = filter.kind.map(|k| k.as_str().to_owned());
        let limit = i64::from(filter.limit.clamp(1, 100));
        let offset = i64::from(filter.offset);

        let total: i64 = sqlx::query_scalar(
            "SELECT COUNT(*)
             FROM managed_playlists m
             JOIN playlists p ON p.id = m.playlist_id
             LEFT JOIN user_playlist_subscriptions s
               ON s.playlist_id = m.playlist_id AND s.user_id = $1
             WHERE (m.owner_id = $1 OR p.public = TRUE)
               AND ($2::TEXT IS NULL OR m.kind = $2)
               AND ($3::BOOLEAN IS NULL OR (s.user_id IS NOT NULL) = $3)
               AND (
                   $4::TEXT IS NULL
                   OR lower(p.name) LIKE $4 ESCAPE '\\'
                   OR lower(COALESCE(p.comment, '')) LIKE $4 ESCAPE '\\'
                   OR COALESCE(m.tags @> ARRAY[$5]::TEXT[], FALSE)
               )",
        )
        .bind(principal)
        .bind(kind_str.as_deref())
        .bind(filter.subscribed)
        .bind(like_pattern.as_deref())
        .bind(query.as_deref().unwrap_or(""))
        .fetch_one(&self.pool)
        .await
        .map_err(|e| ManagedControlError::Store(e.to_string()))?;

        #[derive(sqlx::FromRow)]
        struct Row {
            playlist_id: Uuid,
            owner_id: Uuid,
            owner_username: String,
            name: String,
            comment: Option<String>,
            kind: String,
            template_key: String,
            naming_group: Option<String>,
            tags: Vec<String>,
            public: bool,
            readonly: bool,
            entry_count: i64,
            subscribed: bool,
            last_refreshed_at: Option<DateTime<Utc>>,
            next_refresh_at: DateTime<Utc>,
        }

        let rows = sqlx::query_as::<_, Row>(
            "SELECT m.playlist_id,
                    m.owner_id,
                    u.username AS owner_username,
                    p.name,
                    p.comment,
                    m.kind,
                    m.template_key,
                    m.naming_group,
                    m.tags,
                    p.public,
                    m.readonly,
                    (SELECT COUNT(*) FROM playlist_entries pe WHERE pe.playlist_id = p.id) AS entry_count,
                    (s.user_id IS NOT NULL) AS subscribed,
                    m.last_refreshed_at,
                    m.next_refresh_at
             FROM managed_playlists m
             JOIN playlists p ON p.id = m.playlist_id
             JOIN users u ON u.id = m.owner_id
             LEFT JOIN user_playlist_subscriptions s
               ON s.playlist_id = m.playlist_id AND s.user_id = $1
             WHERE (m.owner_id = $1 OR p.public = TRUE)
               AND ($2::TEXT IS NULL OR m.kind = $2)
               AND ($3::BOOLEAN IS NULL OR (s.user_id IS NOT NULL) = $3)
               AND (
                   $4::TEXT IS NULL
                   OR lower(p.name) LIKE $4 ESCAPE '\\'
                   OR lower(COALESCE(p.comment, '')) LIKE $4 ESCAPE '\\'
                   OR COALESCE(m.tags @> ARRAY[$5]::TEXT[], FALSE)
               )
             ORDER BY subscribed DESC, lower(p.name) ASC, m.playlist_id ASC
             LIMIT $6 OFFSET $7",
        )
        .bind(principal)
        .bind(kind_str.as_deref())
        .bind(filter.subscribed)
        .bind(like_pattern.as_deref())
        .bind(query.as_deref().unwrap_or(""))
        .bind(limit)
        .bind(offset)
        .fetch_all(&self.pool)
        .await
        .map_err(|e| ManagedControlError::Store(e.to_string()))?;

        let mut items = Vec::with_capacity(rows.len());
        for row in rows {
            let Some(kind) = ManagedPlaylistKind::parse(&row.kind) else {
                continue;
            };
            items.push(DiscoverablePlaylist {
                playlist_id: PlaylistId::from_uuid(row.playlist_id),
                owner_id: row.owner_id,
                owner_username: row.owner_username,
                name: row.name,
                comment: row.comment,
                kind,
                template_key: row.template_key,
                naming_group: row.naming_group,
                tags: row.tags,
                public: row.public,
                readonly: row.readonly,
                entry_count: u32::try_from(row.entry_count).unwrap_or(0),
                subscribed: row.subscribed,
                last_refreshed_at: row.last_refreshed_at,
                next_refresh_at: row.next_refresh_at,
            });
        }

        Ok((items, u32::try_from(total).unwrap_or(0)))
    }

    /// Creates a new prompt-based managed playlist (`playlists` + `managed_playlists`)
    /// and enqueues `whio.playlists.generate_prompt.v1` atomically in a single transaction.
    pub async fn generate_prompt_playlist(
        &self,
        principal: Uuid,
        input: GeneratePromptInput,
    ) -> Result<GeneratedPlaylist, ManagedControlError> {
        let spec = validate_prompt_input(input)?;
        let now = self.clock.now();
        let playlist_id = PlaylistId::new();
        let id = *playlist_id.as_uuid();
        let template_key = format!("prompt.{id}");
        let comment = format!("Prompt: {}", spec.prompt);
        let tags = vec!["prompt".to_owned(), "personalized".to_owned()];
        let source_spec = json!({
            "prompt": spec.prompt,
            "max_tracks": spec.max_tracks,
            "min_tracks": MIN_PROMPT_TRACKS,
        });
        let cadence_i64 = i64::try_from(spec.cadence_seconds)
            .map_err(|_| ManagedControlError::InvalidInput("cadence_seconds"))?;

        let mut tx = self
            .pool
            .begin()
            .await
            .map_err(|e| ManagedControlError::Store(e.to_string()))?;

        sqlx::query(
            "INSERT INTO playlists (id, user_id, name, comment, public, revision, created_at, updated_at)
             VALUES ($1, $2, $3, $4, FALSE, 1, $5, $5)",
        )
        .bind(id)
        .bind(principal)
        .bind(&spec.name)
        .bind(&comment)
        .bind(now)
        .execute(&mut *tx)
        .await
        .map_err(|e| ManagedControlError::Store(e.to_string()))?;

        sqlx::query(
            "INSERT INTO managed_playlists (
                 playlist_id, owner_id, template_key, kind, naming_group,
                 tags, source_spec, refresh_cadence_seconds, next_refresh_at, readonly
             ) VALUES ($1, $2, $3, $4, $5, $6, $7, $8, $9, TRUE)",
        )
        .bind(id)
        .bind(principal)
        .bind(&template_key)
        .bind(ManagedPlaylistKind::Prompt.as_str())
        .bind("Made for You")
        .bind(&tags)
        .bind(&source_spec)
        .bind(cadence_i64)
        .bind(now)
        .execute(&mut *tx)
        .await
        .map_err(|e| ManagedControlError::Store(e.to_string()))?;

        enqueue_generate_prompt_in_tx(&mut tx, id)
            .await
            .map_err(|e| ManagedControlError::Store(e.to_string()))?;

        tx.commit()
            .await
            .map_err(|e| ManagedControlError::Store(e.to_string()))?;

        Ok(GeneratedPlaylist {
            playlist_id,
            name: spec.name,
            prompt: spec.prompt,
            cadence_seconds: spec.cadence_seconds,
            max_tracks: spec.max_tracks,
        })
    }

    pub async fn trigger_refresh(
        &self,
        principal: &Principal,
        playlist_id: &PlaylistId,
    ) -> Result<bool, ManagedControlError> {
        #[derive(sqlx::FromRow)]
        struct TargetRow {
            owner_id: Uuid,
            kind: String,
            public: bool,
        }

        let Some(row) = sqlx::query_as::<_, TargetRow>(
            "SELECT m.owner_id, m.kind, p.public
             FROM managed_playlists m
             JOIN playlists p ON p.id = m.playlist_id
             WHERE m.playlist_id = $1",
        )
        .bind(playlist_id.as_uuid())
        .fetch_optional(&self.pool)
        .await
        .map_err(|e| ManagedControlError::Store(e.to_string()))?
        else {
            return Err(ManagedControlError::NotFound);
        };

        let caller_id = principal.user_id.as_uuid();
        if row.owner_id != caller_id && !principal.is_admin() {
            if !row.public {
                return Err(ManagedControlError::NotFound);
            }
            return Err(ManagedControlError::Forbidden);
        }

        let Some(kind) = ManagedPlaylistKind::parse(&row.kind) else {
            return Err(ManagedControlError::Store(format!(
                "unknown managed playlist kind `{}`",
                row.kind
            )));
        };

        let id = *playlist_id.as_uuid();
        let enqueued = if is_editorial(kind) {
            enqueue_refresh(&self.pool, id).await
        } else if kind == ManagedPlaylistKind::Prompt {
            enqueue_generate_prompt(&self.pool, id).await
        } else {
            enqueue_personalized_refresh(&self.pool, id).await
        }
        .map_err(|e| ManagedControlError::Store(e.to_string()))?;

        Ok(matches!(enqueued, Enqueued::Inserted { .. }))
    }

    pub async fn set_subscription(
        &self,
        principal: Uuid,
        playlist_id: &PlaylistId,
        subscribed: bool,
    ) -> Result<bool, ManagedControlError> {
        #[derive(sqlx::FromRow)]
        struct VisibilityRow {
            owner_id: Uuid,
            public: bool,
        }

        let Some(row) = sqlx::query_as::<_, VisibilityRow>(
            "SELECT m.owner_id, p.public
             FROM managed_playlists m
             JOIN playlists p ON p.id = m.playlist_id
             WHERE m.playlist_id = $1",
        )
        .bind(playlist_id.as_uuid())
        .fetch_optional(&self.pool)
        .await
        .map_err(|e| ManagedControlError::Store(e.to_string()))?
        else {
            return Err(ManagedControlError::NotFound);
        };

        if row.owner_id != principal && !row.public {
            return Err(ManagedControlError::NotFound);
        }

        if subscribed {
            sqlx::query(
                "INSERT INTO user_playlist_subscriptions (user_id, playlist_id)
                 VALUES ($1, $2) ON CONFLICT DO NOTHING",
            )
            .bind(principal)
            .bind(playlist_id.as_uuid())
            .execute(&self.pool)
            .await
            .map_err(|e| ManagedControlError::Store(e.to_string()))?;
        } else {
            sqlx::query(
                "DELETE FROM user_playlist_subscriptions
                 WHERE user_id = $1 AND playlist_id = $2",
            )
            .bind(principal)
            .bind(playlist_id.as_uuid())
            .execute(&self.pool)
            .await
            .map_err(|e| ManagedControlError::Store(e.to_string()))?;
        }

        Ok(subscribed)
    }

    pub async fn list_managed_playlists(
        &self,
        principal: &Principal,
    ) -> Result<Vec<ManagedPlaylistSummary>, ManagedControlError> {
        let caller_id = principal.user_id.as_uuid();
        let rows = sqlx::query_as::<_, ManagedSummaryRow>(&format!(
            "{MANAGED_SUMMARY_SELECT}
             WHERE (m.owner_id = $1 OR p.public = TRUE)
             ORDER BY (m.owner_id = $1) DESC, m.enabled DESC, lower(p.name) ASC, m.playlist_id ASC"
        ))
        .bind(caller_id)
        .fetch_all(&self.pool)
        .await
        .map_err(|e| ManagedControlError::Store(e.to_string()))?;

        Ok(rows
            .into_iter()
            .filter_map(decode_managed_summary)
            .collect())
    }

    pub async fn get_managed_playlist(
        &self,
        principal: &Principal,
        playlist_id: &PlaylistId,
    ) -> Result<ManagedPlaylistSummary, ManagedControlError> {
        let caller_id = principal.user_id.as_uuid();
        let row = sqlx::query_as::<_, ManagedSummaryRow>(&format!(
            "{MANAGED_SUMMARY_SELECT}
             WHERE m.playlist_id = $2
               AND (m.owner_id = $1 OR p.public = TRUE OR $3)"
        ))
        .bind(caller_id)
        .bind(playlist_id.as_uuid())
        .bind(principal.is_admin())
        .fetch_optional(&self.pool)
        .await
        .map_err(|e| ManagedControlError::Store(e.to_string()))?
        .ok_or(ManagedControlError::NotFound)?;

        decode_managed_summary(row)
            .ok_or_else(|| ManagedControlError::Store("unknown managed playlist kind".to_owned()))
    }

    pub async fn create_managed_playlist(
        &self,
        principal: &Principal,
        input: CreateManagedPlaylistInput,
    ) -> Result<ManagedPlaylistSummary, ManagedControlError> {
        let name = Playlist::validated_name(&input.name)
            .map_err(|_| ManagedControlError::InvalidInput("name"))?;
        let cadence_seconds = input
            .cadence_seconds
            .unwrap_or(DEFAULT_PROMPT_CADENCE_SECONDS);
        let cadence_i64 = validate_cadence_seconds(cadence_seconds)?;
        let tags = ManagedTags::from_raw(&input.tags).as_slice().to_vec();
        let naming_group = NamingGroup::optional(input.naming_group.as_deref())
            .map_err(|_| ManagedControlError::InvalidInput("naming_group"))?;
        let requested_comment = match input.comment.as_deref() {
            Some(raw) => normalize_comment(raw)?,
            None => None,
        };

        let now = self.clock.now();
        let playlist_id = PlaylistId::new();
        let id = *playlist_id.as_uuid();
        let owner_id = principal.user_id.as_uuid();

        let (kind, template_key, default_group, default_comment, source_spec, is_editorial_src) =
            match input.source {
                CreateManagedSource::Editorial(raw_spec) => {
                    let validated = EditorialSourceSpec::parse(&raw_spec.to_json())
                        .map_err(|_| ManagedControlError::InvalidInput("source"))?;
                    let kind = match validated.origin {
                        EditorialOrigin::Chart { .. } | EditorialOrigin::ChartGenre { .. } => {
                            ManagedPlaylistKind::EditorialChart
                        }
                        EditorialOrigin::Mood { .. }
                        | EditorialOrigin::Search { .. }
                        | EditorialOrigin::Playlist { .. } => ManagedPlaylistKind::EditorialMood,
                    };
                    let key = format!("custom.editorial.{id}");
                    (
                        kind,
                        key,
                        Some("Sources"),
                        requested_comment.clone(),
                        validated.to_json(),
                        true,
                    )
                }
                CreateManagedSource::Mix(raw_mix) => {
                    let validated = raw_mix
                        .validate()
                        .map_err(|_| ManagedControlError::InvalidInput("source"))?;
                    let key = format!("custom.mix.{id}");
                    let auto_comment = requested_comment.clone().or_else(|| {
                        if let Some(p) = &validated.prompt {
                            Some(p.chars().take(180).collect())
                        } else if !validated.seed_artists.is_empty() {
                            Some(format!("{} and more.", validated.seed_artists.join(", ")))
                        } else {
                            Some(validated.vibe_tags.join(", "))
                        }
                    });
                    (
                        ManagedPlaylistKind::Prompt,
                        key,
                        Some("Made for You"),
                        auto_comment,
                        validated.to_json(),
                        false,
                    )
                }
            };

        let group_str = naming_group
            .as_ref()
            .map(NamingGroup::as_str)
            .or(default_group);

        let mut tx = self
            .pool
            .begin()
            .await
            .map_err(|e| ManagedControlError::Store(e.to_string()))?;

        sqlx::query(
            "INSERT INTO playlists (id, user_id, name, comment, public, revision, created_at, updated_at)
             VALUES ($1, $2, $3, $4, $5, 1, $6, $6)",
        )
        .bind(id)
        .bind(owner_id)
        .bind(&name)
        .bind(&default_comment)
        .bind(input.public)
        .bind(now)
        .execute(&mut *tx)
        .await
        .map_err(|e| ManagedControlError::Store(e.to_string()))?;

        sqlx::query(
            "INSERT INTO managed_playlists (
                 playlist_id, owner_id, template_key, kind, naming_group,
                 tags, source_spec, refresh_cadence_seconds, next_refresh_at, readonly
             ) VALUES ($1, $2, $3, $4, $5, $6, $7, $8, $9, TRUE)",
        )
        .bind(id)
        .bind(owner_id)
        .bind(&template_key)
        .bind(kind.as_str())
        .bind(group_str)
        .bind(&tags)
        .bind(&source_spec)
        .bind(cadence_i64)
        .bind(now)
        .execute(&mut *tx)
        .await
        .map_err(|e| ManagedControlError::Store(e.to_string()))?;

        let enqueue_res = if is_editorial_src {
            enqueue_refresh_in_tx(&mut tx, id).await
        } else {
            enqueue_generate_prompt_in_tx(&mut tx, id).await
        };
        enqueue_res.map_err(|e| ManagedControlError::Store(e.to_string()))?;

        tx.commit()
            .await
            .map_err(|e| ManagedControlError::Store(e.to_string()))?;

        self.get_managed_playlist(principal, &playlist_id).await
    }

    pub async fn update_managed_playlist(
        &self,
        principal: &Principal,
        playlist_id: &PlaylistId,
        patch: UpdateManagedPlaylistPatch,
    ) -> Result<ManagedPlaylistSummary, ManagedControlError> {
        #[derive(sqlx::FromRow)]
        struct ExistingRow {
            owner_id: Uuid,
            kind: String,
            public: bool,
            source_spec: serde_json::Value,
        }

        let Some(existing) = sqlx::query_as::<_, ExistingRow>(
            "SELECT m.owner_id, m.kind, p.public, m.source_spec
             FROM managed_playlists m
             JOIN playlists p ON p.id = m.playlist_id
             WHERE m.playlist_id = $1",
        )
        .bind(playlist_id.as_uuid())
        .fetch_optional(&self.pool)
        .await
        .map_err(|e| ManagedControlError::Store(e.to_string()))?
        else {
            return Err(ManagedControlError::NotFound);
        };

        let caller_id = principal.user_id.as_uuid();
        if existing.owner_id != caller_id && !principal.is_admin() {
            if !existing.public {
                return Err(ManagedControlError::NotFound);
            }
            return Err(ManagedControlError::Forbidden);
        }

        let kind = ManagedPlaylistKind::parse(&existing.kind).ok_or_else(|| {
            ManagedControlError::Store(format!("unknown managed playlist kind `{}`", existing.kind))
        })?;

        let next_name = match patch.name {
            Some(raw) => Some(
                Playlist::validated_name(&raw)
                    .map_err(|_| ManagedControlError::InvalidInput("name"))?,
            ),
            None => None,
        };
        let (comment_set, next_comment) = match patch.comment {
            None => (false, None),
            Some(None) => (true, None),
            Some(Some(raw)) => (true, normalize_comment(&raw)?),
        };
        let next_cadence = patch
            .cadence_seconds
            .map(validate_cadence_seconds)
            .transpose()?;
        let next_spec = patch
            .source_spec
            .map(|spec| validate_source_spec_update(kind, &existing.source_spec, spec))
            .transpose()?;
        let next_tags = patch
            .tags
            .map(|raw| ManagedTags::from_raw(&raw).as_slice().to_vec());

        let mut tx = self
            .pool
            .begin()
            .await
            .map_err(|e| ManagedControlError::Store(e.to_string()))?;

        if next_name.is_some() || comment_set {
            sqlx::query(
                "UPDATE playlists
                 SET name = COALESCE($2, name),
                     comment = CASE WHEN $3 THEN $4 ELSE comment END,
                     revision = revision + 1,
                     updated_at = CURRENT_TIMESTAMP
                 WHERE id = $1",
            )
            .bind(playlist_id.as_uuid())
            .bind(next_name.as_deref())
            .bind(comment_set)
            .bind(next_comment.as_deref())
            .execute(&mut *tx)
            .await
            .map_err(|e| ManagedControlError::Store(e.to_string()))?;
        }

        sqlx::query(
            "UPDATE managed_playlists
             SET enabled = COALESCE($2, enabled),
                 refresh_cadence_seconds = COALESCE($3, refresh_cadence_seconds),
                 source_spec = COALESCE($4, source_spec),
                 tags = COALESCE($5, tags)
             WHERE playlist_id = $1",
        )
        .bind(playlist_id.as_uuid())
        .bind(patch.enabled)
        .bind(next_cadence)
        .bind(next_spec.as_ref())
        .bind(next_tags.as_deref())
        .execute(&mut *tx)
        .await
        .map_err(|e| ManagedControlError::Store(e.to_string()))?;

        tx.commit()
            .await
            .map_err(|e| ManagedControlError::Store(e.to_string()))?;

        self.get_managed_playlist(principal, playlist_id).await
    }

    pub async fn delete_managed_playlist(
        &self,
        principal: &Principal,
        playlist_id: &PlaylistId,
    ) -> Result<(), ManagedControlError> {
        #[derive(sqlx::FromRow)]
        struct TargetRow {
            owner_id: Uuid,
            public: bool,
        }

        let Some(row) = sqlx::query_as::<_, TargetRow>(
            "SELECT m.owner_id, p.public
             FROM managed_playlists m
             JOIN playlists p ON p.id = m.playlist_id
             WHERE m.playlist_id = $1",
        )
        .bind(playlist_id.as_uuid())
        .fetch_optional(&self.pool)
        .await
        .map_err(|e| ManagedControlError::Store(e.to_string()))?
        else {
            return Err(ManagedControlError::NotFound);
        };

        let caller_id = principal.user_id.as_uuid();
        if row.owner_id != caller_id && !principal.is_admin() {
            if !row.public {
                return Err(ManagedControlError::NotFound);
            }
            return Err(ManagedControlError::Forbidden);
        }

        let affected = sqlx::query("DELETE FROM playlists WHERE id = $1")
            .bind(playlist_id.as_uuid())
            .execute(&self.pool)
            .await
            .map_err(|e| ManagedControlError::Store(e.to_string()))?
            .rows_affected();

        if affected == 0 {
            return Err(ManagedControlError::NotFound);
        }

        Ok(())
    }

    pub async fn get_curation_preferences(
        &self,
        user_id: Uuid,
    ) -> Result<UserCurationPreferences, ManagedControlError> {
        #[derive(sqlx::FromRow)]
        struct PrefRow {
            region: String,
            default_playlist_size: i32,
            discovery_ratio: f64,
            obscurity_level: f64,
            rotating_mix_slots: i32,
            taste_notes: Option<String>,
            updated_at: DateTime<Utc>,
        }

        let row = sqlx::query_as::<_, PrefRow>(
            "SELECT region, default_playlist_size, discovery_ratio,
                    obscurity_level, rotating_mix_slots, taste_notes, updated_at
             FROM user_curation_preferences
             WHERE user_id = $1",
        )
        .bind(user_id)
        .fetch_optional(&self.pool)
        .await
        .map_err(|e| ManagedControlError::Store(e.to_string()))?;

        let Some(r) = row else {
            return Ok(UserCurationPreferences::default());
        };

        Ok(UserCurationPreferences {
            region: r.region,
            default_playlist_size: u16::try_from(r.default_playlist_size).unwrap_or(50),
            discovery_ratio: r.discovery_ratio,
            obscurity_level: r.obscurity_level,
            rotating_mix_slots: u8::try_from(r.rotating_mix_slots).unwrap_or(4),
            taste_notes: r.taste_notes,
            updated_at: Some(r.updated_at),
        })
    }

    pub async fn upsert_curation_preferences(
        &self,
        user_id: Uuid,
        input: UpdateCurationPreferences,
    ) -> Result<UserCurationPreferences, ManagedControlError> {
        let valid = input
            .validate()
            .map_err(|e| ManagedControlError::InvalidInput(e.field))?;
        let size_i32 = i32::from(valid.default_playlist_size);
        let slots_i32 = i32::from(valid.rotating_mix_slots);

        let updated_at: DateTime<Utc> = sqlx::query_scalar(
            "INSERT INTO user_curation_preferences (
                 user_id, region, default_playlist_size, discovery_ratio,
                 obscurity_level, rotating_mix_slots, taste_notes, updated_at
             ) VALUES ($1, $2, $3, $4, $5, $6, $7, CURRENT_TIMESTAMP)
             ON CONFLICT (user_id) DO UPDATE SET
                 region = EXCLUDED.region,
                 default_playlist_size = EXCLUDED.default_playlist_size,
                 discovery_ratio = EXCLUDED.discovery_ratio,
                 obscurity_level = EXCLUDED.obscurity_level,
                 rotating_mix_slots = EXCLUDED.rotating_mix_slots,
                 taste_notes = EXCLUDED.taste_notes,
                 updated_at = CURRENT_TIMESTAMP
             RETURNING updated_at",
        )
        .bind(user_id)
        .bind(&valid.region)
        .bind(size_i32)
        .bind(valid.discovery_ratio)
        .bind(valid.obscurity_level)
        .bind(slots_i32)
        .bind(&valid.taste_notes)
        .fetch_one(&self.pool)
        .await
        .map_err(|e| ManagedControlError::Store(e.to_string()))?;

        Ok(UserCurationPreferences {
            region: valid.region,
            default_playlist_size: valid.default_playlist_size,
            discovery_ratio: valid.discovery_ratio,
            obscurity_level: valid.obscurity_level,
            rotating_mix_slots: valid.rotating_mix_slots,
            taste_notes: valid.taste_notes,
            updated_at: Some(updated_at),
        })
    }
}

fn contains_pattern(term: &str) -> String {
    let mut pattern = String::with_capacity(term.len() + 2);
    pattern.push('%');
    for ch in term.chars() {
        if matches!(ch, '%' | '_' | '\\') {
            pattern.push('\\');
        }
        pattern.push(ch);
    }
    pattern.push('%');
    pattern
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::library::domain::PlaylistId;
    use crate::playlists::PlaylistNaming;
    use crate::playlists::{Playlist, PlaylistCuration};

    #[test]
    fn sanitize_strips_folder_prefix_and_preserves_clean_naming_modes() {
        assert_eq!(
            sanitize_managed_title(
                "  Made for You/Indie Tuesday morning  ",
                Some("Made for You")
            ),
            Some("Indie Tuesday morning".to_owned())
        );
        assert_eq!(
            sanitize_managed_title("Late Night Focus", Some("Made for You")),
            Some("Late Night Focus".to_owned())
        );
        assert_eq!(
            sanitize_managed_title("Made for You/", Some("Made for You")),
            None
        );

        let now = DateTime::from_timestamp(1_700_000_000, 0).unwrap();
        let stored_name =
            sanitize_managed_title("Made for You/Indie Tuesday morning", Some("Made for You"))
                .unwrap();
        let pl = Playlist::new(
            PlaylistId::new(),
            uuid::Uuid::now_v7(),
            "tester".to_owned(),
            stored_name,
            None,
            false,
            1,
            now,
            now,
            0,
            0,
        )
        .unwrap()
        .with_curation(PlaylistCuration {
            readonly: true,
            valid_until: None,
            folder: Some("Made for You".to_owned()),
            artwork_revision: 1,
        });

        assert_eq!(
            PlaylistNaming::Flat.display_name(&pl),
            "Indie Tuesday morning"
        );
        assert_eq!(
            PlaylistNaming::Grouped.display_name(&pl),
            "Made for You/Indie Tuesday morning"
        );
    }

    #[test]
    fn prompt_input_validation_enforces_bounds() {
        assert!(
            validate_prompt_input(GeneratePromptInput {
                prompt: "   ".to_owned(),
                name: None,
                cadence_seconds: None,
                max_tracks: None,
            })
            .is_err()
        );

        assert!(
            validate_prompt_input(GeneratePromptInput {
                prompt: "90s boom bap".to_owned(),
                name: None,
                cadence_seconds: Some(60),
                max_tracks: None,
            })
            .is_err()
        );

        assert!(
            validate_prompt_input(GeneratePromptInput {
                prompt: "90s boom bap".to_owned(),
                name: None,
                cadence_seconds: None,
                max_tracks: Some(2),
            })
            .is_err()
        );

        let valid = validate_prompt_input(GeneratePromptInput {
            prompt: "90s boom bap gym session".to_owned(),
            name: None,
            cadence_seconds: None,
            max_tracks: None,
        })
        .unwrap();
        assert_eq!(valid.name, "90s boom bap gym session");
        assert_eq!(valid.cadence_seconds, DEFAULT_PROMPT_CADENCE_SECONDS);
        assert_eq!(valid.max_tracks, DEFAULT_PROMPT_TRACKS);
    }
}
