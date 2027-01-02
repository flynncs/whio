//! `/api/v1/managed-playlists`, `/api/v1/me/curation-preferences`, and
//! `/api/v1/providers/ytm/*`: session-authenticated control plane for
//! configuring managed playlists, discovery sliders, and YouTube Music sources.

use axum::{
    Extension, Json,
    extract::{Path, Query, State, rejection::JsonRejection},
    http::StatusCode,
    response::{IntoResponse, Response},
};
use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};
use utoipa::{IntoParams, ToSchema};
use uuid::Uuid;

use crate::{
    AppState,
    http::native::sessions::{SignedIn, internal},
};
use whio::library::{
    catalogue::ProviderError,
    domain::{PlaylistId, ProviderId, SourceIdentity, SourceScope, YOUTUBE_MUSIC_PROVIDER_ID},
};
use whio::platform::{
    http_response::{ErrorBody, error_response, invalid_request_response},
    request::RequestContext,
};
use whio::playlists::managed::{
    control::{
        CreateManagedPlaylistInput, CreateManagedSource, ManagedControlError,
        ManagedPlaylistSummary, UpdateManagedPlaylistPatch,
    },
    editorial::{
        ChartCountry, EditorialPlaylist, MoodSection, PlaylistSearch, PlaylistSearchScope,
        PlaylistTrackLimit,
    },
    mix_spec::MixSpec,
    preferences::UpdateCurationPreferences,
    source_spec::{DEFAULT_MAX_TRACKS, EditorialOrigin, EditorialSourceSpec, SearchScope},
};

/// Which curation engine maintains a managed playlist.
#[derive(Serialize, Deserialize, ToSchema, Clone, Copy)]
#[serde(rename_all = "snake_case")]
pub(crate) enum CurationModeDto {
    Llm,
    YtmEditorial,
    LocalStats,
}

#[derive(Serialize, Deserialize, ToSchema, Clone, Copy)]
#[serde(rename_all = "snake_case")]
pub(crate) enum YtmSearchScopeDto {
    Featured,
    Community,
}

impl From<YtmSearchScopeDto> for PlaylistSearchScope {
    fn from(scope: YtmSearchScopeDto) -> Self {
        match scope {
            YtmSearchScopeDto::Featured => Self::Featured,
            YtmSearchScopeDto::Community => Self::Community,
        }
    }
}

impl From<YtmSearchScopeDto> for SearchScope {
    fn from(scope: YtmSearchScopeDto) -> Self {
        match scope {
            YtmSearchScopeDto::Featured => Self::Featured,
            YtmSearchScopeDto::Community => Self::Community,
        }
    }
}

#[derive(Serialize, ToSchema)]
pub(crate) struct LatestRefreshRunDto {
    status: String,
    strategy: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    tracks_written: Option<u32>,
    #[serde(skip_serializing_if = "Option::is_none")]
    llm_model: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    llm_tokens_in: Option<u32>,
    #[serde(skip_serializing_if = "Option::is_none")]
    llm_tokens_out: Option<u32>,
    #[serde(skip_serializing_if = "Option::is_none")]
    finished_at: Option<DateTime<Utc>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    error_message: Option<String>,
}

/// A configurable managed playlist (editorial YTM source, scheduled mix, or custom prompt).
#[derive(Serialize, ToSchema)]
pub(crate) struct ManagedPlaylistDto {
    id: Uuid,
    owner_id: Uuid,
    owner_username: String,
    name: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    comment: Option<String>,
    kind: String,
    curation_mode: CurationModeDto,
    template_key: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    naming_group: Option<String>,
    tags: Vec<String>,
    source_spec: serde_json::Value,
    cadence_seconds: u64,
    public: bool,
    readonly: bool,
    enabled: bool,
    entry_count: u32,
    subscribed: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    last_refreshed_at: Option<DateTime<Utc>>,
    next_refresh_at: DateTime<Utc>,
    #[serde(skip_serializing_if = "Option::is_none")]
    last_error: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    latest_run: Option<LatestRefreshRunDto>,
}

