//! Session candidate registry and read-only tool runtime for LLM playlist curation.
//!
//! Tracks discovered via read-only tools are registered in a per-session
//! `CandidateRegistry` and surfaced to the LLM solely through opaque handles
//! (`c_01..c_N`). When the model invokes `finalize_playlist`, only handles
//! registered in the current session are accepted.

use std::{
    collections::{HashMap, HashSet},
    sync::Arc,
};

use async_trait::async_trait;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use sqlx::PgPool;
use uuid::Uuid;

use crate::{
    features::{
        music_library::{
            catalogue::{
                CatalogueCandidate, CatalogueProvider, CatalogueSearch, SearchLimit, SearchQuery,
            },
            domain::{
                LOCAL_PROVIDER_ID, ProviderId, SourceIdentity, SourceScope, TrackId,
                YOUTUBE_MUSIC_PROVIDER_ID,
            },
        },
        playlists::{
            curator::CuratedCandidateRef,
            managed::{
                editorial::{
                    ChartCountry, EditorialCatalogue, MoodParams, PlaylistSearch,
                    PlaylistSearchScope, PlaylistTrackLimit, WatchRadioLimit,
                },
                studio_match::{normalize_name, normalize_title},
            },
            taste::{TimeBucketKey, UserTasteProfile},
        },
    },
    integrations::llm::types::ToolDefinition,
};
use whio_platform::request::RequestContext;

const DEFAULT_TOOL_TRACK_LIMIT: usize = 20;
const MAX_TOOL_TRACK_LIMIT: usize = 50;
const DEFAULT_PLAYLIST_SUMMARY_LIMIT: usize = 15;
const MAX_PLAYLIST_SUMMARY_LIMIT: usize = 30;
const DEFAULT_YTM_PLAYLIST_LIMIT: u8 = 10;
const DEFAULT_YTM_FETCH_LIMIT: u16 = 35;
const DEFAULT_YTM_RADIO_LIMIT: u8 = 25;
const DEFAULT_YTM_SEARCH_LIMIT: u32 = 15;
const MAX_YTM_SEARCH_LIMIT: u32 = 25;

#[derive(Debug, Clone)]
pub struct RegisteredCandidate {
    pub reference: CuratedCandidateRef,
    pub provider_candidate: Option<CatalogueCandidate>,
}

/// Per-session registry mapping opaque handles (`c_01`, `c_02`, ...) to verified
/// local or catalogue tracks, deduplicating equivalent entries on registration.
#[derive(Debug, Default)]
pub struct CandidateRegistry {
    next_index: usize,
    by_handle: HashMap<String, RegisteredCandidate>,
    handle_order: Vec<String>,
    by_track_id: HashMap<Uuid, String>,
    by_external_id: HashMap<String, String>,
    by_title_artist: HashMap<(String, String), String>,
}

impl CandidateRegistry {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn len(&self) -> usize {
        self.handle_order.len()
    }

    pub fn is_empty(&self) -> bool {
        self.handle_order.is_empty()
    }

    pub fn handles(&self) -> &[String] {
        &self.handle_order
    }

    pub fn get(&self, handle: &str) -> Option<&RegisteredCandidate> {
        self.by_handle.get(handle.trim())
    }

    pub fn all_refs(&self) -> Vec<CuratedCandidateRef> {
        self.handle_order
            .iter()
            .filter_map(|h| self.by_handle.get(h).map(|r| r.reference.clone()))
            .collect()
    }

    pub fn register_local(
        &mut self,
        track_id: TrackId,
        title: String,
        primary_artist: String,
        familiar: bool,
    ) -> String {
        self.register_ref(
            CuratedCandidateRef {
                handle: String::new(),
                track_id: Some(track_id),
                external_id: None,
                title,
                primary_artist,
                familiar,
            },
            None,
        )
    }

    pub fn register_provider(&mut self, candidate: CatalogueCandidate, familiar: bool) -> String {
        let external_id = Some(candidate.source().external_id().to_owned());
        let title = candidate.title().to_owned();
        let primary_artist = candidate
            .artists()
            .first()
            .map(|a| a.name().to_owned())
            .unwrap_or_default();
        self.register_ref(
            CuratedCandidateRef {
                handle: String::new(),
                track_id: None,
                external_id,
                title,
                primary_artist,
                familiar,
            },
            Some(candidate),
        )
    }

    pub fn register_ref(
        &mut self,
        mut item: CuratedCandidateRef,
        provider_candidate: Option<CatalogueCandidate>,
    ) -> String {
        let norm_ext = item
            .external_id
            .as_deref()
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .map(str::to_owned);

        let norm_title = normalize_title(&item.title);
        let norm_artist = normalize_name(&item.primary_artist);
        let ta_key = if !norm_title.is_empty() && !norm_artist.is_empty() {
            Some((norm_title, norm_artist))
        } else {
            None
        };

        let existing = item
            .track_id
            .as_ref()
            .and_then(|id| self.by_track_id.get(id.as_uuid()))
            .or_else(|| norm_ext.as_ref().and_then(|e| self.by_external_id.get(e)))
            .or_else(|| ta_key.as_ref().and_then(|k| self.by_title_artist.get(k)))
            .cloned();

        if let Some(handle) = existing {
            if let Some(entry) = self.by_handle.get_mut(&handle) {
                if entry.provider_candidate.is_none() && provider_candidate.is_some() {
                    entry.provider_candidate = provider_candidate;
                }
                if entry.reference.external_id.is_none() {
                    entry.reference.external_id = norm_ext;
                }
                entry.reference.familiar |= item.familiar;
            }
            return handle;
        }

        self.next_index += 1;
        let handle = format!("c_{:02}", self.next_index);
        item.handle = handle.clone();
        item.external_id = norm_ext.clone();

        if let Some(id) = &item.track_id {
            self.by_track_id.insert(*id.as_uuid(), handle.clone());
        }
        if let Some(ext) = norm_ext {
            self.by_external_id.insert(ext, handle.clone());
        }
        if let Some(key) = ta_key {
            self.by_title_artist.insert(key, handle.clone());
        }

        self.handle_order.push(handle.clone());
        self.by_handle.insert(
            handle.clone(),
            RegisteredCandidate {
                reference: item,
                provider_candidate,
            },
        );
        handle
    }

