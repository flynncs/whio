use std::sync::Arc;

use crate::{
    facades::{PlaylistNaming, SourceTags},
    features::{
        identity::service::CredentialService,
        managed_playlists::editorial::EditorialCatalogue,
        music_library::{
            catalogue::{CompletionService, LibraryService},
            library::LibraryRegistry,
            playlists::PlaylistService,
            queue::RestoreQueueService,
        },
    },
};

#[derive(Clone)]
pub(crate) struct NavidromeState {
    pub(crate) credential: Arc<CredentialService>,
    pub(crate) library: Arc<LibraryService>,
    pub(crate) libraries: Arc<LibraryRegistry>,
    pub(crate) completion: Arc<CompletionService>,
    pub(crate) playlists: Arc<PlaylistService>,
    pub(crate) editorial: Option<Arc<dyn EditorialCatalogue>>,
    pub(crate) source_tags: SourceTags,
    pub(crate) playlist_naming: PlaylistNaming,
}

impl NavidromeState {
    pub(crate) fn credential(&self) -> &CredentialService {
        &self.credential
    }
    pub(crate) fn library(&self) -> &LibraryService {
        &self.library
    }
    pub(crate) fn libraries(&self) -> &LibraryRegistry {
        &self.libraries
    }
    pub(crate) fn completion(&self) -> &CompletionService {
        &self.completion
    }
    pub(crate) fn playlists(&self) -> &PlaylistService {
        &self.playlists
    }
    pub(crate) fn editorial(&self) -> Option<&dyn EditorialCatalogue> {
        self.editorial.as_deref()
    }
    pub(crate) fn source_tags(&self) -> SourceTags {
        self.source_tags
    }
    pub(crate) fn playlist_naming(&self) -> PlaylistNaming {
        self.playlist_naming
    }
}

#[derive(Clone)]
pub(crate) struct NavidromeQueueState {
    pub(crate) navidrome: NavidromeState,
    pub(crate) queue: Arc<RestoreQueueService>,
}

impl NavidromeQueueState {
    pub(crate) fn navidrome(&self) -> &NavidromeState {
        &self.navidrome
    }
    pub(crate) fn queue(&self) -> &RestoreQueueService {
        &self.queue
    }
}
