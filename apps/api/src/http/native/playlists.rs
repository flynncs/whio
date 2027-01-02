use std::sync::Arc;

use axum::{
    Extension, Json,
    body::Bytes,
    extract::{Path, State, rejection::JsonRejection},
    http::StatusCode,
    response::{IntoResponse, Response},
};
use serde::{Deserialize, Serialize};
use utoipa::ToSchema;

use crate::http::native::{
    auth::AuthenticatedPrincipal,
    errors::ApiError,
    library::{
        PageResponse, TrackPageItem, offset, page_limit, page_response, reject_unknown, rejected,
    },
};
use whio::library::{
    catalogue::{CatalogueError, LibraryService, ValidationError},
    domain::{PlaylistId, TrackId},
};
use whio::platform::{
    http_response::{ErrorBody, error_response},
    raw_query::RawQuery,
    request::RequestContext,
};
use whio::playlists::{
    CommentPatch, MoveTarget, OccurrenceSelector, Playlist, PlaylistEntryChange,
    PlaylistEntryError, PlaylistEntryId, PlaylistMetadataPatch,
};
use whio::playlists::{
    PlaylistDetail, PlaylistEntry, PlaylistError, PlaylistService,
    managed::{
        ManagedPlaylistKind,
        control::{
            DiscoverFilter, DiscoverablePlaylist, GeneratePromptInput, ManagedControlError,
            ManagedPlaylistControlService,
        },
    },
};

#[derive(Clone)]
pub(crate) struct PlaylistsState {
    pub(crate) playlists: Arc<PlaylistService>,
    pub(crate) library: Arc<LibraryService>,
    pub(crate) managed: Option<Arc<ManagedPlaylistControlService>>,
}

const LIST_PARAMETERS: &[&str] = &["limit", "offset"];
const DISCOVER_PARAMETERS: &[&str] = &["q", "kind", "subscribed", "limit", "offset"];

pub(crate) enum PlaylistApiError {
    Native(ApiError),
    Unavailable(RequestContext),
    Forbidden(RequestContext),
    Conflict(RequestContext),
}

impl IntoResponse for PlaylistApiError {
    fn into_response(self) -> Response {
        match self {
            Self::Native(error) => error.into_response(),
            Self::Unavailable(context) => error_response(
                StatusCode::SERVICE_UNAVAILABLE,
                "playlists_unavailable",
                "Playlists are temporarily unavailable",
                context,
            ),
            Self::Forbidden(context) => {
                error_response(StatusCode::FORBIDDEN, "forbidden", "Forbidden", context)
            }
            Self::Conflict(context) => {
                tracing::debug!(
                    request_id = context.request_id().as_str(),
                    "playlist revision conflict"
                );

                error_response(
                    StatusCode::CONFLICT,
                    "conflict",
                    "The playlist has changed",
                    context,
                )
            }
        }
    }
}

fn invalid(context: &RequestContext, error: ValidationError) -> PlaylistApiError {
    PlaylistApiError::Native(ApiError::InvalidRequest {
        context: context.clone(),
        error,
    })
}

fn invalid_field(context: &RequestContext, field: &'static str) -> PlaylistApiError {
    invalid(context, ValidationError::Invalid { field })
}

fn malformed(context: &RequestContext, error: JsonRejection) -> PlaylistApiError {
    tracing::debug!(error = %error, "malformed playlist request");

    PlaylistApiError::Native(ApiError::MalformedRequest {
        context: context.clone(),
        error,
    })
}

fn not_found(context: &RequestContext) -> PlaylistApiError {
    PlaylistApiError::Native(ApiError::NotFound(context.clone()))
}

fn forbidden(context: &RequestContext) -> PlaylistApiError {
    PlaylistApiError::Forbidden(context.clone())
}

fn conflict(context: &RequestContext) -> PlaylistApiError {
    PlaylistApiError::Conflict(context.clone())
}

fn entry_field(error: PlaylistEntryError) -> &'static str {
    match error {
        PlaylistEntryError::UnknownTrack { .. } => "additions",
        PlaylistEntryError::UnknownEntry { .. } => "removals",
        PlaylistEntryError::IndexOutOfRange { .. } => "removals",
    }
}