    /// Validates that every handle belongs to this session's registry.
    /// Returns any unknown or raw-title strings in `Err(invalid)`.
    pub fn validate_handles(
        &self,
        handles: &[String],
    ) -> Result<Vec<RegisteredCandidate>, Vec<String>> {
        let mut resolved = Vec::with_capacity(handles.len());
        let mut invalid = Vec::new();
        for raw in handles {
            let trimmed = raw.trim();
            if let Some(entry) = self.by_handle.get(trimmed) {
                resolved.push(entry.clone());
            } else {
                invalid.push(raw.clone());
            }
        }
        if invalid.is_empty() {
            Ok(resolved)
        } else {
            Err(invalid)
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LocalTrackItem {
    pub track_id: TrackId,
    pub title: String,
    pub primary_artist: String,
    pub genres: Vec<String>,
    pub owned: bool,
    pub familiar: bool,
    pub play_count: u32,
    pub starred: bool,
    pub rating: Option<i16>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct UserPlaylistSummary {
    pub playlist_id: Uuid,
    pub name: String,
    pub track_count: u32,
    pub kind: Option<String>,
    pub sample_artists: Vec<String>,
}

#[async_trait]
pub trait PlaylistToolBackend: Send + Sync {
    async fn liked_and_rated_tracks(
        &self,
        user_id: Uuid,
        min_rating: Option<i16>,
        starred_only: bool,
        limit: usize,
    ) -> Result<Vec<LocalTrackItem>, String>;

    async fn search_local_library(
        &self,
        user_id: Uuid,
        query: Option<&str>,
        artist: Option<&str>,
        genre: Option<&str>,
        limit: usize,
    ) -> Result<Vec<LocalTrackItem>, String>;

    async fn similar_artists_and_tracks(
        &self,
        user_id: Uuid,
        artist: &str,
        limit: usize,
    ) -> Result<Vec<LocalTrackItem>, String>;

    async fn user_playlist_summaries(
        &self,
        user_id: Uuid,
        limit: usize,
    ) -> Result<Vec<UserPlaylistSummary>, String>;
}

pub struct PostgresPlaylistToolBackend {
    pool: PgPool,
}

impl PostgresPlaylistToolBackend {
    pub fn new(pool: PgPool) -> Self {
        Self { pool }
    }
}

#[derive(sqlx::FromRow)]
struct LocalTrackRow {
    id: Uuid,
    title: String,
    primary_artist: String,
    genres: Vec<String>,
    owned: bool,
    play_count: i32,
    starred: bool,
    rating: Option<i16>,
}

impl LocalTrackRow {
    fn into_item(self) -> LocalTrackItem {
        let play_count = u32::try_from(self.play_count).unwrap_or(0);
        LocalTrackItem {
            track_id: TrackId::from_uuid(self.id),
            title: self.title,
            primary_artist: self.primary_artist,
            genres: self.genres,
            owned: self.owned,
            familiar: play_count > 0 || self.starred,
            play_count,
            starred: self.starred,
            rating: self.rating,
        }
    }
}

#[async_trait]
impl PlaylistToolBackend for PostgresPlaylistToolBackend {
    async fn liked_and_rated_tracks(
        &self,
        user_id: Uuid,
        min_rating: Option<i16>,
        starred_only: bool,
        limit: usize,
    ) -> Result<Vec<LocalTrackItem>, String> {
        let clamped_limit = i64::try_from(limit.clamp(1, MAX_TOOL_TRACK_LIMIT)).unwrap_or(20);
        let rows = sqlx::query_as::<_, LocalTrackRow>(
            "SELECT t.id,
                    t.title,
                    COALESCE(
                        (SELECT c.name FROM track_artist_credits c
                         WHERE c.track_id = t.id ORDER BY c.position ASC LIMIT 1),
                        ''
                    ) AS primary_artist,
                    ARRAY(SELECT g.name FROM track_genres g
                          WHERE g.track_id = t.id ORDER BY g.position ASC) AS genres,
                    EXISTS (
                        SELECT 1 FROM track_sources s
                        WHERE s.track_id = t.id
                          AND s.provider_id = $2
                          AND s.missing_at IS NULL
                    ) AS owned,
                    COALESCE(ps.play_count, 0) AS play_count,
                    (tf.track_id IS NOT NULL) AS starred,
                    tr.rating
             FROM tracks t
             LEFT JOIN track_favorites tf ON tf.user_id = $1 AND tf.track_id = t.id
             LEFT JOIN track_ratings tr ON tr.user_id = $1 AND tr.track_id = t.id
             LEFT JOIN track_play_stats ps ON ps.user_id = $1 AND ps.track_id = t.id
             WHERE (
                 (tf.track_id IS NOT NULL)
                 OR ($3 = FALSE AND tr.rating IS NOT NULL)
             )
               AND ($4::SMALLINT IS NULL OR COALESCE(tr.rating, 5) >= $4)
               AND COALESCE(tr.rating, 5) > 2
             ORDER BY (tf.track_id IS NOT NULL) DESC, COALESCE(tr.rating, 0) DESC,
                      COALESCE(ps.play_count, 0) DESC, t.id ASC
             LIMIT $5",
        )
        .bind(user_id)
        .bind(LOCAL_PROVIDER_ID)
        .bind(starred_only)
        .bind(min_rating)
        .bind(clamped_limit)
        .fetch_all(&self.pool)
        .await
        .map_err(|e| e.to_string())?;

        Ok(rows.into_iter().map(LocalTrackRow::into_item).collect())
    }

    async fn search_local_library(
        &self,
        user_id: Uuid,
        query: Option<&str>,
        artist: Option<&str>,
        genre: Option<&str>,
        limit: usize,
    ) -> Result<Vec<LocalTrackItem>, String> {
        let clamped_limit = i64::try_from(limit.clamp(1, MAX_TOOL_TRACK_LIMIT)).unwrap_or(20);
        let q_pattern = query
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .map(|s| format!("%{s}%"));
        let artist_pattern = artist
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .map(|s| format!("%{s}%"));
        let genre_norm = genre
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .map(str::to_lowercase);

        let rows = sqlx::query_as::<_, LocalTrackRow>(
            "SELECT t.id,
                    t.title,
                    COALESCE(
                        (SELECT c.name FROM track_artist_credits c
                         WHERE c.track_id = t.id ORDER BY c.position ASC LIMIT 1),
                        ''
                    ) AS primary_artist,
                    ARRAY(SELECT g.name FROM track_genres g
                          WHERE g.track_id = t.id ORDER BY g.position ASC) AS genres,
                    EXISTS (
                        SELECT 1 FROM track_sources s
                        WHERE s.track_id = t.id
                          AND s.provider_id = $2
                          AND s.missing_at IS NULL
                    ) AS owned,
                    COALESCE(ps.play_count, 0) AS play_count,
                    (tf.track_id IS NOT NULL) AS starred,
                    tr.rating
             FROM tracks t
             LEFT JOIN track_favorites tf ON tf.user_id = $1 AND tf.track_id = t.id
             LEFT JOIN track_ratings tr ON tr.user_id = $1 AND tr.track_id = t.id
             LEFT JOIN track_play_stats ps ON ps.user_id = $1 AND ps.track_id = t.id
             WHERE COALESCE(tr.rating, 5) > 2
               AND (
                   $3::TEXT IS NULL
                   OR t.title ILIKE $3
                   OR EXISTS (
                       SELECT 1 FROM track_artist_credits c
                       WHERE c.track_id = t.id AND c.name ILIKE $3
                   )
               )
               AND (
                   $4::TEXT IS NULL
                   OR EXISTS (
                       SELECT 1 FROM track_artist_credits c
                       WHERE c.track_id = t.id AND c.name ILIKE $4
                   )
               )
               AND (
                   $5::TEXT IS NULL
                   OR EXISTS (
                       SELECT 1 FROM track_genres g
                       WHERE g.track_id = t.id AND g.name_normalized = $5
                   )
               )
             ORDER BY owned DESC, COALESCE(ps.play_count, 0) DESC, t.created_at DESC, t.id ASC
             LIMIT $6",
        )
        .bind(user_id)
        .bind(LOCAL_PROVIDER_ID)
        .bind(q_pattern)
        .bind(artist_pattern)
        .bind(genre_norm)
        .bind(clamped_limit)
        .fetch_all(&self.pool)
        .await
        .map_err(|e| e.to_string())?;

        Ok(rows.into_iter().map(LocalTrackRow::into_item).collect())
    }

    async fn similar_artists_and_tracks(
        &self,
        user_id: Uuid,
        artist: &str,
        limit: usize,
    ) -> Result<Vec<LocalTrackItem>, String> {
        let trimmed = artist.trim();
        if trimmed.is_empty() {
            return Ok(Vec::new());
        }
        let clamped_limit = i64::try_from(limit.clamp(1, MAX_TOOL_TRACK_LIMIT)).unwrap_or(20);
        let artist_pattern = format!("%{trimmed}%");

        let rows = sqlx::query_as::<_, LocalTrackRow>(
            "WITH seed_tracks AS (
                 SELECT DISTINCT c.track_id
                 FROM track_artist_credits c
                 WHERE c.name ILIKE $2
             ),
             seed_genres AS (
                 SELECT DISTINCT g.name_normalized
                 FROM track_genres g
                 JOIN seed_tracks st ON st.track_id = g.track_id
             ),
             co_playlists AS (
                 SELECT DISTINCT pe.playlist_id
                 FROM playlist_entries pe
                 JOIN seed_tracks st ON st.track_id = pe.track_id
                 JOIN playlists p ON p.id = pe.playlist_id
                 WHERE p.user_id = $1
             )
             SELECT t.id,
                    t.title,
                    COALESCE(
                        (SELECT c.name FROM track_artist_credits c
                         WHERE c.track_id = t.id ORDER BY c.position ASC LIMIT 1),
                        ''
                    ) AS primary_artist,
                    ARRAY(SELECT g.name FROM track_genres g
                          WHERE g.track_id = t.id ORDER BY g.position ASC) AS genres,
                    EXISTS (
                        SELECT 1 FROM track_sources s
                        WHERE s.track_id = t.id
                          AND s.provider_id = $3
                          AND s.missing_at IS NULL
                    ) AS owned,
                    COALESCE(ps.play_count, 0) AS play_count,
                    (tf.track_id IS NOT NULL) AS starred,
                    tr.rating
             FROM tracks t
             LEFT JOIN track_favorites tf ON tf.user_id = $1 AND tf.track_id = t.id
             LEFT JOIN track_ratings tr ON tr.user_id = $1 AND tr.track_id = t.id
             LEFT JOIN track_play_stats ps ON ps.user_id = $1 AND ps.track_id = t.id
             WHERE t.id NOT IN (SELECT track_id FROM seed_tracks)
               AND COALESCE(tr.rating, 5) > 2
               AND (
                   EXISTS (
                       SELECT 1 FROM playlist_entries pe
                       JOIN co_playlists cp ON cp.playlist_id = pe.playlist_id
                       WHERE pe.track_id = t.id
                   )
                   OR EXISTS (
                       SELECT 1 FROM track_genres g
                       JOIN seed_genres sg ON sg.name_normalized = g.name_normalized
                       WHERE g.track_id = t.id
                   )
               )
             ORDER BY owned DESC, COALESCE(ps.play_count, 0) DESC, t.created_at DESC, t.id ASC
             LIMIT $4",
        )
        .bind(user_id)
        .bind(artist_pattern)
        .bind(LOCAL_PROVIDER_ID)
        .bind(clamped_limit)
        .fetch_all(&self.pool)
        .await
        .map_err(|e| e.to_string())?;

        Ok(rows.into_iter().map(LocalTrackRow::into_item).collect())
    }

    async fn user_playlist_summaries(
        &self,
        user_id: Uuid,
        limit: usize,
    ) -> Result<Vec<UserPlaylistSummary>, String> {
        let clamped_limit = i64::try_from(limit.clamp(1, MAX_PLAYLIST_SUMMARY_LIMIT)).unwrap_or(15);

        #[derive(sqlx::FromRow)]
        struct SummaryRow {
            id: Uuid,
            name: String,
            kind: Option<String>,
            track_count: i64,
            sample_artists: Vec<String>,
        }

        let rows = sqlx::query_as::<_, SummaryRow>(
            "SELECT p.id,
                    p.name,
                    mp.kind,
                    (SELECT COUNT(*) FROM playlist_entries pe WHERE pe.playlist_id = p.id) AS track_count,
                    ARRAY(
                        SELECT DISTINCT c.name
                        FROM playlist_entries pe
                        JOIN track_artist_credits c ON c.track_id = pe.track_id AND c.position = 0
                        WHERE pe.playlist_id = p.id
                        LIMIT 5
                    ) AS sample_artists
             FROM playlists p
             LEFT JOIN managed_playlists mp ON mp.playlist_id = p.id
             WHERE p.user_id = $1
             ORDER BY p.updated_at DESC, p.id ASC
             LIMIT $2",
        )
        .bind(user_id)
        .bind(clamped_limit)
        .fetch_all(&self.pool)
        .await
        .map_err(|e| e.to_string())?;

        Ok(rows
            .into_iter()
            .map(|r| UserPlaylistSummary {
                playlist_id: r.id,
                name: r.name,
                track_count: u32::try_from(r.track_count).unwrap_or(0),
                kind: r.kind,
                sample_artists: r.sample_artists,
            })
            .collect())
    }
}

pub struct PlaylistToolSession {
    pub user_id: Uuid,
    pub registry: CandidateRegistry,
    pub taste_profile: Option<UserTasteProfile>,
    backend: Option<Arc<dyn PlaylistToolBackend>>,
    editorial: Option<Arc<dyn EditorialCatalogue>>,
    songs: Option<Arc<dyn CatalogueProvider>>,
    context: RequestContext,
}

impl PlaylistToolSession {
    pub fn new(
        user_id: Uuid,
        taste_profile: Option<UserTasteProfile>,
        backend: Option<Arc<dyn PlaylistToolBackend>>,
        editorial: Option<Arc<dyn EditorialCatalogue>>,
        songs: Option<Arc<dyn CatalogueProvider>>,
        context: RequestContext,
    ) -> Self {
        Self {
            user_id,
            registry: CandidateRegistry::new(),
            taste_profile,
            backend,
            editorial,
            songs,
            context,
        }
    }

    pub fn seed_initial_crate(&mut self, items: Vec<CuratedCandidateRef>) -> Vec<Value> {
        items
            .into_iter()
            .map(|item| {
                let title = item.title.clone();
                let artist = item.primary_artist.clone();
                let familiar = item.familiar;
                let handle = self.registry.register_ref(item, None);
                json!({
                    "handle": handle,
                    "title": title,
                    "artist": artist,
                    "familiar": familiar,
                })
            })
            .collect()
    }

    pub fn tool_definitions() -> Vec<ToolDefinition> {
        vec![
            ToolDefinition {
                name: "get_top_tracks".to_owned(),
                description: "Read the user's top tracks for short_term or long_term listening windows and register them as candidate handles.".to_owned(),
                parameters: json!({
                    "type": "object",
                    "properties": {
                        "window": { "type": "string", "enum": ["short_term", "long_term"] },
                        "limit": { "type": "integer", "minimum": 1, "maximum": 50 }
                    }
                }),
            },
            ToolDefinition {
                name: "get_time_bucket_listens".to_owned(),
                description: "Read top tracks and artists for one of the user's local time-of-week buckets.".to_owned(),
                parameters: json!({
                    "type": "object",
                    "properties": {
                        "bucket": {
                            "type": "string",
                            "enum": [
                                "weekday_morning", "weekday_afternoon", "weekday_evening", "weekday_late_night",
                                "weekend_morning", "weekend_afternoon", "weekend_evening", "weekend_late_night"
                            ]
                        },
                        "limit": { "type": "integer", "minimum": 1, "maximum": 50 }
                    },
                    "required": ["bucket"]
                }),
            },
            ToolDefinition {
                name: "get_liked_and_rated_tracks".to_owned(),
                description: "Fetch the user's starred favorites and highly rated tracks from the local library.".to_owned(),
                parameters: json!({
                    "type": "object",
                    "properties": {
                        "min_rating": { "type": "integer", "minimum": 1, "maximum": 5 },
                        "starred_only": { "type": "boolean" },
                        "limit": { "type": "integer", "minimum": 1, "maximum": 50 }
                    }
                }),
            },
            ToolDefinition {
                name: "search_local_library".to_owned(),
                description: "Search owned/indexed local library tracks by title/artist query, artist name, or genre.".to_owned(),
                parameters: json!({
                    "type": "object",
                    "properties": {
                        "query": { "type": "string" },
                        "artist": { "type": "string" },
                        "genre": { "type": "string" },
                        "limit": { "type": "integer", "minimum": 1, "maximum": 50 }
                    }
                }),
            },
            ToolDefinition {
                name: "get_similar_artists_and_tracks".to_owned(),
                description: "Find tracks in the local library by artists sharing genres or playlist co-occurrence with the given artist.".to_owned(),
                parameters: json!({
                    "type": "object",
                    "properties": {
                        "artist": { "type": "string" },
                        "limit": { "type": "integer", "minimum": 1, "maximum": 50 }
                    },
                    "required": ["artist"]
                }),
            },
            ToolDefinition {
                name: "get_user_playlist_summaries".to_owned(),
                description: "List summaries of the user's existing playlists (names, kinds, track counts, sample artists).".to_owned(),
                parameters: json!({
                    "type": "object",
                    "properties": {
                        "limit": { "type": "integer", "minimum": 1, "maximum": 30 }
                    }
                }),
            },
            ToolDefinition {
                name: "ytm_get_charts".to_owned(),
                description: "Fetch YouTube Music editorial charts playlists and top chart artists for a 2-letter country code (or ZZ for global).".to_owned(),
                parameters: json!({
                    "type": "object",
                    "properties": {
                        "country": { "type": "string" }
                    }
                }),
            },
            ToolDefinition {
                name: "ytm_get_mood_playlists".to_owned(),
                description: "List mood/genre categories (when mood_params is omitted) or fetch playlists for a mood_params token.".to_owned(),
                parameters: json!({
                    "type": "object",
                    "properties": {
                        "mood_params": { "type": "string" }
                    }
                }),
            },
            ToolDefinition {
                name: "ytm_search_playlists".to_owned(),
                description: "Search YouTube Music featured or community playlists by text query.".to_owned(),
                parameters: json!({
                    "type": "object",
                    "properties": {
                        "query": { "type": "string" },
                        "scope": { "type": "string", "enum": ["featured", "community"] },
                        "limit": { "type": "integer", "minimum": 1, "maximum": 25 }
                    },
                    "required": ["query"]
                }),
            },
            ToolDefinition {
                name: "ytm_fetch_playlist_tracks".to_owned(),
                description: "Fetch playable tracks from a YouTube Music playlist_id and register them as candidate handles.".to_owned(),
                parameters: json!({
                    "type": "object",
                    "properties": {
                        "playlist_id": { "type": "string" },
                        "limit": { "type": "integer", "minimum": 1, "maximum": 500 }
                    },
                    "required": ["playlist_id"]
                }),
            },
            ToolDefinition {
                name: "ytm_watch_radio".to_owned(),
                description: "Expand YouTube Music Watch Radio from either a candidate handle (`c_XX`) or a YTM seed_video_id, registering returned tracks as candidate handles.".to_owned(),
                parameters: json!({
                    "type": "object",
                    "properties": {
                        "handle": { "type": "string" },
                        "seed_video_id": { "type": "string" },
                        "limit": { "type": "integer", "minimum": 1, "maximum": 50 }
                    }
                }),
            },
            ToolDefinition {
                name: "ytm_search_tracks".to_owned(),
                description: "Search YouTube Music tracks and register matches as candidate handles.".to_owned(),
                parameters: json!({
                    "type": "object",
                    "properties": {
                        "query": { "type": "string" },
                        "limit": { "type": "integer", "minimum": 1, "maximum": 25 }
                    },
                    "required": ["query"]
                }),
            },
            ToolDefinition {
                name: "finalize_playlist".to_owned(),
                description: "Commit the curated playlist strictly using registered candidate handles (`c_01..c_N`). Raw track titles are rejected.".to_owned(),
                parameters: json!({
                    "type": "object",
                    "properties": {
                        "handles": {
                            "type": "array",
                            "items": { "type": "string" }
                        },
                        "title": {
                            "type": "string",
                            "description": "Optional short 2-4 word plain title (for Daylist only). No poetic cliches."
                        },
                        "description": {
                            "type": "string",
                            "description": "Short, plain 5-12 word Spotify-style summary (e.g. 'Radiohead, The Strokes, Jeff Buckley and more.'). No metaphors, no em-dashes, no AI prose."
                        },
                        "rationale": { "type": "string" }
                    },
                    "required": ["handles"]
                }),
            },
        ]
    }

    pub async fn execute_read_tool(&mut self, name: &str, args: &Value) -> Value {
        match name {
            "get_top_tracks" => self.handle_get_top_tracks(args),
            "get_time_bucket_listens" => self.handle_get_time_bucket_listens(args),
            "get_liked_and_rated_tracks" => self.handle_get_liked_and_rated_tracks(args).await,
            "search_local_library" => self.handle_search_local_library(args).await,
            "get_similar_artists_and_tracks" => {
                self.handle_get_similar_artists_and_tracks(args).await
            }
            "get_user_playlist_summaries" => self.handle_get_user_playlist_summaries(args).await,
            "ytm_get_charts" => self.handle_ytm_get_charts(args).await,
            "ytm_get_mood_playlists" => self.handle_ytm_get_mood_playlists(args).await,
            "ytm_search_playlists" => self.handle_ytm_search_playlists(args).await,
            "ytm_fetch_playlist_tracks" => self.handle_ytm_fetch_playlist_tracks(args).await,
            "ytm_watch_radio" => self.handle_ytm_watch_radio(args).await,
            "ytm_search_tracks" => self.handle_ytm_search_tracks(args).await,
            "finalize_playlist" => {
                json!({ "error": "finalize_playlist is a commit tool and cannot be run as a read tool" })
            }
            unknown => json!({ "error": format!("unknown tool `{unknown}`") }),
        }
    }

    fn is_excluded(&self, track_id: Uuid) -> bool {
        self.taste_profile.as_ref().is_some_and(|p| {
            p.cooldown_track_ids.contains(&track_id) || p.suppressed_track_ids.contains(&track_id)
        })
    }

    fn is_familiar_track(&self, candidate: &CatalogueCandidate) -> bool {
        let Some(profile) = &self.taste_profile else {
            return false;
        };
        let norm_title = normalize_title(candidate.title());
        let norm_artist = candidate
            .artists()
            .first()
            .map(|a| normalize_name(a.name()))
            .unwrap_or_default();
        if norm_title.is_empty() || norm_artist.is_empty() {
            return false;
        }
        profile
            .short_term
            .top_tracks
            .iter()
            .chain(profile.long_term.top_tracks.iter())
            .any(|t| {
                normalize_title(&t.title) == norm_title
                    && normalize_name(&t.primary_artist) == norm_artist
                    && (t.qualified_plays > 0 || t.starred)
            })
    }

    fn register_local_items(&mut self, items: Vec<LocalTrackItem>) -> Vec<Value> {
        let mut out = Vec::with_capacity(items.len());
        for item in items {
            if self.is_excluded(*item.track_id.as_uuid()) {
                continue;
            }
            let title = item.title.clone();
            let artist = item.primary_artist.clone();
            let genres = item.genres.clone();
            let familiar = item.familiar;
            let play_count = item.play_count;
            let starred = item.starred;
            let owned = item.owned;
            let handle = self.registry.register_local(
                item.track_id,
                item.title,
                item.primary_artist,
                familiar,
            );
            out.push(json!({
                "handle": handle,
                "title": title,
                "artist": artist,
                "genres": genres,
                "owned": owned,
                "familiar": familiar,
                "play_count": play_count,
                "starred": starred,
            }));
        }
        out
    }

    fn register_provider_candidates(&mut self, candidates: Vec<CatalogueCandidate>) -> Vec<Value> {
        candidates
            .into_iter()
            .map(|cand| {
                let title = cand.title().to_owned();
                let artist = cand
                    .artists()
                    .first()
                    .map(|a| a.name().to_owned())
                    .unwrap_or_default();
                let familiar = self.is_familiar_track(&cand);
                let handle = self.registry.register_provider(cand, familiar);
                json!({
                    "handle": handle,
                    "title": title,
                    "artist": artist,
                    "familiar": familiar,
                })
            })
            .collect()
    }

    fn handle_get_top_tracks(&mut self, args: &Value) -> Value {
        let Some(profile) = self.taste_profile.clone() else {
            return json!({ "error": "no taste profile available for user" });
        };
        let window = args
            .get("window")
            .and_then(|v| v.as_str())
            .unwrap_or("short_term");
        let limit = parse_limit(args, DEFAULT_TOOL_TRACK_LIMIT, MAX_TOOL_TRACK_LIMIT);
        let summary = match window {
            "long_term" => &profile.long_term,
            _ => &profile.short_term,
        };
        let excluded: HashSet<Uuid> = profile
            .cooldown_track_ids
            .iter()
            .chain(profile.suppressed_track_ids.iter())
            .copied()
            .collect();

        let tracks: Vec<Value> = summary
            .top_tracks
            .iter()
            .filter(|t| !excluded.contains(&t.track_id))
            .take(limit)
            .map(|t| {
                let familiar = t.qualified_plays > 0 || t.starred;
                let handle = self.registry.register_local(
                    TrackId::from_uuid(t.track_id),
                    t.title.clone(),
                    t.primary_artist.clone(),
                    familiar,
                );
                json!({
                    "handle": handle,
                    "title": t.title,
                    "artist": t.primary_artist,
                    "familiar": familiar,
                    "qualified_plays": t.qualified_plays,
                    "starred": t.starred,
                    "score": t.score,
                })
            })
            .collect();

        json!({
            "window": if window == "long_term" { "long_term" } else { "short_term" },
            "tracks": tracks,
        })
    }

    fn handle_get_time_bucket_listens(&mut self, args: &Value) -> Value {
        let Some(profile) = self.taste_profile.clone() else {
            return json!({ "error": "no taste profile available for user" });
        };
        let Some(bucket_str) = args.get("bucket").and_then(|v| v.as_str()) else {
            return json!({ "error": "missing required `bucket` argument" });
        };
        let Some(bucket_key) = TimeBucketKey::ALL
            .into_iter()
            .find(|k| k.as_str() == bucket_str.trim())
        else {
            return json!({ "error": format!("unknown time bucket `{bucket_str}`") });
        };
        let limit = parse_limit(args, DEFAULT_TOOL_TRACK_LIMIT, MAX_TOOL_TRACK_LIMIT);

        let Some(summary) = profile.time_buckets.get(&bucket_key) else {
            return json!({
                "bucket": bucket_key.as_str(),
                "listen_count": 0,
                "top_artists": [],
                "tracks": [],
            });
        };

        let excluded: HashSet<Uuid> = profile
            .cooldown_track_ids
            .iter()
            .chain(profile.suppressed_track_ids.iter())
            .copied()
            .collect();

        let tracks: Vec<Value> = summary
            .top_tracks
            .iter()
            .filter(|t| !excluded.contains(&t.track_id))
            .take(limit)
            .map(|t| {
                let familiar = t.qualified_plays > 0 || t.starred;
                let handle = self.registry.register_local(
                    TrackId::from_uuid(t.track_id),
                    t.title.clone(),
                    t.primary_artist.clone(),
                    familiar,
                );
                json!({
                    "handle": handle,
                    "title": t.title,
                    "artist": t.primary_artist,
                    "familiar": familiar,
                })
            })
            .collect();

        let top_artists: Vec<&str> = summary
            .top_artists
            .iter()
            .take(10)
            .map(|a| a.artist_name.as_str())
            .collect();

        json!({
            "bucket": bucket_key.as_str(),
            "listen_count": summary.listen_count,
            "top_artists": top_artists,
            "tracks": tracks,
        })
    }

    async fn handle_get_liked_and_rated_tracks(&mut self, args: &Value) -> Value {
        let Some(backend) = self.backend.clone() else {
            return json!({ "error": "local library backend is unavailable" });
        };
        let min_rating = args
            .get("min_rating")
            .and_then(|v| v.as_i64())
            .and_then(|v| i16::try_from(v).ok())
            .map(|r| r.clamp(1, 5));
        let starred_only = args
            .get("starred_only")
            .and_then(|v| v.as_bool())
            .unwrap_or(false);
        let limit = parse_limit(args, DEFAULT_TOOL_TRACK_LIMIT, MAX_TOOL_TRACK_LIMIT);

        match backend
            .liked_and_rated_tracks(self.user_id, min_rating, starred_only, limit)
            .await
        {
            Ok(items) => json!({ "tracks": self.register_local_items(items) }),
            Err(error) => json!({ "error": error }),
        }
    }

    async fn handle_search_local_library(&mut self, args: &Value) -> Value {
        let Some(backend) = self.backend.clone() else {
            return json!({ "error": "local library backend is unavailable" });
        };
        let query = args.get("query").and_then(|v| v.as_str());
        let artist = args.get("artist").and_then(|v| v.as_str());
        let genre = args.get("genre").and_then(|v| v.as_str());
        let limit = parse_limit(args, DEFAULT_TOOL_TRACK_LIMIT, MAX_TOOL_TRACK_LIMIT);

        match backend
            .search_local_library(self.user_id, query, artist, genre, limit)
            .await
        {
            Ok(items) => json!({ "tracks": self.register_local_items(items) }),
            Err(error) => json!({ "error": error }),
        }
    }

    async fn handle_get_similar_artists_and_tracks(&mut self, args: &Value) -> Value {
        let Some(backend) = self.backend.clone() else {
            return json!({ "error": "local library backend is unavailable" });
        };
        let Some(artist) = args
            .get("artist")
            .and_then(|v| v.as_str())
            .map(str::trim)
            .filter(|s| !s.is_empty())
        else {
            return json!({ "error": "missing required `artist` argument" });
        };
        let limit = parse_limit(args, DEFAULT_TOOL_TRACK_LIMIT, MAX_TOOL_TRACK_LIMIT);

        match backend
            .similar_artists_and_tracks(self.user_id, artist, limit)
            .await
        {
            Ok(items) => json!({
                "artist": artist,
                "tracks": self.register_local_items(items),
            }),
            Err(error) => json!({ "error": error }),
        }
    }

    async fn handle_get_user_playlist_summaries(&self, args: &Value) -> Value {
        let Some(backend) = self.backend.clone() else {
            return json!({ "error": "local library backend is unavailable" });
        };
        let limit = parse_limit(
            args,
            DEFAULT_PLAYLIST_SUMMARY_LIMIT,
            MAX_PLAYLIST_SUMMARY_LIMIT,
        );

        match backend.user_playlist_summaries(self.user_id, limit).await {
            Ok(playlists) => json!({ "playlists": playlists }),
            Err(error) => json!({ "error": error }),
        }
    }

    async fn handle_ytm_get_charts(&self, args: &Value) -> Value {
        let Some(editorial) = self.editorial.as_deref() else {
            return json!({ "error": "youtube music editorial catalogue is unavailable" });
        };
        let raw_country = args.get("country").and_then(|v| v.as_str()).unwrap_or("ZZ");
        let country = match ChartCountry::new(raw_country) {
            Ok(c) => c,
            Err(error) => return json!({ "error": error.to_string() }),
        };

        match editorial.charts(&country, &self.context).await {
            Ok(charts) => json!({
                "country": charts.country.as_str(),
                "playlists": charts.playlists.iter().map(|p| json!({
                    "playlist_id": p.source.external_id(),
                    "title": p.title,
                    "author": p.author,
                    "item_count": p.item_count,
                })).collect::<Vec<_>>(),
                "genres": charts.genres.iter().map(|p| json!({
                    "playlist_id": p.source.external_id(),
                    "title": p.title,
                })).collect::<Vec<_>>(),
                "artists": charts.artists.iter().map(|a| a.name()).collect::<Vec<_>>(),
            }),
            Err(error) => json!({ "error": error.to_string() }),
        }
    }

    async fn handle_ytm_get_mood_playlists(&self, args: &Value) -> Value {
        let Some(editorial) = self.editorial.as_deref() else {
            return json!({ "error": "youtube music editorial catalogue is unavailable" });
        };
        let params_opt = args
            .get("mood_params")
            .and_then(|v| v.as_str())
            .map(str::trim)
            .filter(|s| !s.is_empty());

        match params_opt {
            None => match editorial.mood_categories(&self.context).await {
                Ok(sections) => json!({
                    "sections": sections.iter().map(|s| json!({
                        "title": s.title,
                        "categories": s.categories.iter().map(|c| json!({
                            "title": c.title,
                            "mood_params": c.params.as_str(),
                        })).collect::<Vec<_>>(),
                    })).collect::<Vec<_>>(),
                }),
                Err(error) => json!({ "error": error.to_string() }),
            },
            Some(raw) => {
                let params = match MoodParams::new(raw.to_owned()) {
                    Ok(p) => p,
                    Err(error) => return json!({ "error": error.to_string() }),
                };
                match editorial.mood_playlists(&params, &self.context).await {
                    Ok(playlists) => json!({
                        "playlists": playlists.iter().map(|p| json!({
                            "playlist_id": p.source.external_id(),
                            "title": p.title,
                            "author": p.author,
                            "item_count": p.item_count,
                        })).collect::<Vec<_>>(),
                    }),
                    Err(error) => json!({ "error": error.to_string() }),
                }
            }
        }
    }

    async fn handle_ytm_search_playlists(&self, args: &Value) -> Value {
        let Some(editorial) = self.editorial.as_deref() else {
            return json!({ "error": "youtube music editorial catalogue is unavailable" });
        };
        let Some(query) = args.get("query").and_then(|v| v.as_str()) else {
            return json!({ "error": "missing required `query` argument" });
        };
        let scope = match args.get("scope").and_then(|v| v.as_str()) {
            Some("community") => PlaylistSearchScope::Community,
            _ => PlaylistSearchScope::Featured,
        };
        let limit = u8::try_from(parse_limit(
            args,
            usize::from(DEFAULT_YTM_PLAYLIST_LIMIT),
            25,
        ))
        .unwrap_or(DEFAULT_YTM_PLAYLIST_LIMIT);
        let search = match PlaylistSearch::new(query, limit, scope) {
            Ok(s) => s,
            Err(error) => return json!({ "error": error.to_string() }),
        };

        match editorial.search_playlists(&search, &self.context).await {
            Ok(playlists) => json!({
                "playlists": playlists.iter().map(|p| json!({
                    "playlist_id": p.source.external_id(),
                    "title": p.title,
                    "author": p.author,
                    "item_count": p.item_count,
                })).collect::<Vec<_>>(),
            }),
            Err(error) => json!({ "error": error.to_string() }),
        }
    }

    async fn handle_ytm_fetch_playlist_tracks(&mut self, args: &Value) -> Value {
        let Some(editorial) = self.editorial.clone() else {
            return json!({ "error": "youtube music editorial catalogue is unavailable" });
        };
        let Some(playlist_id) = args
            .get("playlist_id")
            .and_then(|v| v.as_str())
            .map(str::trim)
            .filter(|s| !s.is_empty())
        else {
            return json!({ "error": "missing required `playlist_id` argument" });
        };
        let limit_val = u16::try_from(parse_limit(args, usize::from(DEFAULT_YTM_FETCH_LIMIT), 500))
            .unwrap_or(DEFAULT_YTM_FETCH_LIMIT);
        let limit = match PlaylistTrackLimit::new(limit_val) {
            Ok(l) => l,
            Err(error) => return json!({ "error": error.to_string() }),
        };
        let source = match SourceIdentity::new(
            ProviderId::new(YOUTUBE_MUSIC_PROVIDER_ID.to_owned()).expect("valid provider id"),
            SourceScope::Global,
            playlist_id.to_owned(),
        ) {
            Ok(s) => s,
            Err(error) => return json!({ "error": error.to_string() }),
        };

        match editorial
            .fetch_playlist(&source, limit, &self.context)
            .await
        {
            Ok(fetched) => {
                let candidates: Vec<CatalogueCandidate> =
                    fetched.tracks.into_iter().map(|t| t.candidate).collect();
                let tracks = self.register_provider_candidates(candidates);
                json!({
                    "playlist_title": fetched.playlist.title,
                    "tracks": tracks,
                })
            }
            Err(error) => json!({ "error": error.to_string() }),
        }
    }

    async fn handle_ytm_watch_radio(&mut self, args: &Value) -> Value {
        let Some(editorial) = self.editorial.clone() else {
            return json!({ "error": "youtube music editorial catalogue is unavailable" });
        };
        let seed_ext = if let Some(handle) = args
            .get("handle")
            .and_then(|v| v.as_str())
            .map(str::trim)
            .filter(|s| !s.is_empty())
        {
            match self
                .registry
                .get(handle)
                .and_then(|r| r.reference.external_id.as_deref())
            {
                Some(ext) => ext.to_owned(),
                None => {
                    return json!({
                        "error": format!("handle `{handle}` has no YouTube Music external id")
                    });
                }
            }
        } else if let Some(raw) = args
            .get("seed_video_id")
            .and_then(|v| v.as_str())
            .map(str::trim)
            .filter(|s| !s.is_empty())
        {
            raw.to_owned()
        } else {
            return json!({ "error": "provide either `handle` or `seed_video_id`" });
        };

        let limit_val = u8::try_from(parse_limit(args, usize::from(DEFAULT_YTM_RADIO_LIMIT), 50))
            .unwrap_or(DEFAULT_YTM_RADIO_LIMIT);
        let limit = match WatchRadioLimit::new(limit_val) {
            Ok(l) => l,
            Err(error) => return json!({ "error": error.to_string() }),
        };
        let seed = match SourceIdentity::new(
            ProviderId::new(YOUTUBE_MUSIC_PROVIDER_ID.to_owned()).expect("valid provider id"),
            SourceScope::Global,
            seed_ext,
        ) {
            Ok(s) => s,
            Err(error) => return json!({ "error": error.to_string() }),
        };

        match editorial.watch_radio(&seed, limit, &self.context).await {
            Ok(tracks) => {
                let candidates: Vec<CatalogueCandidate> =
                    tracks.into_iter().map(|t| t.candidate).collect();
                json!({ "tracks": self.register_provider_candidates(candidates) })
            }
            Err(error) => json!({ "error": error.to_string() }),
        }
    }

    async fn handle_ytm_search_tracks(&mut self, args: &Value) -> Value {
        let Some(songs) = self.songs.clone() else {
            return json!({ "error": "youtube music track search is unavailable" });
        };
        let Some(raw_query) = args.get("query").and_then(|v| v.as_str()) else {
            return json!({ "error": "missing required `query` argument" });
        };
        let query = match SearchQuery::new(raw_query.to_owned()) {
            Ok(q) => q,
            Err(error) => return json!({ "error": error.to_string() }),
        };
        let limit_val = u32::try_from(parse_limit(
            args,
            usize::try_from(DEFAULT_YTM_SEARCH_LIMIT).unwrap_or(15),
            usize::try_from(MAX_YTM_SEARCH_LIMIT).unwrap_or(25),
        ))
        .unwrap_or(DEFAULT_YTM_SEARCH_LIMIT);
        let limit = match SearchLimit::new(limit_val) {
            Ok(l) => l,
            Err(error) => return json!({ "error": error.to_string() }),
        };
        let search = CatalogueSearch::new(query, limit);

        match songs.search_tracks(&search, &self.context).await {
            Ok(candidates) => json!({ "tracks": self.register_provider_candidates(candidates) }),
            Err(error) => json!({ "error": error.to_string() }),
        }
    }
}

fn parse_limit(args: &Value, default: usize, max: usize) -> usize {
    args.get("limit")
        .and_then(|v| v.as_u64())
        .and_then(|v| usize::try_from(v).ok())
        .map(|v| v.clamp(1, max))
        .unwrap_or(default)
}

#[cfg(test)]
mod tests {
    use std::collections::BTreeMap;

    use chrono::{DateTime, Utc};

    use super::*;
    use crate::features::{
        music_library::{
            catalogue::ProviderError,
            domain::{ArtistCredit, ArtworkRef, TrackMetadata},
        },
        playlists::{
            managed::editorial::{
                Charts, EditorialPlaylist, EditorialPlaylistTracks, EditorialTrack, MoodCategory,
                MoodSection, VideoType,
            },
            taste::{
                ArtistAffinity, TasteSourceStats, TasteWindowSummary, TimeBucketSummary,
                TrackAffinity,
            },
        },
    };
    use whio_platform::request::RequestId;

    fn tid(n: u128) -> TrackId {
        TrackId::from_uuid(Uuid::from_u128(n))
    }

    fn ytm_cand(ext: &str, title: &str, artist: &str) -> CatalogueCandidate {
        let source = SourceIdentity::new(
            ProviderId::new(YOUTUBE_MUSIC_PROVIDER_ID.to_owned()).unwrap(),
            SourceScope::Global,
            ext.to_owned(),
        )
        .unwrap();
        CatalogueCandidate::new(
            source,
            TrackMetadata::new(
                title.to_owned(),
                vec![ArtistCredit::new(artist.to_owned(), None).unwrap()],
                Some(200_000),
            )
            .unwrap(),
        )
    }

    struct FakeBackend;

    #[async_trait]
    impl PlaylistToolBackend for FakeBackend {
        async fn liked_and_rated_tracks(
            &self,
            _user_id: Uuid,
            _min_rating: Option<i16>,
            _starred_only: bool,
            _limit: usize,
        ) -> Result<Vec<LocalTrackItem>, String> {
            Ok(vec![LocalTrackItem {
                track_id: tid(10),
                title: "Starred Cut".to_owned(),
                primary_artist: "Artist S".to_owned(),
                genres: vec!["Indie".to_owned()],
                owned: true,
                familiar: true,
                play_count: 4,
                starred: true,
                rating: Some(5),
            }])
        }

        async fn search_local_library(
            &self,
            _user_id: Uuid,
            _query: Option<&str>,
            _artist: Option<&str>,
            _genre: Option<&str>,
            _limit: usize,
        ) -> Result<Vec<LocalTrackItem>, String> {
            Ok(vec![LocalTrackItem {
                track_id: tid(11),
                title: "Deep Crate".to_owned(),
                primary_artist: "Artist L".to_owned(),
                genres: vec!["Jazz".to_owned()],
                owned: true,
                familiar: false,
                play_count: 0,
                starred: false,
                rating: None,
            }])
        }

        async fn similar_artists_and_tracks(
            &self,
            _user_id: Uuid,
            _artist: &str,
            _limit: usize,
        ) -> Result<Vec<LocalTrackItem>, String> {
            Ok(vec![LocalTrackItem {
                track_id: tid(12),
                title: "Co-Listened Gem".to_owned(),
                primary_artist: "Artist Sim".to_owned(),
                genres: vec!["Indie".to_owned()],
                owned: true,
                familiar: false,
                play_count: 0,
                starred: false,
                rating: None,
            }])
        }

        async fn user_playlist_summaries(
            &self,
            _user_id: Uuid,
            _limit: usize,
        ) -> Result<Vec<UserPlaylistSummary>, String> {
            Ok(vec![UserPlaylistSummary {
                playlist_id: Uuid::from_u128(50),
                name: "Sunday Tape".to_owned(),
                track_count: 14,
                kind: None,
                sample_artists: vec!["Artist S".to_owned()],
            }])
        }
    }

    struct FakeEditorial;

    #[async_trait]
    impl EditorialCatalogue for FakeEditorial {
        async fn charts(
            &self,
            country: &ChartCountry,
            _context: &RequestContext,
        ) -> Result<Charts, ProviderError> {
            Ok(Charts {
                country: country.clone(),
                playlists: vec![EditorialPlaylist {
                    source: SourceIdentity::new(
                        ProviderId::new(YOUTUBE_MUSIC_PROVIDER_ID.to_owned()).unwrap(),
                        SourceScope::Global,
                        "PL_CHART_1".to_owned(),
                    )
                    .unwrap(),
                    title: "Top Songs".to_owned(),
                    author: Some("YouTube Music".to_owned()),
                    item_count: Some(100),
                    artwork: None,
                }],
                genres: Vec::new(),
                artists: vec![ArtistCredit::new("Chart Artist".to_owned(), None).unwrap()],
            })
        }

        async fn mood_categories(
            &self,
            _context: &RequestContext,
        ) -> Result<Vec<MoodSection>, ProviderError> {
            Ok(vec![MoodSection {
                title: "Moods".to_owned(),
                categories: vec![MoodCategory {
                    title: "Focus".to_owned(),
                    params: MoodParams::new("ggMPfocus".to_owned()).unwrap(),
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
                    "PL_MOOD_1".to_owned(),
                )
                .unwrap(),
                title: "Deep Focus".to_owned(),
                author: None,
                item_count: Some(40),
                artwork: Some(ArtworkRef::url("https://example.com/art.jpg".to_owned()).unwrap()),
            }])
        }

        async fn search_playlists(
            &self,
            _search: &PlaylistSearch,
            _context: &RequestContext,
        ) -> Result<Vec<EditorialPlaylist>, ProviderError> {
            Ok(vec![EditorialPlaylist {
                source: SourceIdentity::new(
                    ProviderId::new(YOUTUBE_MUSIC_PROVIDER_ID.to_owned()).unwrap(),
                    SourceScope::Global,
                    "PL_SEARCH_1".to_owned(),
                )
                .unwrap(),
                title: "Boom Bap".to_owned(),
                author: Some("Curator".to_owned()),
                item_count: Some(25),
                artwork: None,
            }])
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
                    title: "Boom Bap".to_owned(),
                    author: None,
                    item_count: Some(1),
                    artwork: None,
                },
                tracks: vec![EditorialTrack {
                    candidate: ytm_cand("yt_pl_1", "Playlist Cut", "Artist PL"),
                    video_type: Some(VideoType::Atv),
                }],
            })
        }

        async fn watch_radio(
            &self,
            _seed: &SourceIdentity,
            _limit: WatchRadioLimit,
            _context: &RequestContext,
        ) -> Result<Vec<EditorialTrack>, ProviderError> {
            Ok(vec![EditorialTrack {
                candidate: ytm_cand("yt_radio_1", "Radio Discovery", "Artist R"),
                video_type: Some(VideoType::Atv),
            }])
        }
    }

    struct FakeSongs;

    #[async_trait]
    impl CatalogueProvider for FakeSongs {
        async fn search_tracks(
            &self,
            _search: &CatalogueSearch,
            _context: &RequestContext,
        ) -> Result<Vec<CatalogueCandidate>, ProviderError> {
            Ok(vec![ytm_cand("yt_search_1", "Search Hit", "Artist Search")])
        }
    }

    fn sample_profile() -> UserTasteProfile {
        let mut time_buckets = BTreeMap::new();
        time_buckets.insert(
            TimeBucketKey::WeekdayMorning,
            TimeBucketSummary {
                bucket: TimeBucketKey::WeekdayMorning,
                listen_count: 5,
                top_tracks: vec![TrackAffinity {
                    track_id: Uuid::from_u128(2),
                    title: "Morning Track".to_owned(),
                    primary_artist: "Artist M".to_owned(),
                    score: 3.0,
                    qualified_plays: 2,
                    skips: 0,
                    starred: false,
                    rating: None,
                }],
                top_artists: vec![ArtistAffinity {
                    artist_name: "Artist M".to_owned(),
                    score: 3.0,
                    track_count: 1,
                }],
            },
        );
        UserTasteProfile {
            user_id: Uuid::from_u128(1),
            computed_at: "2026-12-01T00:00:00Z".parse::<DateTime<Utc>>().unwrap(),
            short_term: TasteWindowSummary {
                top_tracks: vec![
                    TrackAffinity {
                        track_id: Uuid::from_u128(1),
                        title: "Top Song".to_owned(),
                        primary_artist: "Artist Top".to_owned(),
                        score: 8.0,
                        qualified_plays: 5,
                        skips: 0,
                        starred: true,
                        rating: Some(5),
                    },
                    TrackAffinity {
                        track_id: Uuid::from_u128(99),
                        title: "Cooldown Song".to_owned(),
                        primary_artist: "Artist Skip".to_owned(),
                        score: 2.0,
                        qualified_plays: 1,
                        skips: 3,
                        starred: false,
                        rating: None,
                    },
                ],
                top_artists: Vec::new(),
                top_genres: Vec::new(),
            },
            long_term: TasteWindowSummary::default(),
            time_buckets,
            clusters_json: json!([]),
            cooldown_track_ids: vec![Uuid::from_u128(99)],
            suppressed_track_ids: Vec::new(),
            source_stats: TasteSourceStats::default(),
        }
    }

    #[test]
    fn registry_deduplicates_handles_and_rejects_hallucinated_entries() {
        let mut reg = CandidateRegistry::new();
        let h1 = reg.register_local(
            tid(1),
            "Hello World".to_owned(),
            "Artist A".to_owned(),
            true,
        );
        let h2 = reg.register_provider(
            ytm_cand("yt1", "Hello World (Official Video)", "Artist A"),
            false,
        );
        let h3 = reg.register_provider(ytm_cand("yt2", "Second Song", "Artist B"), false);

        assert_eq!(h1, "c_01");
        assert_eq!(h2, "c_01");
        assert_eq!(h3, "c_02");
        assert_eq!(reg.len(), 2);

        let valid = reg
            .validate_handles(&["c_01".to_owned(), "c_02".to_owned()])
            .unwrap();
        assert_eq!(valid.len(), 2);

        let err = reg
            .validate_handles(&[
                "c_01".to_owned(),
                "c_999".to_owned(),
                "Bohemian Rhapsody".to_owned(),
            ])
            .unwrap_err();
        assert_eq!(err, vec!["c_999", "Bohemian Rhapsody"]);
    }

    #[tokio::test]
    async fn all_read_tools_execute_and_register_handles() {
        let mut session = PlaylistToolSession::new(
            Uuid::from_u128(1),
            Some(sample_profile()),
            Some(Arc::new(FakeBackend)),
            Some(Arc::new(FakeEditorial)),
            Some(Arc::new(FakeSongs)),
            RequestContext::new(RequestId::generate()),
        );

        assert_eq!(PlaylistToolSession::tool_definitions().len(), 13);

        let r1 = session
            .execute_read_tool("get_top_tracks", &json!({"window": "short_term"}))
            .await;
        assert_eq!(r1["tracks"].as_array().unwrap().len(), 1);
        assert_eq!(r1["tracks"][0]["handle"], "c_01");

        let r2 = session
            .execute_read_tool(
                "get_time_bucket_listens",
                &json!({"bucket": "weekday_morning"}),
            )
            .await;
        assert_eq!(r2["tracks"][0]["handle"], "c_02");

        let r3 = session
            .execute_read_tool("get_liked_and_rated_tracks", &json!({}))
            .await;
        assert_eq!(r3["tracks"][0]["handle"], "c_03");

        let r4 = session
            .execute_read_tool("search_local_library", &json!({"genre": "jazz"}))
            .await;
        assert_eq!(r4["tracks"][0]["handle"], "c_04");

        let r5 = session
            .execute_read_tool(
                "get_similar_artists_and_tracks",
                &json!({"artist": "Artist S"}),
            )
            .await;
        assert_eq!(r5["tracks"][0]["handle"], "c_05");

        let r6 = session
            .execute_read_tool("get_user_playlist_summaries", &json!({}))
            .await;
        assert_eq!(r6["playlists"][0]["name"], "Sunday Tape");

        let r7 = session
            .execute_read_tool("ytm_get_charts", &json!({"country": "NZ"}))
            .await;
        assert_eq!(r7["country"], "NZ");

        let r8a = session
            .execute_read_tool("ytm_get_mood_playlists", &json!({}))
            .await;
        assert_eq!(
            r8a["sections"][0]["categories"][0]["mood_params"],
            "ggMPfocus"
        );

        let r8b = session
            .execute_read_tool(
                "ytm_get_mood_playlists",
                &json!({"mood_params": "ggMPfocus"}),
            )
            .await;
        assert_eq!(r8b["playlists"][0]["playlist_id"], "PL_MOOD_1");

        let r9 = session
            .execute_read_tool("ytm_search_playlists", &json!({"query": "boom bap"}))
            .await;
        assert_eq!(r9["playlists"][0]["playlist_id"], "PL_SEARCH_1");

        let r10 = session
            .execute_read_tool(
                "ytm_fetch_playlist_tracks",
                &json!({"playlist_id": "PL_SEARCH_1"}),
            )
            .await;
        assert_eq!(r10["tracks"][0]["handle"], "c_06");

        let r11 = session
            .execute_read_tool("ytm_watch_radio", &json!({"handle": "c_06"}))
            .await;
        assert_eq!(r11["tracks"][0]["handle"], "c_07");

        let r12 = session
            .execute_read_tool("ytm_search_tracks", &json!({"query": "test"}))
            .await;
        assert_eq!(r12["tracks"][0]["handle"], "c_08");

        assert_eq!(session.registry.len(), 8);
    }

    #[tokio::test]
    async fn unavailable_backends_return_error_json_without_panicking() {
        let mut session = PlaylistToolSession::new(
            Uuid::from_u128(1),
            None,
            None,
            None,
            None,
            RequestContext::new(RequestId::generate()),
        );

        for (tool, args) in [
            ("get_top_tracks", json!({})),
            ("get_liked_and_rated_tracks", json!({})),
            ("ytm_get_charts", json!({})),
            ("ytm_search_tracks", json!({"query": "test"})),
            ("unknown_tool", json!({})),
        ] {
            let res = session.execute_read_tool(tool, &args).await;
            assert!(res.get("error").is_some(), "{tool} -> {res}");
        }
    }
}
