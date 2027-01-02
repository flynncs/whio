use std::sync::Arc;

use sqlx::PgPool;

use crate::acquisition::service::AcquisitionService;
use crate::core::config::Config;
use crate::integrations::beets::Beets;
use crate::integrations::musicbrainz::client::MusicBrainzClient;
use crate::integrations::slskd::Slskd;
use crate::library::catalogue::{CompletionService, LibraryService};
use crate::platform::clock::Clock;
use crate::playback::providers::ProviderError;

pub fn build(
    config: &Config,
    pool: PgPool,
    library: Arc<LibraryService>,
    completion: Arc<CompletionService>,
    musicbrainz: Option<&Arc<MusicBrainzClient>>,
) -> Result<Option<Arc<AcquisitionService>>, ProviderError> {
    if !config.acquisition.enabled {
        return Ok(None);
    }

    let acquisition = &config.acquisition;
    let slskd = config
        .integrations
        .slskd
        .as_ref()
        .ok_or_else(|| missing("WHIO_SLSKD_ENABLED"))?;
    let beets = config
        .integrations
        .beets
        .as_ref()
        .ok_or_else(|| missing("WHIO_BEETS_COMMAND"))?;
    let lookup = musicbrainz
        .ok_or_else(|| missing("WHIO_MUSICBRAINZ_ENABLED"))
        .map(Arc::clone)?;
    let library_dir = acquisition
        .library_dir()
        .ok_or_else(|| missing("WHIO_ACQUISITION_LIBRARY_DIR"))?
        .to_path_buf();

    Ok(Some(Arc::new(AcquisitionService::new(
        pool,
        Arc::new(Slskd::new(slskd).map_err(ProviderError::request)?),
        lookup,
        Arc::new(Beets::new(beets, library_dir)),
        completion,
        library,
        acquisition.clone(),
        Clock::system(),
    ))))
}

fn missing(name: &'static str) -> ProviderError {
    ProviderError::request(std::io::Error::other(format!(
        "acquisition requires {name}"
    )))
}