pub(crate) fn failure(context: &RequestContext, error: PlaylistError) -> PlaylistApiError {
    match error {
        PlaylistError::Disabled => {
            tracing::error!(
                request_id = context.request_id().as_str(),
                "playlists are not configured"
            );

            PlaylistApiError::Unavailable(context.clone())
        }
        PlaylistError::Repository(error) => PlaylistApiError::Native(ApiError::Catalogue {
            context: context.clone(),
            error: CatalogueError::Repository(error),
        }),
        PlaylistError::Library(error) => PlaylistApiError::Native(ApiError::Catalogue {
            context: context.clone(),
            error,
        }),
        PlaylistError::Conflict { current_revision } => {
            tracing::debug!(
                current_revision,
                request_id = context.request_id().as_str(),
                "playlist revision conflict"
            );

            conflict(context)
        }
        PlaylistError::Entry(error) => invalid(
            context,
            ValidationError::Invalid {
                field: entry_field(error),
            },
        ),
        PlaylistError::Forbidden | PlaylistError::Readonly => forbidden(context),
        PlaylistError::NotFound => not_found(context),
    }
}

fn control_failure(context: &RequestContext, error: ManagedControlError) -> PlaylistApiError {
    match error {
        ManagedControlError::InvalidInput(field) => invalid_field(context, field),
        ManagedControlError::NotFound => not_found(context),
        ManagedControlError::Forbidden => forbidden(context),
        ManagedControlError::Store(detail) => {
            tracing::warn!(
                request_id = context.request_id().as_str(),
                %detail,
                "managed playlist control failed"
            );
            PlaylistApiError::Unavailable(context.clone())
        }
    }
}

fn managed_service<'a>(
    state: &'a PlaylistsState,
    context: &RequestContext,
) -> Result<&'a ManagedPlaylistControlService, PlaylistApiError> {
    state
        .managed
        .as_deref()
        .ok_or_else(|| PlaylistApiError::Unavailable(context.clone()))
}

#[derive(Serialize, ToSchema)]
pub(crate) struct PlaylistOwner {
    id: String,
    username: String,
}

#[derive(Serialize, ToSchema)]
pub(crate) struct PlaylistItem {
    id: String,
    name: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    comment: Option<String>,
    public: bool,
    owner: PlaylistOwner,
    entry_count: u32,
    revision: i64,
    created_at: String,
    updated_at: String,
}

impl PlaylistItem {
    pub(crate) fn from_playlist(playlist: &Playlist) -> Self {
        Self {
            id: playlist.id().to_string(),
            name: playlist.name().to_owned(),
            comment: playlist.comment().map(str::to_owned),
            public: playlist.is_public(),
            owner: PlaylistOwner {
                id: playlist.owner_id().to_string(),
                username: playlist.owner_username().to_owned(),
            },
            entry_count: playlist.track_count(),
            revision: playlist.revision(),
            created_at: playlist.created_at().to_rfc3339(),
            updated_at: playlist.updated_at().to_rfc3339(),
        }
    }
}

#[derive(Serialize, ToSchema)]
pub(crate) struct PlaylistEntryItem {
    entry_id: String,
    position: u32,
    track: TrackPageItem,
}

impl PlaylistEntryItem {
    fn from_entry(library: &LibraryService, entry: &PlaylistEntry) -> Self {
        let view = entry.track();

        Self {
            entry_id: entry.entry_id().to_string(),
            position: entry.position(),
            track: TrackPageItem::from_view(view, library.availability(view.sources())),
        }
    }
}

#[derive(Serialize, ToSchema)]
pub(crate) struct PlaylistDetailResponse {
    #[serde(flatten)]
    playlist: PlaylistItem,
    editable: bool,
    entries: Vec<PlaylistEntryItem>,
}

impl PlaylistDetailResponse {
    fn from_detail(library: &LibraryService, detail: &PlaylistDetail) -> Self {
        Self {
            playlist: PlaylistItem::from_playlist(&detail.playlist),
            editable: detail.editable,
            entries: detail
                .entries
                .iter()
                .map(|entry| PlaylistEntryItem::from_entry(library, entry))
                .collect(),
        }
    }
}

#[derive(Serialize, ToSchema)]
pub(crate) struct RevisionResponse {
    revision: i64,
}

