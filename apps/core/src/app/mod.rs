mod acquisition;
pub mod cli;
mod config;
pub(crate) mod playlists;
mod startup;
pub use startup::run;

pub mod database;
pub(crate) mod http;
pub mod worker;

use std::sync::Arc;

use axum::{Router, extract::FromRef};

use crate::{
    facades::{PlaylistNaming, SourceTags},
    features::facade_access::FacadeCredentialService,
    features::identity::destinations::DestinationService,
    features::identity::service::UserDirectory,
    features::managed_playlists::editorial::EditorialCatalogue,
    features::metadata::MetadataService,
    features::music_library::artwork::ArtworkService,
    features::music_library::catalogue::{CompletionService, LibraryService, SearchService},
    features::music_library::delivery::DeliveryService,
    features::music_library::discovery::DiscoveryService,
    features::music_library::history::ListenService,
    features::music_library::library::{LibraryRegistry, ScanService},
    features::music_library::library_state::LibraryStateService,
    features::music_library::playlists::{PlaylistService, managed::ManagedPlaylistControlService},
    features::music_library::queue::RestoreQueueService,
    features::native_auth::{NativeAuthService, OidcLogin},
    features::playback::StreamingService,
    features::playback::activity::PlaybackActivityService,
    platform::client_ip::ClientIpPolicy,
};

/// The two credential planes the HTTP layer needs: native users with their
/// sign-in sessions, and facade accounts that only the compatibility facades
/// consult.
#[derive(Clone)]
pub struct Access {
    pub directory: Arc<UserDirectory>,
    pub native: Arc<NativeAuthService>,
    pub facades: Arc<FacadeCredentialService>,
}

#[derive(Clone)]
pub struct AppState {
    artwork: Arc<ArtworkService>,
    search: Arc<SearchService>,
    library: Arc<LibraryService>,
    completion: Arc<CompletionService>,
    playlists: Arc<PlaylistService>,
    managed_playlists: Option<Arc<ManagedPlaylistControlService>>,
    editorial: Option<Arc<dyn EditorialCatalogue>>,
    queue: Arc<RestoreQueueService>,
    listen: Arc<ListenService>,
    playback_activity: Arc<PlaybackActivityService>,
    access: Access,
    oidc_login: Option<Arc<OidcLogin>>,
    facade_accounts:
        Option<Arc<crate::features::facade_access::provisioning::FacadeProvisioningService>>,
    database: Option<Arc<database::Database>>,
    library_state: Arc<LibraryStateService>,
    streaming: Arc<StreamingService>,
    scanner: Arc<ScanService>,
    library_registry: Arc<LibraryRegistry>,
    discovery: Option<Arc<DiscoveryService>>,
    destinations: Option<Arc<DestinationService>>,
    delivery: Option<Arc<DeliveryService>>,
    metadata: Option<Arc<MetadataService>>,
    metadata_profile: crate::features::metadata::MetadataProfile,
    metadata_language: String,
    source_tags: SourceTags,
    playlist_naming: PlaylistNaming,
    client_formats: crate::features::playback::ClientFormats,
    transcode_signer: Arc<crate::features::playback::TranscodeSigner>,
    acquisition: Option<Arc<crate::features::acquisition::service::AcquisitionService>>,
    pub(crate) client_ip_policy: Arc<ClientIpPolicy>,
}

impl AppState {
    pub fn new(
        access: Access,
        search: Arc<SearchService>,
        library: Arc<LibraryService>,
        streaming: Arc<StreamingService>,
    ) -> Self {
        Self::build(access, search, library, streaming, None)
    }

    pub fn with_database(
        access: Access,
        search: Arc<SearchService>,
        library: Arc<LibraryService>,
        streaming: Arc<StreamingService>,
        database: Arc<database::Database>,
    ) -> Self {
        Self::build(access, search, library, streaming, Some(database))
    }

    pub fn with_client_ip_policy(mut self, policy: ClientIpPolicy) -> Self {
        self.client_ip_policy = Arc::new(policy);
        self
    }

    pub fn with_artwork(mut self, artwork: Arc<ArtworkService>) -> Self {
        self.artwork = artwork;
        self
    }

    pub fn with_library_state(mut self, library_state: Arc<LibraryStateService>) -> Self {
        self.library_state = library_state;
        self
    }

    pub fn with_completion(mut self, completion: Arc<CompletionService>) -> Self {
        self.completion = completion;
        self
    }

    pub fn with_queue(mut self, queue: Arc<RestoreQueueService>) -> Self {
        self.queue = queue;
        self
    }

    pub fn with_listen(mut self, listen: Arc<ListenService>) -> Self {
        self.listen = listen;
        self
    }

    pub fn with_playback_activity(mut self, activity: Arc<PlaybackActivityService>) -> Self {
        self.playback_activity = activity;
        self
    }

    pub fn with_playlists(mut self, playlists: Arc<PlaylistService>) -> Self {
        self.playlists = playlists;
        self
    }

    pub fn with_managed_playlists(
        mut self,
        managed_playlists: Arc<ManagedPlaylistControlService>,
    ) -> Self {
        self.managed_playlists = Some(managed_playlists);
        self
    }

