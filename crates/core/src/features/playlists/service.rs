use std::collections::HashMap;
use std::sync::Arc;

use thiserror::Error;
use uuid::Uuid;

use crate::features::auth::users::domain::{Principal, UserId};
use crate::features::music_library::{
    catalogue::{CatalogueError, LibraryService},
    domain::{PlaylistId, SortDirection, TrackId, TrackView},
    storage::contracts::TrackRepositoryError,
};
use crate::features::playlists::{
    CommentPatch, MoveTarget, OccurrenceSelector, Playlist, PlaylistEntryChange,
    PlaylistEntryError, PlaylistEntryId, PlaylistMetadataPatch, PlaylistOccurrence, PlaylistOrder,
    PlaylistSearch, PlaylistStore, PlaylistWrite, PlaylistWriteOutcome,
};

#[derive(Debug, Error)]
pub enum PlaylistError {
    #[error("playlists are not configured")]
    Disabled,

    #[error("playlist repository failed")]
    Repository(#[source] TrackRepositoryError),

    #[error("playlist entries could not be read")]
    Library(#[source] CatalogueError),

    #[error("playlist has revision {current_revision}, not the requested revision")]
    Conflict { current_revision: i64 },

    #[error("playlist entry was not applied")]
    Entry(#[source] PlaylistEntryError),

    #[error("only an admin may transfer playlist ownership")]
    Forbidden,

    #[error("managed playlist is read-only")]
    Readonly,

    #[error("playlist was not found")]
    NotFound,
}

#[derive(Clone, Copy)]
enum EditCaller<'a> {
    Owner(Uuid),
    Principal(&'a Principal),
}

impl EditCaller<'_> {
    fn caller_uuid(&self) -> Uuid {
        match self {
            Self::Owner(owner) => *owner,
            Self::Principal(principal) => principal.user_id.as_uuid(),
        }
    }

    fn is_admin(&self) -> bool {
        match self {
            Self::Owner(_) => false,
            Self::Principal(principal) => principal.is_admin(),
        }
    }

    fn may_edit(&self, playlist: &Playlist) -> bool {
        if playlist.is_readonly() {
            return false;
        }

        playlist.owner_id() == self.caller_uuid() || self.is_admin()
    }
}

pub struct PlaylistDetail {
    pub playlist: Playlist,
    pub entries: Vec<PlaylistEntry>,
    pub editable: bool,
}

pub struct PlaylistEntry {
    entry_id: PlaylistEntryId,
    position: u32,
    track: TrackView,
}

impl PlaylistEntry {
    pub fn new(entry_id: PlaylistEntryId, position: u32, track: TrackView) -> Self {
        Self {
            entry_id,
            position,
            track,
        }
    }

    pub fn entry_id(&self) -> &PlaylistEntryId {
        &self.entry_id
    }

    pub fn position(&self) -> u32 {
        self.position
    }

    pub fn track(&self) -> &TrackView {
        &self.track
    }
}

pub struct PlaylistEdit<'a> {
    pub name: Option<&'a str>,
    pub comment: Option<&'a str>,
    pub public: Option<bool>,
    pub additions: &'a [TrackId],
    pub removals: Vec<usize>,
}

pub struct PlaylistService {
    store: Option<Arc<dyn PlaylistStore>>,
    library: Arc<LibraryService>,
}

impl PlaylistService {
    pub fn new(store: Arc<dyn PlaylistStore>, library: Arc<LibraryService>) -> Self {
        Self {
            store: Some(store),
            library,
        }
    }

    pub fn disabled(library: Arc<LibraryService>) -> Self {
        Self {
            store: None,
            library,
        }
    }

    pub async fn list(&self, principal: Uuid) -> Result<Vec<Playlist>, PlaylistError> {
        self.list_ordered(principal, PlaylistOrder::Name, SortDirection::Ascending)
            .await
    }

    pub async fn list_ordered(
        &self,
        principal: Uuid,
        order: PlaylistOrder,
        direction: SortDirection,
    ) -> Result<Vec<Playlist>, PlaylistError> {
        self.search_ordered(principal, None, order, direction).await
    }

    /// Visible playlists, optionally narrowed to those matching `search`.
    pub async fn search_ordered(
        &self,
        principal: Uuid,
        search: Option<&PlaylistSearch>,
        order: PlaylistOrder,
        direction: SortDirection,
    ) -> Result<Vec<Playlist>, PlaylistError> {
        let store = self.store()?;
        let mut playlists = match search {
            Some(search) => store.search_playlists(principal, search).await,
            None => store.list_playlists(principal).await,
        }
        .map_err(PlaylistError::Repository)?;
        playlists.sort_by(|left, right| compare_playlists(left, right, order, direction));

        Ok(playlists)
    }