#[derive(Deserialize, ToSchema)]
#[serde(deny_unknown_fields)]
pub(crate) struct CreateRequest {
    name: String,
    #[serde(default)]
    comment: Option<String>,
}

#[derive(Deserialize, ToSchema)]
#[serde(deny_unknown_fields)]
/// Changes to a playlist. Leave out what stays the same.
pub(crate) struct EditRequest {
    /// the revision this edit is based on; a newer one on the server is a 409
    #[serde(default)]
    revision: Option<i64>,
    #[serde(default)]
    name: Option<String>,
    /// null clears it
    #[serde(default)]
    #[schema(value_type = Option<String>)]
    comment: Option<Option<String>>,
    #[serde(default)]
    public: Option<bool>,
    /// entry ids to take out
    #[serde(default)]
    removals: Vec<String>,
    /// track ids to add at the end
    #[serde(default)]
    additions: Vec<String>,
}

impl EditRequest {
    fn metadata(
        &self,
        context: &RequestContext,
    ) -> Result<PlaylistMetadataPatch, PlaylistApiError> {
        let name = match &self.name {
            Some(name) => Some(
                Playlist::validated_name(name)
                    .map_err(|error| invalid(context, rejected(error, "name")))?,
            ),
            None => None,
        };
        let comment = match &self.comment {
            Some(comment) => CommentPatch::Set(
                Playlist::validated_comment(comment.as_deref())
                    .map_err(|error| invalid(context, rejected(error, "comment")))?,
            ),
            None => CommentPatch::Keep,
        };

        Ok(PlaylistMetadataPatch {
            name,
            comment,
            public: self.public,
        })
    }

    fn entries(&self, context: &RequestContext) -> Result<PlaylistEntryChange, PlaylistApiError> {
        let removals = self
            .removals
            .iter()
            .map(|raw| {
                raw.parse::<PlaylistEntryId>()
                    .map_err(|_| invalid_field(context, "removals"))
            })
            .collect::<Result<Vec<_>, _>>()?;
        let additions = self
            .additions
            .iter()
            .map(|raw| {
                raw.parse::<TrackId>()
                    .map_err(|_| invalid_field(context, "additions"))
            })
            .collect::<Result<Vec<_>, _>>()?;

        if removals.is_empty() && additions.is_empty() {
            return Ok(PlaylistEntryChange::Unchanged);
        }

        Ok(PlaylistEntryChange::Apply {
            removals: removals
                .into_iter()
                .map(OccurrenceSelector::Entry)
                .collect(),
            additions,
        })
    }
}

#[derive(Deserialize, ToSchema)]
#[serde(deny_unknown_fields)]
pub(crate) struct MoveRequest {
    /// the position to move the entry in front of; the length moves it to the end
    before: u32,
    #[serde(default)]
    revision: Option<i64>,
}

fn list_window(query: &RawQuery) -> Result<(u32, u32), ValidationError> {
    reject_unknown(query, LIST_PARAMETERS)?;

    Ok((offset(query)?, page_limit(query)?.get()))
}

fn playlist_id(raw: &str, context: &RequestContext) -> Result<PlaylistId, PlaylistApiError> {
    raw.parse::<PlaylistId>()
        .map_err(|_| invalid_field(context, "playlist_id"))
}

fn entry_id(raw: &str, context: &RequestContext) -> Result<PlaylistEntryId, PlaylistApiError> {
    raw.parse::<PlaylistEntryId>()
        .map_err(|_| invalid_field(context, "entry_id"))
}

async fn refusal(
    state: &PlaylistsState,
    user: uuid::Uuid,
    playlist_id: &PlaylistId,
    context: &RequestContext,
) -> PlaylistApiError {
    match state.playlists.detail(user, playlist_id).await {
        Ok(Some(detail)) if !detail.editable => forbidden(context),
        Ok(Some(_)) | Ok(None) => not_found(context),
        Err(error) => failure(context, error),
    }
}

#[utoipa::path(get, path = "/api/v1/playlists", operation_id = "listPlaylists", tag = "playlists",
    params(("offset" = Option<u32>, Query), ("limit" = Option<u32>, Query, description = "1 to 500, default 50")),
    responses((status = 200, description = "your playlists and the public ones", body = PageResponse<PlaylistItem>), (status = 401, description = "not signed in", body = ErrorBody),))]