impl From<ManagedPlaylistSummary> for ManagedPlaylistDto {
    fn from(s: ManagedPlaylistSummary) -> Self {
        Self {
            id: *s.playlist_id.as_uuid(),
            owner_id: s.owner_id,
            owner_username: s.owner_username,
            name: s.name,
            comment: s.comment,
            kind: s.kind.as_str().to_owned(),
            curation_mode: match s.curation_mode {
                whio::playlists::managed::control::CurationMode::Llm => CurationModeDto::Llm,
                whio::playlists::managed::control::CurationMode::YtmEditorial => {
                    CurationModeDto::YtmEditorial
                }
                whio::playlists::managed::control::CurationMode::LocalStats => {
                    CurationModeDto::LocalStats
                }
            },
            template_key: s.template_key,
            naming_group: s.naming_group,
            tags: s.tags,
            source_spec: s.source_spec,
            cadence_seconds: s.cadence_seconds,
            public: s.public,
            readonly: s.readonly,
            enabled: s.enabled,
            entry_count: s.entry_count,
            subscribed: s.subscribed,
            last_refreshed_at: s.last_refreshed_at,
            next_refresh_at: s.next_refresh_at,
            last_error: s.last_error,
            latest_run: s.latest_run.map(|r| LatestRefreshRunDto {
                status: r.status.as_str().to_owned(),
                strategy: r.strategy.as_str().to_owned(),
                tracks_written: r.tracks_written,
                llm_model: r.llm_model,
                llm_tokens_in: r.llm_tokens_in,
                llm_tokens_out: r.llm_tokens_out,
                finished_at: r.finished_at,
                error_message: r.error_message,
            }),
        }
    }
}

#[derive(Deserialize, ToSchema, Clone, Copy)]
#[serde(rename_all = "snake_case")]
pub(crate) enum EditorialOriginKindDto {
    Chart,
    ChartGenre,
    Mood,
    Search,
    Playlist,
}

#[derive(Deserialize, ToSchema)]
#[serde(deny_unknown_fields)]
pub(crate) struct EditorialSourceDto {
    origin: EditorialOriginKindDto,
    #[serde(default)]
    country: Option<String>,
    #[serde(default)]
    genre: Option<String>,
    #[serde(default)]
    category: Option<String>,
    #[serde(default)]
    query: Option<String>,
    #[serde(default)]
    scope: Option<YtmSearchScopeDto>,
    #[serde(default)]
    playlist_id: Option<String>,
    #[serde(default)]
    max_tracks: Option<u16>,
}

#[derive(Deserialize, ToSchema)]
#[serde(deny_unknown_fields)]
pub(crate) struct MixSpecDto {
    #[serde(default)]
    prompt: Option<String>,
    #[serde(default)]
    seed_artists: Vec<String>,
    #[serde(default)]
    vibe_tags: Vec<String>,
    #[serde(default)]
    era: Option<String>,
    #[serde(default)]
    max_tracks: Option<u16>,
    #[serde(default)]
    min_tracks: Option<u16>,
    #[serde(default)]
    familiar_ratio_min: Option<f64>,
    #[serde(default)]
    familiar_ratio_max: Option<f64>,
    #[serde(default)]
    obscurity_level: Option<f64>,
}

#[derive(Deserialize, ToSchema)]
#[serde(tag = "source_type", content = "spec", rename_all = "snake_case")]
pub(crate) enum CreateManagedSourceDto {
    Editorial(EditorialSourceDto),
    Mix(MixSpecDto),
}

#[derive(Deserialize, ToSchema)]
#[serde(deny_unknown_fields)]
pub(crate) struct CreateManagedPlaylistDto {
    name: String,
    #[serde(default)]
    comment: Option<String>,
    #[serde(default)]
    public: bool,
    #[serde(default)]
    naming_group: Option<String>,
    #[serde(default)]
    tags: Vec<String>,
    #[serde(default)]
    cadence_seconds: Option<u64>,
    source: CreateManagedSourceDto,
}

#[derive(Deserialize, ToSchema)]
#[serde(deny_unknown_fields)]
pub(crate) struct UpdateManagedPlaylistDto {
    #[serde(default)]
    name: Option<String>,
    #[serde(default)]
    comment: Option<Option<String>>,
    #[serde(default)]
    enabled: Option<bool>,
    #[serde(default)]
    cadence_seconds: Option<u64>,
    #[serde(default)]
    source_spec: Option<serde_json::Value>,
    #[serde(default)]
    tags: Option<Vec<String>>,
}

