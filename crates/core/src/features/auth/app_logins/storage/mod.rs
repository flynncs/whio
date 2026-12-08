mod postgres;
mod provisioning;
pub mod repository;
#[cfg(all(test, feature = "postgres-integration"))]
#[path = "test_repository.rs"]
mod test_repository;

use std::sync::Arc;

use sqlx::PgPool;

use super::provisioning::FacadeProvisioningService;
use super::service::FacadeCredentialService;
use crate::features::auth::users::{LoginThrottleConfig, secrets::CredentialKey};

pub use postgres::PostgresFacadeAccountRepository;

pub(super) fn credentials(
    pool: PgPool,
    key: CredentialKey,
    throttle: LoginThrottleConfig,
) -> FacadeCredentialService {
    FacadeCredentialService::new(
        Arc::new(PostgresFacadeAccountRepository::new(pool)),
        key,
        throttle,
    )
}

pub(super) fn provisioning_service(pool: PgPool) -> FacadeProvisioningService {
    FacadeProvisioningService::new(Arc::new(
        provisioning::PostgresFacadeProvisioningStore::new(pool),
    ))
}