pub(crate) async fn list(
    State(state): State<PlaylistsState>,
    Extension(context): Extension<RequestContext>,
    AuthenticatedPrincipal(principal): AuthenticatedPrincipal,
    query: RawQuery,
) -> Result<Response, PlaylistApiError> {
    let (offset, limit) = list_window(&query).map_err(|error| invalid(&context, error))?;
    let playlists = state
        .playlists
        .list(principal.user_id.as_uuid())
        .await
        .map_err(|error| failure(&context, error))?;
    let total = u32::try_from(playlists.len()).unwrap_or(u32::MAX);
    let items = playlists
        .into_iter()
        .skip(offset as usize)
        .take(limit as usize)
        .map(|playlist| PlaylistItem::from_playlist(&playlist))
        .collect();

    Ok(page_response(items, total, None))
}

#[utoipa::path(post, path = "/api/v1/playlists", operation_id = "createPlaylist", tag = "playlists", request_body = CreateRequest,
    responses((status = 201, description = "created, empty", body = PlaylistItem), (status = 400, description = "invalid_request", body = ErrorBody), (status = 401, description = "not signed in", body = ErrorBody),))]
pub(crate) async fn create(
    State(state): State<PlaylistsState>,
    Extension(context): Extension<RequestContext>,
    AuthenticatedPrincipal(principal): AuthenticatedPrincipal,
    payload: Result<Json<CreateRequest>, JsonRejection>,
) -> Result<Response, PlaylistApiError> {
    let Json(request) = payload.map_err(|error| malformed(&context, error))?;
    let name = Playlist::validated_name(&request.name)
        .map_err(|error| invalid(&context, rejected(error, "name")))?;
    let comment = Playlist::validated_comment(request.comment.as_deref())
        .map_err(|error| invalid(&context, rejected(error, "comment")))?;
    let playlist = state
        .playlists
        .create(principal.user_id.as_uuid(), &name, comment.as_deref())
        .await
        .map_err(|error| failure(&context, error))?;

    Ok((
        StatusCode::CREATED,
        Json(PlaylistItem::from_playlist(&playlist)),
    )
        .into_response())
}

#[utoipa::path(get, path = "/api/v1/playlists/{id}", operation_id = "getPlaylist", tag = "playlists", params(("id" = String, Path, description = "playlist id")),
    responses((status = 200, description = "the playlist and its tracks", body = PlaylistDetailResponse), (status = 401, description = "not signed in", body = ErrorBody), (status = 404, description = "no such playlist you can see", body = ErrorBody)))]
pub(crate) async fn detail(
    State(state): State<PlaylistsState>,
    Extension(context): Extension<RequestContext>,
    AuthenticatedPrincipal(principal): AuthenticatedPrincipal,
    Path(raw_id): Path<String>,
    query: RawQuery,
) -> Result<Json<PlaylistDetailResponse>, PlaylistApiError> {
    reject_unknown(&query, &[]).map_err(|error| invalid(&context, error))?;
    let playlist_id = playlist_id(&raw_id, &context)?;
    let detail = state
        .playlists
        .detail(principal.user_id.as_uuid(), &playlist_id)
        .await
        .map_err(|error| failure(&context, error))?
        .ok_or_else(|| not_found(&context))?;

    Ok(Json(PlaylistDetailResponse::from_detail(
        &state.library,
        &detail,
    )))
}

#[utoipa::path(patch, path = "/api/v1/playlists/{id}", operation_id = "updatePlaylist", tag = "playlists", params(("id" = String, Path, description = "playlist id")), request_body = EditRequest,
    responses((status = 200, description = "saved", body = PlaylistItem), (status = 400, description = "invalid_request", body = ErrorBody), (status = 401, description = "not signed in", body = ErrorBody),
        (status = 403, description = "not yours to edit", body = ErrorBody), (status = 404, description = "no such playlist", body = ErrorBody),
        (status = 409, description = "conflict: it changed since that revision", body = ErrorBody)))]