    pub async fn detail(
        &self,
        principal: Uuid,
        playlist_id: &PlaylistId,
    ) -> Result<Option<PlaylistDetail>, PlaylistError> {
        let store = self.store()?;
        let Some(playlist) = self.visible_playlist(principal, playlist_id).await? else {
            return Ok(None);
        };
        let editable = Self::editable_by(principal, &playlist);

        let occurrences = store
            .playlist_occurrences(playlist_id)
            .await
            .map_err(PlaylistError::Repository)?;
        let track_ids = occurrences
            .iter()
            .map(|occurrence| occurrence.track_id().clone())
            .collect::<Vec<_>>();
        let views = self
            .library
            .track_views(&track_ids, Some(&principal))
            .await
            .map_err(PlaylistError::Library)?;
        let views = views
            .into_iter()
            .map(|view| (view.track().id().clone(), view))
            .collect::<HashMap<_, _>>();
        let mut entries = Vec::with_capacity(occurrences.len());
        for occurrence in &occurrences {
            let Some(view) = views.get(occurrence.track_id()) else {
                continue;
            };
            entries.push(PlaylistEntry::new(
                occurrence.entry_id().clone(),
                occurrence.position(),
                view.clone(),
            ));
        }

        Ok(Some(PlaylistDetail {
            playlist,
            entries,
            editable,
        }))
    }

    pub async fn entries(
        &self,
        principal: Uuid,
        playlist_id: &PlaylistId,
    ) -> Result<Option<Vec<PlaylistOccurrence>>, PlaylistError> {
        let store = self.store()?;
        if self
            .visible_playlist(principal, playlist_id)
            .await?
            .is_none()
        {
            return Ok(None);
        }

        store
            .playlist_occurrences(playlist_id)
            .await
            .map(Some)
            .map_err(PlaylistError::Repository)
    }

    pub async fn create(
        &self,
        principal: Uuid,
        name: &str,
        comment: Option<&str>,
    ) -> Result<Playlist, PlaylistError> {
        self.store()?
            .create_playlist(principal, name, comment)
            .await
            .map_err(PlaylistError::Repository)
    }

    pub async fn update(
        &self,
        principal: Uuid,
        playlist_id: &PlaylistId,
        name: &str,
        comment: Option<&str>,
        public: bool,
    ) -> Result<Option<Playlist>, PlaylistError> {
        let write = PlaylistWrite {
            principal,
            playlist_id: playlist_id.clone(),
            expected_revision: None,
            metadata: PlaylistMetadataPatch {
                name: Some(name.to_owned()),
                comment: CommentPatch::Set(comment.map(str::to_owned)),
                public: Some(public),
            },
            entries: PlaylistEntryChange::Unchanged,
        };

        applied(self.write_as(EditCaller::Owner(principal), write).await?)
    }

    pub async fn delete(
        &self,
        principal: Uuid,
        playlist_id: &PlaylistId,
    ) -> Result<bool, PlaylistError> {
        let store = self.store()?;
        if let Some(current) = store
            .find_playlist(playlist_id)
            .await
            .map_err(PlaylistError::Repository)?
            && current.is_readonly()
            && Self::visible_to(principal, &current)
        {
            return Err(PlaylistError::Readonly);
        }

        store
            .delete_playlist(principal, playlist_id)
            .await
            .map_err(PlaylistError::Repository)
    }

    pub async fn add_track(
        &self,
        principal: Uuid,
        playlist_id: &PlaylistId,
        track_id: &TrackId,
    ) -> Result<bool, PlaylistError> {
        let write = PlaylistWrite {
            principal,
            playlist_id: playlist_id.clone(),
            expected_revision: None,
            metadata: PlaylistMetadataPatch::default(),
            entries: PlaylistEntryChange::Apply {
                removals: Vec::new(),
                additions: vec![track_id.clone()],
            },
        };

        Ok(applied(self.write_as(EditCaller::Owner(principal), write).await?)?.is_some())
    }

    pub async fn edit(
        &self,
        principal: Uuid,
        playlist_id: &PlaylistId,
        edit: PlaylistEdit<'_>,
    ) -> Result<bool, PlaylistError> {
        self.edit_at_revision(principal, playlist_id, None, edit)
            .await
    }

