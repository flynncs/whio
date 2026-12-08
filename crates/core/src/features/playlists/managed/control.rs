//! In-place managed playlist refresh helper preserving `PlaylistId` while
//! supporting dynamic *Daylist* titles/descriptions and respecting flat vs.
//! grouped (`Made for You/`) naming.

use chrono::{DateTime, Utc};
use serde_json::json;
use sqlx::PgPool;
use thiserror::Error;
use uuid::Uuid;

use crate::features::playlists::{CommentPatch, Playlist};
use crate::{
    features::{
        auth::users::domain::Principal,
        music_library::domain::{PlaylistId, TrackId},
        playlists::{
            jobs::{
                enqueue_generate_prompt, enqueue_generate_prompt_in_tx,
                enqueue_personalized_refresh, enqueue_refresh,
            },
            managed::{
                ManagedPlaylist, ManagedPlaylistError, ManagedPlaylistKind, ManagedPlaylistRefresh,
                ManagedPlaylistService, RefreshError, refresh::is_editorial,
            },
        },
    },
    platform::{clock::Clock, jobs::Enqueued},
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

#[derive(Debug, Clone, Default)]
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
    use crate::features::music_library::domain::PlaylistId;
    use crate::features::playlists::PlaylistNaming;
    use crate::features::playlists::{Playlist, PlaylistCuration};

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