#[derive(Serialize, Deserialize, ToSchema)]
#[serde(deny_unknown_fields)]
pub(crate) struct CurationPreferencesDto {
    region: String,
    default_playlist_size: u16,
    discovery_ratio: f64,
    obscurity_level: f64,
    rotating_mix_slots: u8,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    taste_notes: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    updated_at: Option<DateTime<Utc>>,
}

#[derive(Deserialize, ToSchema)]
#[serde(deny_unknown_fields)]
pub(crate) struct UpdateCurationPreferencesDto {
    region: String,
    default_playlist_size: u16,
    discovery_ratio: f64,
    obscurity_level: f64,
    rotating_mix_slots: u8,
    #[serde(default)]
    taste_notes: Option<String>,
}

#[derive(Serialize, ToSchema)]
pub(crate) struct YtmPlaylistDto {
    playlist_id: String,
    title: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    author: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    item_count: Option<u32>,
    #[serde(skip_serializing_if = "Option::is_none")]
    artwork_url: Option<String>,
}

impl From<EditorialPlaylist> for YtmPlaylistDto {
    fn from(p: EditorialPlaylist) -> Self {
        Self {
            playlist_id: p.source.external_id().to_owned(),
            title: p.title,
            author: p.author,
            item_count: p.item_count,
            artwork_url: p.artwork.map(|a| a.reference().to_owned()),
        }
    }
}

#[derive(Serialize, ToSchema)]
pub(crate) struct YtmChartsDto {
    country: String,
    playlists: Vec<YtmPlaylistDto>,
    genres: Vec<YtmPlaylistDto>,
    artists: Vec<String>,
}

#[derive(Serialize, ToSchema)]
pub(crate) struct YtmMoodCategoryDto {
    title: String,
    params: String,
}

#[derive(Serialize, ToSchema)]
pub(crate) struct YtmMoodSectionDto {
    title: String,
    categories: Vec<YtmMoodCategoryDto>,
}

#[derive(Serialize, ToSchema)]
pub(crate) struct YtmTrackPreviewDto {
    external_id: String,
    title: String,
    artists: Vec<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    duration_ms: Option<u64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    video_type: Option<String>,
}

#[derive(Serialize, ToSchema)]
pub(crate) struct YtmPlaylistPreviewDto {
    playlist: YtmPlaylistDto,
    tracks: Vec<YtmTrackPreviewDto>,
}

#[derive(Deserialize, IntoParams)]
pub(crate) struct ChartsQuery {
    country: Option<String>,
}

#[derive(Deserialize, IntoParams)]
pub(crate) struct SearchYtmPlaylistsQuery {
    q: String,
    scope: Option<YtmSearchScopeDto>,
    limit: Option<u8>,
}

#[derive(Deserialize, IntoParams)]
pub(crate) struct PreviewYtmPlaylistQuery {
    limit: Option<u16>,
}

#[utoipa::path(
    get,
    path = "/api/v1/managed-playlists",
    operation_id = "listManagedPlaylists",
    tag = "managed playlists",
    responses(
        (status = 200, description = "managed playlists visible to you (including disabled ones)", body = [ManagedPlaylistDto]),
        (status = 401, description = "not signed in", body = ErrorBody),
        (status = 503, description = "managed playlists unavailable", body = ErrorBody),
    ),
)]
pub(crate) async fn list_managed_playlists(
    State(state): State<AppState>,
    Extension(context): Extension<RequestContext>,
    signed_in: SignedIn,
) -> Response {
    let Some(managed) = state.managed_playlists else {
        return service_unavailable(context);
    };
    match managed.list_managed_playlists(&signed_in.principal).await {
        Ok(list) => Json(
            list.into_iter()
                .map(ManagedPlaylistDto::from)
                .collect::<Vec<_>>(),
        )
        .into_response(),
        Err(err) => control_error(err, context),
    }
}