    pub async fn edit_at_revision(
        &self,
        principal: Uuid,
        playlist_id: &PlaylistId,
        revision: Option<i64>,
        edit: PlaylistEdit<'_>,
    ) -> Result<bool, PlaylistError> {
        let write = PlaylistWrite {
            principal,
            playlist_id: playlist_id.clone(),
            expected_revision: revision,
            metadata: PlaylistMetadataPatch {
                name: edit.name.map(str::to_owned),
                comment: match edit.comment {
                    Some(comment) => CommentPatch::Set(Some(comment.to_owned())),
                    None => CommentPatch::Keep,
                },
                public: edit.public,
            },
            entries: PlaylistEntryChange::Apply {
                removals: edit
                    .removals
                    .iter()
                    .map(|index| {
                        OccurrenceSelector::Index(u32::try_from(*index).unwrap_or(u32::MAX))
                    })
                    .collect(),
                additions: edit.additions.to_vec(),
            },
        };

        Ok(applied(self.write_as(EditCaller::Owner(principal), write).await?)?.is_some())
    }

    pub async fn write_at_revision(
        &self,
        principal: Uuid,
        playlist_id: &PlaylistId,
        expected_revision: Option<i64>,
        metadata: PlaylistMetadataPatch,
        entries: PlaylistEntryChange,
    ) -> Result<Option<Playlist>, PlaylistError> {
        let write = PlaylistWrite {
            principal,
            playlist_id: playlist_id.clone(),
            expected_revision,
            metadata,
            entries,
        };

        applied(self.write_as(EditCaller::Owner(principal), write).await?)
    }

    pub async fn write_at_revision_as(
        &self,
        caller: &Principal,
        playlist_id: &PlaylistId,
        expected_revision: Option<i64>,
        metadata: PlaylistMetadataPatch,
        entries: PlaylistEntryChange,
    ) -> Result<Option<Playlist>, PlaylistError> {
        let write = PlaylistWrite {
            principal: caller.user_id.as_uuid(),
            playlist_id: playlist_id.clone(),
            expected_revision,
            metadata,
            entries,
        };

        applied(self.write_as(EditCaller::Principal(caller), write).await?)
    }

    pub async fn transfer_owner(
        &self,
        caller: &Principal,
        playlist_id: &PlaylistId,
        new_owner: UserId,
    ) -> Result<Playlist, PlaylistError> {
        if !caller.is_admin() {
            return Err(PlaylistError::Forbidden);
        }

        let store = self.store()?;
        let Some(current) = store
            .find_playlist(playlist_id)
            .await
            .map_err(PlaylistError::Repository)?
        else {
            return Err(PlaylistError::NotFound);
        };
        if current.is_readonly() {
            return Err(PlaylistError::Readonly);
        }
        if current.owner_id() == new_owner.as_uuid() {
            return Ok(current);
        }
        if !store
            .transfer_playlist_owner(playlist_id, new_owner.as_uuid())
            .await
            .map_err(PlaylistError::Repository)?
        {
            return Err(PlaylistError::NotFound);
        }

        store
            .find_playlist(playlist_id)
            .await
            .map_err(PlaylistError::Repository)?
            .ok_or(PlaylistError::NotFound)
    }

    pub async fn move_entry(
        &self,
        principal: Uuid,
        playlist_id: &PlaylistId,
        selector: OccurrenceSelector,
        target: MoveTarget,
        revision: Option<i64>,
    ) -> Result<bool, PlaylistError> {
        let write = PlaylistWrite {
            principal,
            playlist_id: playlist_id.clone(),
            expected_revision: revision,
            metadata: PlaylistMetadataPatch::default(),
            entries: PlaylistEntryChange::Move { selector, target },
        };

        Ok(applied(self.write_as(EditCaller::Owner(principal), write).await?)?.is_some())
    }

    pub async fn create_or_append(
        &self,
        principal: Uuid,
        playlist_id: Option<PlaylistId>,
        name: &str,
        additions: &[TrackId],
    ) -> Result<Option<PlaylistDetail>, PlaylistError> {
        let playlist_id = match playlist_id {
            Some(playlist_id) => {
                let write = PlaylistWrite {
                    principal,
                    playlist_id: playlist_id.clone(),
                    expected_revision: None,
                    metadata: PlaylistMetadataPatch {
                        name: (!name.is_empty()).then(|| name.to_owned()),
                        comment: CommentPatch::Keep,
                        public: None,
                    },
                    entries: PlaylistEntryChange::Replace(additions.to_vec()),
                };
                if applied(self.write_as(EditCaller::Owner(principal), write).await?)?.is_none() {
                    return Ok(None);
                }

                playlist_id
            }
            None => {
                let playlist = self.create(principal, name, None).await?;
                if !additions.is_empty() {
                    let write = PlaylistWrite {
                        principal,
                        playlist_id: playlist.id().clone(),
                        expected_revision: None,
                        metadata: PlaylistMetadataPatch::default(),
                        entries: PlaylistEntryChange::Apply {
                            removals: Vec::new(),
                            additions: additions.to_vec(),
                        },
                    };
                    applied(self.write_as(EditCaller::Owner(principal), write).await?)?;
                }

                playlist.id().clone()
            }
        };

        self.detail(principal, &playlist_id).await
    }

