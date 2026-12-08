use std::sync::Arc;

use crate::{
    facades::{PlaylistNaming, SourceTags},
    features::{
        discovery::DiscoveryService,
        music_library::{
            artwork::ArtworkService,
            catalogue::{CompletionService, LibraryService, SearchService},
            library::{LibraryRegistry, ScanService},
            library_state::LibraryStateService,
        },
        playback::{ClientFormats, PlaybackActivityService, StreamingService, TranscodeSigner},
        playlists::PlaylistService,
        queue::RestoreQueueService,
    },
};
use whio_auth::{app_logins::FacadeCredentialService, users::service::UserDirectory};

/// Only public application operations needed by the Subsonic protocol.
#[derive(Clone)]
pub struct SubsonicState {
    pub(crate) credential: Arc<UserDirectory>,
    pub(crate) facades: Arc<FacadeCredentialService>,
    pub(crate) search: Arc<SearchService>,
    pub(crate) library: Arc<LibraryService>,
    pub(crate) libraries: Arc<LibraryRegistry>,
    pub(crate) completion: Arc<CompletionService>,
    pub(crate) playlists: Arc<PlaylistService>,
    pub(crate) queue: Arc<RestoreQueueService>,
    pub(crate) artwork: Arc<ArtworkService>,
    pub(crate) library_state: Arc<LibraryStateService>,
    pub(crate) activity: Arc<PlaybackActivityService>,
    pub(crate) scanner: Arc<ScanService>,
    pub(crate) streaming: Arc<StreamingService>,
    pub(crate) discovery: Option<Arc<DiscoveryService>>,
    pub(crate) metadata: Option<Arc<crate::features::metadata::MetadataService>>,
    pub(crate) source_tags: SourceTags,
    pub(crate) playlist_naming: PlaylistNaming,
    pub(crate) client_formats: ClientFormats,
    pub(crate) transcode_signer: Arc<TranscodeSigner>,
}

impl SubsonicState {
    pub(crate) fn credential(&self) -> &UserDirectory {
        &self.credential
    }
    pub(crate) fn facades(&self) -> &FacadeCredentialService {
        &self.facades
    }
    pub(crate) fn search(&self) -> &SearchService {
        &self.search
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
    pub(crate) fn queue(&self) -> &RestoreQueueService {
        &self.queue
    }
    pub(crate) fn artwork(&self) -> &ArtworkService {
        &self.artwork
    }
    pub(crate) fn library_state(&self) -> &LibraryStateService {
        &self.library_state
    }
    pub(crate) fn activity(&self) -> &PlaybackActivityService {
        &self.activity
    }
    pub(crate) fn scanner(&self) -> &ScanService {
        &self.scanner
    }
    pub(crate) fn streaming(&self) -> &StreamingService {
        &self.streaming
    }
    pub(crate) fn source_tags(&self) -> SourceTags {
        self.source_tags
    }
    pub(crate) fn playlist_naming(&self) -> PlaylistNaming {
        self.playlist_naming
    }
    pub(crate) fn client_formats(&self) -> &ClientFormats {
        &self.client_formats
    }
    pub(crate) fn transcode_signer(&self) -> &TranscodeSigner {
        &self.transcode_signer
    }
    pub fn discovery(&self) -> Option<&Arc<DiscoveryService>> {
        self.discovery.as_ref()
    }
    pub(crate) fn metadata(&self) -> Option<&crate::features::metadata::MetadataService> {
        self.metadata.as_deref()
    }
}