#[utoipa::path(
    post,
    path = "/api/v1/managed-playlists",
    operation_id = "createManagedPlaylist",
    tag = "managed playlists",
    request_body = CreateManagedPlaylistDto,
    responses(
        (status = 201, description = "created and queued for first refresh", body = ManagedPlaylistDto),
        (status = 400, description = "invalid request or source spec", body = ErrorBody),
        (status = 401, description = "not signed in", body = ErrorBody),
        (status = 503, description = "managed playlists unavailable", body = ErrorBody),
    ),
)]
pub(crate) async fn create_managed_playlist(
    State(state): State<AppState>,
    Extension(context): Extension<RequestContext>,
    signed_in: SignedIn,
    body: Result<Json<CreateManagedPlaylistDto>, JsonRejection>,
) -> Response {
    let Some(managed) = state.managed_playlists else {
        return service_unavailable(context);
    };
    let Ok(Json(body)) = body else {
        return invalid_request_response(context);
    };

    let source = match convert_create_source(body.source) {
        Ok(src) => src,
        Err(msg) => {
            return error_response(StatusCode::BAD_REQUEST, "invalid_request", msg, context);
        }
    };

    match managed
        .create_managed_playlist(
            &signed_in.principal,
            CreateManagedPlaylistInput {
                name: body.name,
                comment: body.comment,
                public: body.public,
                naming_group: body.naming_group,
                tags: body.tags,
                cadence_seconds: body.cadence_seconds,
                source,
            },
        )
        .await
    {
        Ok(created) => {
            (StatusCode::CREATED, Json(ManagedPlaylistDto::from(created))).into_response()
        }
        Err(err) => control_error(err, context),
    }
}

#[utoipa::path(
    get,
    path = "/api/v1/managed-playlists/{id}",
    operation_id = "getManagedPlaylist",
    tag = "managed playlists",
    params(("id" = Uuid, Path, description = "managed playlist id")),
    responses(
        (status = 200, description = "managed playlist configuration and latest run", body = ManagedPlaylistDto),
        (status = 401, description = "not signed in", body = ErrorBody),
        (status = 404, description = "not found", body = ErrorBody),
        (status = 503, description = "managed playlists unavailable", body = ErrorBody),
    ),
)]
pub(crate) async fn get_managed_playlist(
    State(state): State<AppState>,
    Extension(context): Extension<RequestContext>,
    signed_in: SignedIn,
    Path(id): Path<Uuid>,
) -> Response {
    let Some(managed) = state.managed_playlists else {
        return service_unavailable(context);
    };
    let playlist_id = PlaylistId::from_uuid(id);
    match managed
        .get_managed_playlist(&signed_in.principal, &playlist_id)
        .await
    {
        Ok(item) => Json(ManagedPlaylistDto::from(item)).into_response(),
        Err(err) => control_error(err, context),
    }
}

#[utoipa::path(
    patch,
    path = "/api/v1/managed-playlists/{id}",
    operation_id = "updateManagedPlaylist",
    tag = "managed playlists",
    params(("id" = Uuid, Path, description = "managed playlist id")),
    request_body = UpdateManagedPlaylistDto,
    responses(
        (status = 200, description = "updated configuration", body = ManagedPlaylistDto),
        (status = 400, description = "invalid field or source spec", body = ErrorBody),
        (status = 401, description = "not signed in", body = ErrorBody),
        (status = 403, description = "not allowed to modify this playlist", body = ErrorBody),
        (status = 404, description = "not found", body = ErrorBody),
        (status = 503, description = "managed playlists unavailable", body = ErrorBody),
    ),
)]
pub(crate) async fn update_managed_playlist(
    State(state): State<AppState>,
    Extension(context): Extension<RequestContext>,
    signed_in: SignedIn,
    Path(id): Path<Uuid>,
    body: Result<Json<UpdateManagedPlaylistDto>, JsonRejection>,
) -> Response {
    let Some(managed) = state.managed_playlists else {
        return service_unavailable(context);
    };
    let Ok(Json(body)) = body else {
        return invalid_request_response(context);
    };
    let playlist_id = PlaylistId::from_uuid(id);
    match managed
        .update_managed_playlist(
            &signed_in.principal,
            &playlist_id,
            UpdateManagedPlaylistPatch {
                name: body.name,
                comment: body.comment,
                enabled: body.enabled,
                cadence_seconds: body.cadence_seconds,
                source_spec: body.source_spec,
                tags: body.tags,
            },
        )
        .await
    {
        Ok(item) => Json(ManagedPlaylistDto::from(item)).into_response(),
        Err(err) => control_error(err, context),
    }
}