pub(crate) async fn update(
    State(state): State<PlaylistsState>,
    Extension(context): Extension<RequestContext>,
    AuthenticatedPrincipal(principal): AuthenticatedPrincipal,
    Path(raw_id): Path<String>,
    payload: Result<Json<EditRequest>, JsonRejection>,
) -> Result<Json<PlaylistItem>, PlaylistApiError> {
    let Json(request) = payload.map_err(|error| malformed(&context, error))?;
    let playlist_id = playlist_id(&raw_id, &context)?;
    let user = principal.user_id.as_uuid();
    let metadata = request.metadata(&context)?;
    let entries = request.entries(&context)?;
    let applied = state
        .playlists
        .write_at_revision(user, &playlist_id, request.revision, metadata, entries)
        .await
        .map_err(|error| failure(&context, error))?;

    match applied {
        Some(playlist) => Ok(Json(PlaylistItem::from_playlist(&playlist))),
        None => Err(refusal(&state, user, &playlist_id, &context).await),
    }
}

#[utoipa::path(post, path = "/api/v1/playlists/{id}/entries/{entry_id}/move", operation_id = "movePlaylistEntry", tag = "playlists",
    params(("id" = String, Path, description = "playlist id"), ("entry_id" = String, Path)), request_body = MoveRequest,
    responses((status = 200, description = "moved", body = RevisionResponse), (status = 401, description = "not signed in", body = ErrorBody), (status = 403, description = "not yours to edit", body = ErrorBody),
        (status = 404, description = "no such playlist or entry", body = ErrorBody), (status = 409, description = "conflict", body = ErrorBody)))]
pub(crate) async fn move_entry(
    State(state): State<PlaylistsState>,
    Extension(context): Extension<RequestContext>,
    AuthenticatedPrincipal(principal): AuthenticatedPrincipal,
    Path((raw_id, raw_entry_id)): Path<(String, String)>,
    payload: Result<Json<MoveRequest>, JsonRejection>,
) -> Result<Json<RevisionResponse>, PlaylistApiError> {
    let Json(request) = payload.map_err(|error| malformed(&context, error))?;
    let playlist_id = playlist_id(&raw_id, &context)?;
    let entry_id = entry_id(&raw_entry_id, &context)?;
    let user = principal.user_id.as_uuid();
    let moved = state
        .playlists
        .move_entry(
            user,
            &playlist_id,
            OccurrenceSelector::Entry(entry_id),
            MoveTarget::Before(request.before),
            request.revision,
        )
        .await
        .map_err(|error| failure(&context, error))?;
    if !moved {
        return Err(refusal(&state, user, &playlist_id, &context).await);
    }

    let detail = state
        .playlists
        .detail(user, &playlist_id)
        .await
        .map_err(|error| failure(&context, error))?
        .ok_or_else(|| not_found(&context))?;

    Ok(Json(RevisionResponse {
        revision: detail.playlist.revision(),
    }))
}

#[utoipa::path(delete, path = "/api/v1/playlists/{id}", operation_id = "deletePlaylist", tag = "playlists", params(("id" = String, Path, description = "playlist id")),
    responses((status = 204, description = "deleted"), (status = 401, description = "not signed in", body = ErrorBody), (status = 403, description = "not yours", body = ErrorBody), (status = 404, description = "no such playlist", body = ErrorBody)))]
pub(crate) async fn remove(
    State(state): State<PlaylistsState>,
    Extension(context): Extension<RequestContext>,
    AuthenticatedPrincipal(principal): AuthenticatedPrincipal,
    Path(raw_id): Path<String>,
) -> Result<StatusCode, PlaylistApiError> {
    let playlist_id = playlist_id(&raw_id, &context)?;
    let user = principal.user_id.as_uuid();
    let deleted = state
        .playlists
        .delete(user, &playlist_id)
        .await
        .map_err(|error| failure(&context, error))?;
    if !deleted {
        return Err(refusal(&state, user, &playlist_id, &context).await);
    }

    Ok(StatusCode::NO_CONTENT)
}

#[derive(Serialize, ToSchema)]
pub(crate) struct DiscoverablePlaylistItem {
    id: String,
    name: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    comment: Option<String>,
    #[schema(value_type = ManagedKindParam)]
    kind: &'static str,
    template_key: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    naming_group: Option<String>,
    tags: Vec<String>,
    public: bool,
    readonly: bool,
    owner: PlaylistOwner,
    entry_count: u32,
    subscribed: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    last_refreshed_at: Option<String>,
    next_refresh_at: String,
}

