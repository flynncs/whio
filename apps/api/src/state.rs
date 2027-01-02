use std::sync::Arc;

use crate::http;
use whio::core::database;

use axum::Router;

use crate::facades::{PlaylistNaming, SourceTags};
use whio::auth::sessions::OidcLogin;
use whio::discovery::DiscoveryService;
use whio::library::{
    artwork::ArtworkService,
    catalogue::{CompletionService, LibraryService, SearchService},
    library::{LibraryRegistry, ScanService},
    library_state::LibraryStateService,
};
use whio::listens::{ListenService, delivery::DeliveryService, destinations::DestinationService};
use whio::metadata::MetadataService;
use whio::platform::client_ip::ClientIpPolicy;
use whio::playback::{StreamingService, activity::PlaybackActivityService};
use whio::playlists::{
    PlaylistService,
    managed::{control::ManagedPlaylistControlService, editorial::EditorialCatalogue},
};
use whio::queue::RestoreQueueService;

use whio::auth::Access;

#[derive(Clone)]
pub struct AppState {
    pub(crate) artwork: Arc<ArtworkService>,
    pub(crate) search: Arc<SearchService>,
    pub(crate) library: Arc<LibraryService>,
    pub(crate) completion: Arc<CompletionService>,
    pub(crate) playlists: Arc<PlaylistService>,
    pub(crate) managed_playlists: Option<Arc<ManagedPlaylistControlService>>,
    pub(crate) editorial: Option<Arc<dyn EditorialCatalogue>>,
    pub(crate) queue: Arc<RestoreQueueService>,
    pub(crate) listen: Arc<ListenService>,
    pub(crate) playback_activity: Arc<PlaybackActivityService>,
    pub(crate) access: Access,
    pub(crate) oidc_login: Option<Arc<OidcLogin>>,
    pub(crate) facade_accounts:
        Option<Arc<whio::auth::app_logins::provisioning::FacadeProvisioningService>>,
    pub(crate) database: Option<Arc<database::Database>>,
    pub(crate) library_state: Arc<LibraryStateService>,
    pub(crate) streaming: Arc<StreamingService>,
    pub(crate) scanner: Arc<ScanService>,
    pub(crate) library_registry: Arc<LibraryRegistry>,
    pub(crate) discovery: Option<Arc<DiscoveryService>>,
    pub(crate) destinations: Option<Arc<DestinationService>>,
    pub(crate) delivery: Option<Arc<DeliveryService>>,
    pub(crate) metadata: Option<Arc<MetadataService>>,
    pub(crate) metadata_profile: whio::metadata::MetadataProfile,
    pub(crate) metadata_language: String,
    pub(crate) source_tags: SourceTags,
    pub(crate) playlist_naming: PlaylistNaming,
    pub(crate) client_formats: whio::playback::ClientFormats,
    pub(crate) transcode_signer: Arc<whio::playback::TranscodeSigner>,
    pub(crate) acquisition: Option<Arc<whio::acquisition::service::AcquisitionService>>,
    pub(crate) client_ip_policy: Arc<ClientIpPolicy>,
    pub(crate) web_dir: Option<Arc<std::path::PathBuf>>,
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

    pub fn with_client_formats(mut self, formats: whio::playback::ClientFormats) -> Self {
        self.client_formats = formats;
        self
    }

    pub fn with_transcode_signer(mut self, signer: Arc<whio::playback::TranscodeSigner>) -> Self {
        self.transcode_signer = signer;
        self
    }

    pub fn with_metadata_service(mut self, metadata: Arc<MetadataService>) -> Self {
        self.metadata = Some(metadata);
        self
    }

    pub fn with_metadata_defaults(
        mut self,
        profile: whio::metadata::MetadataProfile,
        language: String,
    ) -> Self {
        self.metadata_profile = profile;
        self.metadata_language = language;
        self
    }

    pub fn metadata_profile(&self) -> &whio::metadata::MetadataProfile {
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

    /// serve the built web app from this directory for unmatched GET requests.
    pub fn with_web_dir(mut self, dir: Option<std::path::PathBuf>) -> Self {
        self.web_dir = dir.map(Arc::new);
        self
    }

    pub fn with_acquisition(
        mut self,
        acquisition: Option<Arc<whio::acquisition::service::AcquisitionService>>,
    ) -> Self {
        self.acquisition = acquisition;
        self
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
                whio::platform::clock::Clock::system(),
            ))
        });
        let facade_accounts = database
            .as_ref()
            .map(|db| Arc::new(whio::auth::app_logins::provision(db.pool())));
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
            metadata_profile: whio::metadata::MetadataProfile::artist_display(),
            metadata_language: "en".to_owned(),
            source_tags: SourceTags::Off,
            playlist_naming: PlaylistNaming::Flat,
            client_formats: whio::playback::ClientFormats::default(),
            transcode_signer: Arc::new(whio::playback::TranscodeSigner::ephemeral()),
            acquisition: None,
            client_ip_policy: Arc::new(ClientIpPolicy {
                trusted_proxies: Vec::new(),
            }),
            web_dir: None,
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
        provisioning: whio::auth::app_logins::provisioning::FacadeProvisioningService,
    ) -> Self {
        self.facade_accounts = Some(Arc::new(provisioning));
        self
    }

    pub(crate) fn database(&self) -> Option<&database::Database> {
        self.database.as_deref()
    }
}

impl AppState {
    pub(crate) fn directory(&self) -> &whio::auth::users::service::UserDirectory {
        &self.access.directory
    }
    pub(crate) fn facades(&self) -> &whio::auth::app_logins::FacadeCredentialService {
        &self.access.facades
    }
    pub(crate) fn search(&self) -> &SearchService {
        &self.search
    }
    pub(crate) fn library(&self) -> &LibraryService {
        &self.library
    }
    pub(crate) fn libraries(&self) -> &LibraryRegistry {
        &self.library_registry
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
        &self.playback_activity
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
    pub(crate) fn client_formats(&self) -> &whio::playback::ClientFormats {
        &self.client_formats
    }
    pub(crate) fn transcode_signer(&self) -> &whio::playback::TranscodeSigner {
        &self.transcode_signer
    }
    pub(crate) fn discovery(&self) -> Option<&Arc<DiscoveryService>> {
        self.discovery.as_ref()
    }
    pub(crate) fn metadata(&self) -> Option<&MetadataService> {
        self.metadata.as_deref()
    }
    pub(crate) fn editorial(&self) -> Option<&dyn EditorialCatalogue> {
        self.editorial.as_deref()
    }
}

pub fn router(state: AppState) -> Router {
    http::router(state)
}
