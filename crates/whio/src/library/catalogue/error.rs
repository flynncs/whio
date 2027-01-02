use thiserror::Error;

use crate::library::{
    catalogue::ProviderError, domain::ValidationError, storage::contracts::TrackRepositoryError,
};

#[derive(Debug, Error)]
pub enum CatalogueError {
    #[error("catalogue provider failed")]
    Provider(#[source] ProviderError),

    #[error("track repository failed")]
    Repository(#[source] TrackRepositoryError),

    #[error("catalogue request was invalid")]
    Invalid(#[source] ValidationError),
}