impl From<DiscoverablePlaylist> for DiscoverablePlaylistItem {
    fn from(value: DiscoverablePlaylist) -> Self {
        Self {
            id: value.playlist_id.to_string(),
            name: value.name,
            comment: value.comment,
            kind: value.kind.as_str(),
            template_key: value.template_key,
            naming_group: value.naming_group,
            tags: value.tags,
            public: value.public,
            readonly: value.readonly,
            owner: PlaylistOwner {
                id: value.owner_id.to_string(),
                username: value.owner_username,
            },
            entry_count: value.entry_count,
            subscribed: value.subscribed,
            last_refreshed_at: value.last_refreshed_at.map(|ts| ts.to_rfc3339()),
            next_refresh_at: value.next_refresh_at.to_rfc3339(),
        }
    }
}

/// The kinds of managed playlist.
#[derive(ToSchema)]
#[schema(rename_all = "snake_case")]
#[allow(dead_code)]
pub(crate) enum ManagedKindParam {
    EditorialChart,
    EditorialMood,
    Algotorial,
    DailyMix,
    Daylist,
    DiscoverWeekly,
    OnRepeat,
    Prompt,
}

#[derive(Deserialize, ToSchema)]
#[serde(deny_unknown_fields)]
pub(crate) struct GenerateRequest {
    prompt: String,
    #[serde(default)]
    name: Option<String>,
    #[serde(default)]
    cadence_seconds: Option<u64>,
    #[serde(default)]
    max_tracks: Option<u16>,
}

#[derive(Serialize, ToSchema)]
pub(crate) struct GenerateResponse {
    id: String,
    name: String,
    kind: &'static str,
    prompt: String,
    cadence_seconds: u64,
    max_tracks: u16,
    status: &'static str,
}

#[derive(Deserialize, Default, ToSchema)]
#[serde(deny_unknown_fields)]
pub(crate) struct ForkRequest {
    #[serde(default)]
    name: Option<String>,
}

#[derive(Serialize, ToSchema)]
pub(crate) struct RefreshTriggeredResponse {
    playlist_id: String,
    queued: bool,
}

#[derive(Serialize, ToSchema)]
pub(crate) struct SubscriptionResponse {
    playlist_id: String,
    subscribed: bool,
}

fn parse_discover_filter(query: &RawQuery) -> Result<DiscoverFilter, ValidationError> {
    reject_unknown(query, DISCOVER_PARAMETERS)?;
    let offset = offset(query)?;
    let limit = page_limit(query)?.get();
    let kind = match query.get("kind") {
        Some(raw) => Some(
            ManagedPlaylistKind::parse(raw.trim())
                .ok_or(ValidationError::Invalid { field: "kind" })?,
        ),
        None => None,
    };
    let subscribed = match query.get("subscribed") {
        Some(raw) => match raw.trim().to_ascii_lowercase().as_str() {
            "true" => Some(true),
            "false" => Some(false),
            _ => {
                return Err(ValidationError::Invalid {
                    field: "subscribed",
                });
            }
        },
        None => None,
    };
    Ok(DiscoverFilter {
        query: query.get("q").map(str::to_owned),
        kind,
        subscribed,
        limit,
        offset,
    })
}

fn parse_fork_request(body: &[u8]) -> Result<Option<String>, ValidationError> {
    if body.iter().all(|b| b.is_ascii_whitespace()) {
        return Ok(None);
    }
    let parsed: ForkRequest =
        serde_json::from_slice(body).map_err(|_| ValidationError::Invalid { field: "name" })?;
    match parsed.name {
        Some(raw) => Playlist::validated_name(&raw)
            .map(Some)
            .map_err(|error| rejected(error, "name")),
        None => Ok(None),
    }
}

#[utoipa::path(get, path = "/api/v1/playlists/discover", operation_id = "discoverPlaylists", tag = "playlists",
    description = "the managed playlists you can follow: mixes, charts, moods, prompts",
    params(("q" = Option<String>, Query), ("kind" = Option<ManagedKindParam>, Query), ("subscribed" = Option<bool>, Query),
        ("offset" = Option<u32>, Query), ("limit" = Option<u32>, Query)),
    responses((status = 200, description = "a page of managed playlists", body = PageResponse<DiscoverablePlaylistItem>), (status = 401, description = "not signed in", body = ErrorBody),
        (status = 503, description = "playlists_unavailable", body = ErrorBody)))]