    pub fn with_editorial(mut self, editorial: Arc<dyn EditorialCatalogue>) -> Self {
        self.editorial = Some(editorial);
        self
    }

    pub fn with_discovery(mut self, discovery: Arc<DiscoveryService>) -> Self {
        self.discovery = Some(discovery);
        self
    }

    pub fn with_destinations(mut self, destinations: Arc<DestinationService>) -> Self {
        self.destinations = Some(destinations);
        self
    }

    pub fn with_delivery(mut self, delivery: Arc<DeliveryService>) -> Self {
        self.delivery = Some(delivery);
        self
    }

    pub fn with_client_formats(
        mut self,
        formats: crate::features::playback::ClientFormats,
    ) -> Self {
        self.client_formats = formats;
        self
    }

    pub fn with_transcode_signer(
        mut self,
        signer: Arc<crate::features::playback::TranscodeSigner>,
    ) -> Self {
        self.transcode_signer = signer;
        self
    }

    pub fn with_metadata_service(mut self, metadata: Arc<MetadataService>) -> Self {
        self.metadata = Some(metadata);
        self
    }

    pub fn with_metadata_defaults(
        mut self,
        profile: crate::features::metadata::MetadataProfile,
        language: String,
    ) -> Self {
        self.metadata_profile = profile;
        self.metadata_language = language;
        self
    }

    pub fn metadata_profile(&self) -> &crate::features::metadata::MetadataProfile {
        &self.metadata_profile
    }

    pub fn metadata_language(&self) -> &str {
        &self.metadata_language
    }

    pub fn with_source_tags(mut self, tags: SourceTags) -> Self {
        self.source_tags = tags;
        self
    }

    pub fn with_playlist_naming(mut self, naming: PlaylistNaming) -> Self {
        self.playlist_naming = naming;
        self
    }

    pub fn with_acquisition(
        mut self,
        acquisition: Option<Arc<crate::features::acquisition::service::AcquisitionService>>,
    ) -> Self {
        self.acquisition = acquisition;
        self
    }

    pub(crate) fn acquisition(
        &self,
    ) -> Option<Arc<crate::features::acquisition::service::AcquisitionService>> {
        self.acquisition.clone()
    }

    pub fn with_scanner(mut self, scanner: Arc<ScanService>) -> Self {
        self.scanner = scanner;
        self
    }

    pub fn with_library_registry(mut self, library_registry: Arc<LibraryRegistry>) -> Self {
        self.library_registry = library_registry;
        self
    }

    pub(crate) fn library_registry(&self) -> &Arc<LibraryRegistry> {
        &self.library_registry
    }

    pub fn scanner_handle(&self) -> Arc<ScanService> {
        Arc::clone(&self.scanner)
    }

    pub fn delivery(&self) -> Option<Arc<DeliveryService>> {
        self.delivery.clone()
    }

    pub fn destinations(&self) -> Option<Arc<DestinationService>> {
        self.destinations.clone()
    }

    pub fn metadata_service(&self) -> Option<Arc<MetadataService>> {
        self.metadata.clone()
    }

    pub fn discovery_service(&self) -> Option<Arc<DiscoveryService>> {
        self.discovery.clone()
    }

    fn build(
        access: Access,
        search: Arc<SearchService>,
        library: Arc<LibraryService>,
        streaming: Arc<StreamingService>,
        database: Option<Arc<database::Database>>,
    ) -> Self {
        let completion = Arc::new(CompletionService::disabled(
            Arc::clone(&library),
            Arc::clone(&search),
        ));
        let playlists = Arc::new(PlaylistService::disabled(Arc::clone(&library)));
        let managed_playlists = database.as_ref().map(|db| {
            Arc::new(ManagedPlaylistControlService::new(
                db.pool(),
                crate::platform::clock::Clock::system(),
            ))
        });
        let facade_accounts = database
            .as_ref()
            .map(|db| Arc::new(crate::features::facade_access::provision(db.pool())));
        let queue = Arc::new(RestoreQueueService::disabled());
        let listen = Arc::new(ListenService::disabled());
        let playback_activity = Arc::new(PlaybackActivityService::disabled(Arc::clone(&library)));

        Self {
            artwork: Arc::new(ArtworkService::disabled()),
            access,
            oidc_login: None,
            facade_accounts,
            search,
            library,
            completion,
            playlists,
            managed_playlists,
            editorial: None,
            queue,
            listen,
            playback_activity,
            database,
            library_state: Arc::new(LibraryStateService::disabled()),
            streaming,
            scanner: ScanService::disabled(),
            library_registry: Arc::new(LibraryRegistry::disabled()),
            discovery: None,
            destinations: None,
            delivery: None,
            metadata: None,
            metadata_profile: crate::features::metadata::MetadataProfile::artist_display(),
            metadata_language: "en".to_owned(),
            source_tags: SourceTags::Off,
            playlist_naming: PlaylistNaming::Flat,
            client_formats: crate::features::playback::ClientFormats::default(),
            transcode_signer: Arc::new(crate::features::playback::TranscodeSigner::ephemeral()),
            acquisition: None,
            client_ip_policy: Arc::new(ClientIpPolicy {
                trusted_proxies: Vec::new(),
            }),
        }
    }