#[utoipa::path(
    delete,
    path = "/api/v1/managed-playlists/{id}",
    operation_id = "deleteManagedPlaylist",
    tag = "managed playlists",
    params(("id" = Uuid, Path, description = "managed playlist id")),
    responses(
        (status = 204, description = "deleted"),
        (status = 401, description = "not signed in", body = ErrorBody),
        (status = 403, description = "not allowed to delete this playlist", body = ErrorBody),
        (status = 404, description = "not found", body = ErrorBody),
        (status = 503, description = "managed playlists unavailable", body = ErrorBody),
    ),
)]
pub(crate) async fn delete_managed_playlist(
    State(state): State<AppState>,
    Extension(context): Extension<RequestContext>,
    signed_in: SignedIn,
    Path(id): Path<Uuid>,
) -> Response {
    let Some(managed) = state.managed_playlists else {
        return service_unavailable(context);
    };
    let playlist_id = PlaylistId::from_uuid(id);
    match managed
        .delete_managed_playlist(&signed_in.principal, &playlist_id)
        .await
    {
        Ok(()) => StatusCode::NO_CONTENT.into_response(),
        Err(err) => control_error(err, context),
    }
}

#[utoipa::path(
    get,
    path = "/api/v1/me/curation-preferences",
    operation_id = "getCurationPreferences",
    tag = "curation preferences",
    responses(
        (status = 200, description = "per-user curation preferences and sliders", body = CurationPreferencesDto),
        (status = 401, description = "not signed in", body = ErrorBody),
        (status = 503, description = "managed playlists unavailable", body = ErrorBody),
    ),
)]
pub(crate) async fn get_curation_preferences(
    State(state): State<AppState>,
    Extension(context): Extension<RequestContext>,
    signed_in: SignedIn,
) -> Response {
    let Some(managed) = state.managed_playlists else {
        return service_unavailable(context);
    };
    match managed
        .get_curation_preferences(signed_in.principal.user_id.as_uuid())
        .await
    {
        Ok(p) => Json(CurationPreferencesDto {
            region: p.region,
            default_playlist_size: p.default_playlist_size,
            discovery_ratio: p.discovery_ratio,
            obscurity_level: p.obscurity_level,
            rotating_mix_slots: p.rotating_mix_slots,
            taste_notes: p.taste_notes,
            updated_at: p.updated_at,
        })
        .into_response(),
        Err(err) => control_error(err, context),
    }
}

#[utoipa::path(
    put,
    path = "/api/v1/me/curation-preferences",
    operation_id = "updateCurationPreferences",
    tag = "curation preferences",
    request_body = UpdateCurationPreferencesDto,
    responses(
        (status = 200, description = "updated curation preferences", body = CurationPreferencesDto),
        (status = 400, description = "invalid preference value", body = ErrorBody),
        (status = 401, description = "not signed in", body = ErrorBody),
        (status = 503, description = "managed playlists unavailable", body = ErrorBody),
    ),
)]
pub(crate) async fn update_curation_preferences(
    State(state): State<AppState>,
    Extension(context): Extension<RequestContext>,
    signed_in: SignedIn,
    body: Result<Json<UpdateCurationPreferencesDto>, JsonRejection>,
) -> Response {
    let Some(managed) = state.managed_playlists else {
        return service_unavailable(context);
    };
    let Ok(Json(body)) = body else {
        return invalid_request_response(context);
    };
    match managed
        .upsert_curation_preferences(
            signed_in.principal.user_id.as_uuid(),
            UpdateCurationPreferences {
                region: body.region,
                default_playlist_size: body.default_playlist_size,
                discovery_ratio: body.discovery_ratio,
                obscurity_level: body.obscurity_level,
                rotating_mix_slots: body.rotating_mix_slots,
                taste_notes: body.taste_notes,
            },
        )
        .await
    {
        Ok(p) => Json(CurationPreferencesDto {
            region: p.region,
            default_playlist_size: p.default_playlist_size,
            discovery_ratio: p.discovery_ratio,
            obscurity_level: p.obscurity_level,
            rotating_mix_slots: p.rotating_mix_slots,
            taste_notes: p.taste_notes,
            updated_at: p.updated_at,
        })
        .into_response(),
        Err(err) => control_error(err, context),
    }
}