pub(crate) async fn discover(
    State(state): State<PlaylistsState>,
    Extension(context): Extension<RequestContext>,
    AuthenticatedPrincipal(principal): AuthenticatedPrincipal,
    query: RawQuery,
) -> Result<Response, PlaylistApiError> {
    let filter = parse_discover_filter(&query).map_err(|error| invalid(&context, error))?;
    let managed = managed_service(&state, &context)?;
    let (items, total) = managed
        .discover(principal.user_id.as_uuid(), &filter)
        .await
        .map_err(|error| control_failure(&context, error))?;
    let mapped: Vec<DiscoverablePlaylistItem> = items.into_iter().map(Into::into).collect();
    Ok(page_response(mapped, total, None))
}

#[utoipa::path(post, path = "/api/v1/playlists/generate", operation_id = "generatePlaylist", tag = "playlists",
    description = "a playlist built from a prompt, refreshed on a cadence. it fills in the background", request_body = GenerateRequest,
    responses((status = 202, description = "queued", body = GenerateResponse), (status = 400, description = "invalid_request", body = ErrorBody), (status = 401, description = "not signed in", body = ErrorBody),
        (status = 503, description = "playlists_unavailable", body = ErrorBody)))]
pub(crate) async fn generate(
    State(state): State<PlaylistsState>,
    Extension(context): Extension<RequestContext>,
    AuthenticatedPrincipal(principal): AuthenticatedPrincipal,
    payload: Result<Json<GenerateRequest>, JsonRejection>,
) -> Result<Response, PlaylistApiError> {
    let Json(request) = payload.map_err(|error| malformed(&context, error))?;
    let managed = managed_service(&state, &context)?;
    let created = managed
        .generate_prompt_playlist(
            principal.user_id.as_uuid(),
            GeneratePromptInput {
                prompt: request.prompt,
                name: request.name,
                cadence_seconds: request.cadence_seconds,
                max_tracks: request.max_tracks,
            },
        )
        .await
        .map_err(|error| control_failure(&context, error))?;

    Ok((
        StatusCode::ACCEPTED,
        Json(GenerateResponse {
            id: created.playlist_id.to_string(),
            name: created.name,
            kind: "prompt",
            prompt: created.prompt,
            cadence_seconds: created.cadence_seconds,
            max_tracks: created.max_tracks,
            status: "queued",
        }),
    )
        .into_response())
}

#[utoipa::path(post, path = "/api/v1/playlists/{id}/fork", operation_id = "forkPlaylist", tag = "playlists",
    description = "an editable copy of a playlist, yours", params(("id" = String, Path, description = "playlist id")), request_body(content = ForkRequest, description = "optional"),
    responses((status = 201, description = "the copy", body = PlaylistDetailResponse), (status = 401, description = "not signed in", body = ErrorBody), (status = 404, description = "no such playlist", body = ErrorBody)))]
pub(crate) async fn fork(
    State(state): State<PlaylistsState>,
    Extension(context): Extension<RequestContext>,
    AuthenticatedPrincipal(principal): AuthenticatedPrincipal,
    Path(raw_id): Path<String>,
    body: Bytes,
) -> Result<Response, PlaylistApiError> {
    let source_id = playlist_id(&raw_id, &context)?;
    let custom_name = parse_fork_request(&body).map_err(|error| invalid(&context, error))?;
    let detail = state
        .playlists
        .fork(
            principal.user_id.as_uuid(),
            &source_id,
            custom_name.as_deref(),
        )
        .await
        .map_err(|error| failure(&context, error))?
        .ok_or_else(|| not_found(&context))?;

    Ok((
        StatusCode::CREATED,
        Json(PlaylistDetailResponse::from_detail(&state.library, &detail)),
    )
        .into_response())
}

#[utoipa::path(post, path = "/api/v1/playlists/{id}/refresh", operation_id = "refreshPlaylist", tag = "playlists", params(("id" = String, Path, description = "playlist id")),
    responses((status = 202, description = "refresh queued", body = RefreshTriggeredResponse), (status = 401, description = "not signed in", body = ErrorBody), (status = 404, description = "no such managed playlist", body = ErrorBody)))]