    pub async fn fork(
        &self,
        principal: Uuid,
        source_id: &PlaylistId,
        name: Option<&str>,
    ) -> Result<Option<PlaylistDetail>, PlaylistError> {
        let store = self.store()?;
        let Some(source) = self.visible_playlist(principal, source_id).await? else {
            return Ok(None);
        };
        let occurrences = store
            .playlist_occurrences(source_id)
            .await
            .map_err(PlaylistError::Repository)?;
        let track_ids: Vec<TrackId> = occurrences
            .into_iter()
            .map(|entry| entry.track_id().clone())
            .collect();
        let target_name = name.unwrap_or(source.name());
        let created = store
            .create_playlist(principal, target_name, source.comment())
            .await
            .map_err(PlaylistError::Repository)?;
        if !track_ids.is_empty() {
            applied(
                store
                    .write_playlist(PlaylistWrite {
                        principal,
                        playlist_id: created.id().clone(),
                        expected_revision: None,
                        metadata: PlaylistMetadataPatch::default(),
                        entries: PlaylistEntryChange::Replace(track_ids),
                    })
                    .await
                    .map_err(PlaylistError::Repository)?,
            )?;
        }

        self.detail(principal, created.id()).await
    }

    fn visible_to(principal: Uuid, playlist: &Playlist) -> bool {
        playlist.owner_id() == principal || playlist.is_public()
    }

    fn editable_by(principal: Uuid, playlist: &Playlist) -> bool {
        EditCaller::Owner(principal).may_edit(playlist)
    }

    async fn visible_playlist(
        &self,
        principal: Uuid,
        playlist_id: &PlaylistId,
    ) -> Result<Option<Playlist>, PlaylistError> {
        let found = self
            .store()?
            .find_playlist(playlist_id)
            .await
            .map_err(PlaylistError::Repository)?;

        Ok(found.filter(|playlist| Self::visible_to(principal, playlist)))
    }

    async fn write_as(
        &self,
        caller: EditCaller<'_>,
        write: PlaylistWrite,
    ) -> Result<PlaylistWriteOutcome, PlaylistError> {
        let store = self.store()?;
        let Some(current) = store
            .find_playlist(&write.playlist_id)
            .await
            .map_err(PlaylistError::Repository)?
        else {
            return Ok(PlaylistWriteOutcome::Missing);
        };
        if current.is_readonly() {
            if Self::visible_to(caller.caller_uuid(), &current) || caller.is_admin() {
                return Err(PlaylistError::Readonly);
            }
            return Ok(PlaylistWriteOutcome::Missing);
        }
        if !caller.may_edit(&current) {
            return Ok(PlaylistWriteOutcome::Missing);
        }

        store
            .write_playlist(PlaylistWrite {
                principal: current.owner_id(),
                ..write
            })
            .await
            .map_err(PlaylistError::Repository)
    }

    fn store(&self) -> Result<&Arc<dyn PlaylistStore>, PlaylistError> {
        self.store.as_ref().ok_or(PlaylistError::Disabled)
    }
}

fn compare_playlists(
    left: &Playlist,
    right: &Playlist,
    order: PlaylistOrder,
    direction: SortDirection,
) -> std::cmp::Ordering {
    let primary = match order {
        PlaylistOrder::Name => left.name().to_lowercase().cmp(&right.name().to_lowercase()),
        PlaylistOrder::UpdatedAt => left.updated_at().cmp(&right.updated_at()),
        PlaylistOrder::Duration => left.duration_ms().cmp(&right.duration_ms()),
        PlaylistOrder::Owner => left
            .owner_username()
            .to_lowercase()
            .cmp(&right.owner_username().to_lowercase()),
        PlaylistOrder::Public => left.is_public().cmp(&right.is_public()),
        PlaylistOrder::TrackCount => left.track_count().cmp(&right.track_count()),
    };
    let primary = match direction {
        SortDirection::Ascending => primary,
        SortDirection::Descending => primary.reverse(),
    };

    primary.then_with(|| left.id().as_uuid().cmp(right.id().as_uuid()))
}

fn applied(outcome: PlaylistWriteOutcome) -> Result<Option<Playlist>, PlaylistError> {
    match outcome {
        PlaylistWriteOutcome::Applied(playlist) => Ok(Some(playlist)),
        PlaylistWriteOutcome::Missing => Ok(None),
        PlaylistWriteOutcome::RevisionConflict { current_revision } => {
            Err(PlaylistError::Conflict { current_revision })
        }
        PlaylistWriteOutcome::Rejected(error) => Err(PlaylistError::Entry(error)),
    }
}