#[utoipa::path(
    get,
    path = "/api/v1/providers/ytm/charts",
    operation_id = "browseYtmCharts",
    tag = "ytm catalogue",
    params(ChartsQuery),
    responses(
        (status = 200, description = "YouTube Music charts for a country (defaults to user region pref)", body = YtmChartsDto),
        (status = 400, description = "invalid country code", body = ErrorBody),
        (status = 401, description = "not signed in", body = ErrorBody),
        (status = 502, description = "upstream provider error", body = ErrorBody),
        (status = 503, description = "YouTube Music editorial provider unavailable", body = ErrorBody),
    ),
)]
pub(crate) async fn browse_ytm_charts(
    State(state): State<AppState>,
    Extension(context): Extension<RequestContext>,
    signed_in: SignedIn,
    Query(query): Query<ChartsQuery>,
) -> Response {
    let Some(editorial) = state.editorial else {
        return provider_unavailable(context);
    };
    let raw_country = match query.country {
        Some(c) => c,
        None => match state.managed_playlists {
            Some(ref m) => m
                .get_curation_preferences(signed_in.principal.user_id.as_uuid())
                .await
                .map(|p| p.region)
                .unwrap_or_else(|_| "US".to_owned()),
            None => "US".to_owned(),
        },
    };
    let Ok(country) = ChartCountry::new(&raw_country) else {
        return error_response(
            StatusCode::BAD_REQUEST,
            "invalid_request",
            "country must be a 2-letter ISO code",
            context,
        );
    };
    match editorial.charts(&country, &context).await {
        Ok(charts) => Json(YtmChartsDto {
            country: charts.country.as_str().to_owned(),
            playlists: charts.playlists.into_iter().map(Into::into).collect(),
            genres: charts.genres.into_iter().map(Into::into).collect(),
            artists: charts
                .artists
                .into_iter()
                .map(|a| a.name().to_owned())
                .collect(),
        })
        .into_response(),
        Err(err) => provider_error(err, context),
    }
}

#[utoipa::path(
    get,
    path = "/api/v1/providers/ytm/moods",
    operation_id = "browseYtmMoods",
    tag = "ytm catalogue",
    responses(
        (status = 200, description = "YouTube Music mood and genre sections", body = [YtmMoodSectionDto]),
        (status = 401, description = "not signed in", body = ErrorBody),
        (status = 502, description = "upstream provider error", body = ErrorBody),
        (status = 503, description = "YouTube Music editorial provider unavailable", body = ErrorBody),
    ),
)]
pub(crate) async fn browse_ytm_moods(
    State(state): State<AppState>,
    Extension(context): Extension<RequestContext>,
    _signed_in: SignedIn,
) -> Response {
    let Some(editorial) = state.editorial else {
        return provider_unavailable(context);
    };
    match editorial.mood_categories(&context).await {
        Ok(sections) => Json(
            sections
                .into_iter()
                .map(map_mood_section)
                .collect::<Vec<_>>(),
        )
        .into_response(),
        Err(err) => provider_error(err, context),
    }
}