    pub(crate) fn access(&self) -> Access {
        self.access.clone()
    }

    pub fn with_oidc_login(mut self, login: Arc<OidcLogin>) -> Self {
        self.oidc_login = Some(login);
        self
    }

    /// Lets signed-in users manage their own facade accounts. Set by default
    /// when the state has a database.
    pub fn with_facade_accounts(
        mut self,
        provisioning: crate::features::facade_access::provisioning::FacadeProvisioningService,
    ) -> Self {
        self.facade_accounts = Some(Arc::new(provisioning));
        self
    }

    pub(crate) fn database(&self) -> Option<&database::Database> {
        self.database.as_deref()
    }
}

impl FromRef<AppState> for crate::features::music_library::api::native::NativeState {
    fn from_ref(state: &AppState) -> Self {
        Self {
            search: Arc::clone(&state.search),
            library: Arc::clone(&state.library),
            artwork: Arc::clone(&state.artwork),
        }
    }
}

impl FromRef<AppState> for crate::features::music_library::api::playlists::PlaylistsState {
    fn from_ref(state: &AppState) -> Self {
        Self {
            playlists: Arc::clone(&state.playlists),
            library: Arc::clone(&state.library),
            managed: state.managed_playlists.clone(),
        }
    }
}

impl FromRef<AppState> for crate::features::music_library::api::queue::QueueState {
    fn from_ref(state: &AppState) -> Self {
        Self {
            queue: Arc::clone(&state.queue),
            library: Arc::clone(&state.library),
        }
    }
}

impl FromRef<AppState> for crate::features::music_library::api::history::HistoryState {
    fn from_ref(state: &AppState) -> Self {
        Self {
            listen: Arc::clone(&state.listen),
            playback_activity: Arc::clone(&state.playback_activity),
        }
    }
}

impl FromRef<AppState> for crate::features::playback::api::native::NativeState {
    fn from_ref(state: &AppState) -> Self {
        Self(Arc::clone(&state.streaming))
    }
}

impl FromRef<AppState> for crate::features::identity::api::native::NativeState {
    fn from_ref(state: &AppState) -> Self {
        Self::from(&state.access())
    }
}

impl FromRef<AppState> for crate::features::native_auth::api::WebAuthState {
    fn from_ref(state: &AppState) -> Self {
        Self {
            login: state.oidc_login.clone(),
            auth: Arc::clone(&state.access.native),
            directory: Arc::clone(&state.access.directory),
        }
    }
}

impl FromRef<AppState> for crate::features::facade_access::api::http::FacadeAccountsState {
    fn from_ref(state: &AppState) -> Self {
        Self {
            provisioning: state.facade_accounts.clone(),
            facades: Arc::clone(&state.access.facades),
        }
    }
}

impl FromRef<AppState> for crate::features::acquisition::api::AcquisitionState {
    fn from_ref(state: &AppState) -> Self {
        Self {
            service: state.acquisition(),
            credential: state.access(),
        }
    }
}

impl FromRef<AppState> for crate::facades::subsonic::state::SubsonicState {
    fn from_ref(state: &AppState) -> Self {
        Self {
            credential: Arc::clone(&state.access.directory),
            facades: Arc::clone(&state.access.facades),
            search: Arc::clone(&state.search),
            library: Arc::clone(&state.library),
            libraries: Arc::clone(&state.library_registry),
            completion: Arc::clone(&state.completion),
            playlists: Arc::clone(&state.playlists),
            queue: Arc::clone(&state.queue),
            artwork: Arc::clone(&state.artwork),
            library_state: Arc::clone(&state.library_state),
            activity: Arc::clone(&state.playback_activity),
            scanner: Arc::clone(&state.scanner),
            streaming: Arc::clone(&state.streaming),
            discovery: state.discovery.clone(),
            source_tags: state.source_tags,
            playlist_naming: state.playlist_naming,
            client_formats: state.client_formats.clone(),
            transcode_signer: Arc::clone(&state.transcode_signer),
        }
    }
}

impl FromRef<AppState> for crate::facades::navidrome::state::NavidromeState {
    fn from_ref(state: &AppState) -> Self {
        Self {
            directory: Arc::clone(&state.access.directory),
            credential: Arc::clone(&state.access.facades),
            library: Arc::clone(&state.library),
            libraries: Arc::clone(&state.library_registry),
            completion: Arc::clone(&state.completion),
            playlists: Arc::clone(&state.playlists),
            editorial: state.editorial.clone(),
            source_tags: state.source_tags,
            playlist_naming: state.playlist_naming,
        }
    }
}

impl FromRef<AppState> for crate::facades::navidrome::state::NavidromeQueueState {
    fn from_ref(state: &AppState) -> Self {
        Self {
            navidrome:
                <crate::facades::navidrome::state::NavidromeState as FromRef<AppState>>::from_ref(
                    state,
                ),
            queue: Arc::clone(&state.queue),
        }
    }
}

pub fn router(state: AppState) -> Router {
    http::router(state)
}
