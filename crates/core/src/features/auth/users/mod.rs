//! principals and client credentials; storage design in ADR-002

pub(crate) mod api;
pub mod domain;
pub mod provisioning;
pub mod secrets;
pub mod service;
mod storage;
pub(crate) mod throttle;
pub use storage::repository::CredentialStoreError;
pub use throttle::LoginThrottleConfig;

#[cfg(any(test, feature = "postgres-integration"))]
pub mod test_support {
    pub use super::storage::repository::{CredentialRepository, CredentialStoreError};
}

pub fn directory(pool: sqlx::PgPool) -> service::UserDirectory {
    storage::directory(pool)
}

pub fn provision(pool: sqlx::PgPool) -> provisioning::ProvisioningService {
    storage::provisioning_service(pool)
}