#[utoipa::path(
    get,
    path = "/api/v1/providers/ytm/playlists/search",
    operation_id = "searchYtmPlaylists",
    tag = "ytm catalogue",
    params(SearchYtmPlaylistsQuery),
    responses(
        (status = 200, description = "matching featured or community YTM playlists", body = [YtmPlaylistDto]),
        (status = 400, description = "invalid query or limit", body = ErrorBody),
        (status = 401, description = "not signed in", body = ErrorBody),
        (status = 502, description = "upstream provider error", body = ErrorBody),
        (status = 503, description = "YouTube Music editorial provider unavailable", body = ErrorBody),
    ),
)]
pub(crate) async fn search_ytm_playlists(
    State(state): State<AppState>,
    Extension(context): Extension<RequestContext>,
    _signed_in: SignedIn,
    Query(query): Query<SearchYtmPlaylistsQuery>,
) -> Response {
    let Some(editorial) = state.editorial else {
        return provider_unavailable(context);
    };
    let scope = query.scope.unwrap_or(YtmSearchScopeDto::Featured).into();
    let limit = query.limit.unwrap_or(10);
    let Ok(search) = PlaylistSearch::new(&query.q, limit, scope) else {
        return error_response(
            StatusCode::BAD_REQUEST,
            "invalid_request",
            "invalid playlist search query or limit (1..=25)",
            context,
        );
    };
    match editorial.search_playlists(&search, &context).await {
        Ok(list) => Json(
            list.into_iter()
                .map(YtmPlaylistDto::from)
                .collect::<Vec<_>>(),
        )
        .into_response(),
        Err(err) => provider_error(err, context),
    }
}

#[utoipa::path(
    get,
    path = "/api/v1/providers/ytm/playlists/{playlist_id}/tracks",
    operation_id = "previewYtmPlaylist",
    tag = "ytm catalogue",
    params(
        ("playlist_id" = String, Path, description = "YouTube Music playlist external id"),
        PreviewYtmPlaylistQuery,
    ),
    responses(
        (status = 200, description = "playlist metadata and track preview", body = YtmPlaylistPreviewDto),
        (status = 400, description = "invalid playlist_id or limit", body = ErrorBody),
        (status = 401, description = "not signed in", body = ErrorBody),
        (status = 404, description = "playlist not found upstream", body = ErrorBody),
        (status = 502, description = "upstream provider error", body = ErrorBody),
        (status = 503, description = "YouTube Music editorial provider unavailable", body = ErrorBody),
    ),
)]
pub(crate) async fn preview_ytm_playlist(
    State(state): State<AppState>,
    Extension(context): Extension<RequestContext>,
    _signed_in: SignedIn,
    Path(raw_playlist_id): Path<String>,
    Query(query): Query<PreviewYtmPlaylistQuery>,
) -> Response {
    let Some(editorial) = state.editorial else {
        return provider_unavailable(context);
    };
    let Ok(provider_id) = ProviderId::new(YOUTUBE_MUSIC_PROVIDER_ID.to_owned()) else {
        return internal(context);
    };
    let Ok(source) = SourceIdentity::new(provider_id, SourceScope::Global, raw_playlist_id) else {
        return error_response(
            StatusCode::BAD_REQUEST,
            "invalid_request",
            "invalid playlist_id",
            context,
        );
    };
    let Ok(limit) = PlaylistTrackLimit::new(query.limit.unwrap_or(25)) else {
        return error_response(
            StatusCode::BAD_REQUEST,
            "invalid_request",
            "limit must be 1..=500",
            context,
        );
    };
    match editorial.fetch_playlist(&source, limit, &context).await {
        Ok(fetched) => Json(YtmPlaylistPreviewDto {
            playlist: fetched.playlist.into(),
            tracks: fetched
                .tracks
                .into_iter()
                .map(|t| YtmTrackPreviewDto {
                    external_id: t.candidate.source().external_id().to_owned(),
                    title: t.candidate.title().to_owned(),
                    artists: t
                        .candidate
                        .artists()
                        .iter()
                        .map(|a| a.name().to_owned())
                        .collect(),
                    duration_ms: t.candidate.duration_ms(),
                    video_type: t.video_type.map(|vt| format!("{vt:?}").to_lowercase()),
                })
                .collect(),
        })
        .into_response(),
        Err(err) => provider_error(err, context),
    }
}

fn map_mood_section(section: MoodSection) -> YtmMoodSectionDto {
    YtmMoodSectionDto {
        title: section.title,
        categories: section
            .categories
            .into_iter()
            .map(|c| YtmMoodCategoryDto {
                title: c.title,
                params: c.params.as_str().to_owned(),
            })
            .collect(),
    }
}

