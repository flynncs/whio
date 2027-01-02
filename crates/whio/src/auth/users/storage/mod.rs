mod postgres;
mod provisioning;
pub mod repository;
#[cfg(all(test, feature = "postgres-integration"))]
#[path = "test_repository.rs"]
mod test_repository;

use std::sync::Arc;

use sqlx::PgPool;

use super::provisioning::ProvisioningService;
use super::service::UserDirectory;

pub use postgres::PostgresCredentialRepository;

pub(super) fn directory(pool: PgPool) -> UserDirectory {
    UserDirectory::new(Arc::new(PostgresCredentialRepository::new(pool)))
}

pub(super) fn provisioning_service(pool: PgPool) -> ProvisioningService {
    ProvisioningService::new(Arc::new(provisioning::PostgresProvisioningStore::new(pool)))
}