pub(crate) async fn refresh(
    State(state): State<PlaylistsState>,
    Extension(context): Extension<RequestContext>,
    AuthenticatedPrincipal(principal): AuthenticatedPrincipal,
    Path(raw_id): Path<String>,
) -> Result<Response, PlaylistApiError> {
    let id = playlist_id(&raw_id, &context)?;
    let managed = managed_service(&state, &context)?;
    let queued = managed
        .trigger_refresh(&principal, &id)
        .await
        .map_err(|error| control_failure(&context, error))?;

    Ok((
        StatusCode::ACCEPTED,
        Json(RefreshTriggeredResponse {
            playlist_id: id.to_string(),
            queued,
        }),
    )
        .into_response())
}

#[utoipa::path(put, path = "/api/v1/playlists/{id}/subscription", operation_id = "subscribePlaylist", tag = "playlists", params(("id" = String, Path, description = "playlist id")),
    responses((status = 200, description = "following", body = SubscriptionResponse), (status = 401, description = "not signed in", body = ErrorBody), (status = 404, description = "no such managed playlist", body = ErrorBody)))]
pub(crate) async fn subscribe(
    State(state): State<PlaylistsState>,
    Extension(context): Extension<RequestContext>,
    AuthenticatedPrincipal(principal): AuthenticatedPrincipal,
    Path(raw_id): Path<String>,
) -> Result<Json<SubscriptionResponse>, PlaylistApiError> {
    set_subscription(state, context, principal, raw_id, true).await
}

#[utoipa::path(delete, path = "/api/v1/playlists/{id}/subscription", operation_id = "unsubscribePlaylist", tag = "playlists", params(("id" = String, Path, description = "playlist id")),
    responses((status = 200, description = "not following", body = SubscriptionResponse), (status = 401, description = "not signed in", body = ErrorBody), (status = 404, description = "no such managed playlist", body = ErrorBody)))]
pub(crate) async fn unsubscribe(
    State(state): State<PlaylistsState>,
    Extension(context): Extension<RequestContext>,
    AuthenticatedPrincipal(principal): AuthenticatedPrincipal,
    Path(raw_id): Path<String>,
) -> Result<Json<SubscriptionResponse>, PlaylistApiError> {
    set_subscription(state, context, principal, raw_id, false).await
}

async fn set_subscription(
    state: PlaylistsState,
    context: RequestContext,
    principal: whio::auth::users::domain::Principal,
    raw_id: String,
    subscribed: bool,
) -> Result<Json<SubscriptionResponse>, PlaylistApiError> {
    let id = playlist_id(&raw_id, &context)?;
    let managed = managed_service(&state, &context)?;
    let state_flag = managed
        .set_subscription(principal.user_id.as_uuid(), &id, subscribed)
        .await
        .map_err(|error| control_failure(&context, error))?;

    Ok(Json(SubscriptionResponse {
        playlist_id: id.to_string(),
        subscribed: state_flag,
    }))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn discover_filter_validates_kind_and_subscribed() {
        let q = RawQuery::parse("q=gym&kind=prompt&subscribed=true&limit=10&offset=5");
        let filter = parse_discover_filter(&q).unwrap();
        assert_eq!(filter.query.as_deref(), Some("gym"));
        assert_eq!(filter.kind, Some(ManagedPlaylistKind::Prompt));
        assert_eq!(filter.subscribed, Some(true));
        assert_eq!(filter.limit, 10);
        assert_eq!(filter.offset, 5);

        assert!(parse_discover_filter(&RawQuery::parse("kind=bogus")).is_err());
        assert!(parse_discover_filter(&RawQuery::parse("subscribed=maybe")).is_err());
        assert!(parse_discover_filter(&RawQuery::parse("unknown=1")).is_err());
    }

    #[test]
    fn fork_request_accepts_empty_body_or_custom_name() {
        assert_eq!(parse_fork_request(b"").unwrap(), None);
        assert_eq!(parse_fork_request(b"   ").unwrap(), None);
        assert_eq!(parse_fork_request(b"{}").unwrap(), None);
        assert_eq!(
            parse_fork_request(br#"{"name":"My Editable Mix"}"#).unwrap(),
            Some("My Editable Mix".to_owned())
        );
        assert!(parse_fork_request(br#"{"name":"   "}"#).is_err());
        assert!(parse_fork_request(b"not json").is_err());
    }
}