fn convert_create_source(dto: CreateManagedSourceDto) -> Result<CreateManagedSource, &'static str> {
    match dto {
        CreateManagedSourceDto::Editorial(e) => {
            let max_tracks = e.max_tracks.unwrap_or(DEFAULT_MAX_TRACKS);
            let req = |v: Option<String>, msg: &'static str| {
                v.map(|s| s.trim().to_owned())
                    .filter(|s| !s.is_empty())
                    .ok_or(msg)
            };
            let origin = match e.origin {
                EditorialOriginKindDto::Chart => EditorialOrigin::Chart {
                    country: req(e.country, "Missing `country` for chart source")?,
                },
                EditorialOriginKindDto::ChartGenre => EditorialOrigin::ChartGenre {
                    country: req(e.country, "Missing `country` for chart_genre source")?,
                    genre: req(e.genre, "Missing `genre` for chart_genre source")?,
                },
                EditorialOriginKindDto::Mood => EditorialOrigin::Mood {
                    category: req(e.category, "Missing `category` for mood source")?,
                },
                EditorialOriginKindDto::Search => EditorialOrigin::Search {
                    query: req(e.query, "Missing `query` for search source")?,
                    scope: e.scope.unwrap_or(YtmSearchScopeDto::Featured).into(),
                },
                EditorialOriginKindDto::Playlist => EditorialOrigin::Playlist {
                    playlist_id: req(e.playlist_id, "Missing `playlist_id` for playlist source")?,
                },
            };
            let spec = EditorialSourceSpec { origin, max_tracks };
            let validated = EditorialSourceSpec::parse(&spec.to_json())
                .map_err(|_| "Invalid editorial source spec")?;
            Ok(CreateManagedSource::Editorial(validated))
        }
        CreateManagedSourceDto::Mix(m) => {
            let spec = MixSpec {
                prompt: m.prompt,
                seed_artists: m.seed_artists,
                vibe_tags: m.vibe_tags,
                era: m.era,
                max_tracks: m.max_tracks.unwrap_or(50),
                min_tracks: m.min_tracks.unwrap_or(5),
                familiar_ratio_min: m.familiar_ratio_min,
                familiar_ratio_max: m.familiar_ratio_max,
                obscurity_level: m.obscurity_level,
            }
            .validate()
            .map_err(
                |_| "Invalid mix spec: require prompt, seed_artists, or vibe_tags and valid bounds",
            )?;
            Ok(CreateManagedSource::Mix(spec))
        }
    }
}

fn control_error(error: ManagedControlError, context: RequestContext) -> Response {
    match error {
        ManagedControlError::InvalidInput(_) => error_response(
            StatusCode::BAD_REQUEST,
            "invalid_request",
            "Invalid request parameter",
            context,
        ),
        ManagedControlError::NotFound => error_response(
            StatusCode::NOT_FOUND,
            "not_found",
            "Managed playlist was not found",
            context,
        ),
        ManagedControlError::Forbidden => error_response(
            StatusCode::FORBIDDEN,
            "forbidden",
            "You are not allowed to modify this managed playlist",
            context,
        ),
        ManagedControlError::Store(msg) => {
            tracing::error!(error = %msg, "managed playlist store failed");
            internal(context)
        }
    }
}

fn provider_error(error: ProviderError, context: RequestContext) -> Response {
    match error {
        ProviderError::SourceNotFound => error_response(
            StatusCode::NOT_FOUND,
            "not_found",
            "Upstream playlist was not found",
            context,
        ),
        ProviderError::Disabled => provider_unavailable(context),
        ProviderError::InvalidRequest => error_response(
            StatusCode::BAD_REQUEST,
            "invalid_request",
            "Invalid provider query",
            context,
        ),
        other => {
            tracing::warn!(error = %other, "upstream ytm editorial call failed");
            error_response(
                StatusCode::BAD_GATEWAY,
                "upstream_error",
                "Upstream provider request failed",
                context,
            )
        }
    }
}

fn service_unavailable(context: RequestContext) -> Response {
    error_response(
        StatusCode::SERVICE_UNAVAILABLE,
        "service_unavailable",
        "Managed playlists are not configured",
        context,
    )
}

fn provider_unavailable(context: RequestContext) -> Response {
    error_response(
        StatusCode::SERVICE_UNAVAILABLE,
        "provider_unavailable",
        "YouTube Music catalogue provider is not enabled",
        context,
    )
}
