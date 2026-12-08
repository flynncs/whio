//! facade accounts: per-app logins owned by a native user and bound to one
//! compatibility facade. nothing here authenticates native routes.

pub(crate) mod api;
pub mod domain;
pub mod provisioning;
pub mod service;
mod storage;

pub use domain::{Facade, FacadeAccount, FacadeAccountId, FacadePrincipal, PresentedAuth};
pub use service::FacadeCredentialService;

#[cfg(any(test, feature = "postgres-integration"))]
pub mod test_support {
    use std::sync::Arc;

    pub use super::domain::StoredAppPassword;
    pub use super::storage::repository::{CredentialStoreError, FacadeAccountRepository};
    use super::{Facade, FacadeAccountId};
    use crate::features::auth::users::{LoginThrottleConfig, secrets::CredentialKey};

    /// Both credential planes over one database.
    pub fn database_access(
        pool: sqlx::PgPool,
        key: CredentialKey,
        throttle: LoginThrottleConfig,
    ) -> crate::features::auth::Access {
        crate::features::auth::Access {
            directory: Arc::new(crate::features::auth::users::directory(pool.clone())),
            native: Arc::new(crate::features::auth::sessions::service(pool.clone())),
            facades: Arc::new(super::credentials(pool, key, throttle)),
        }
    }

    /// The shape the facade migration gives an existing app password: one
    /// secret on a subsonic and a navidrome account, both named after the
    /// native user. Returns the subsonic credential's id.
    pub async fn mint_app_password(
        pool: &sqlx::PgPool,
        key: &CredentialKey,
        owner: &str,
        label: &str,
    ) -> Result<(uuid::Uuid, String), super::provisioning::FacadeProvisioningError> {
        let provisioning = super::provision(pool.clone());
        let subsonic = provisioning
            .create_account(key, owner, Facade::Subsonic, owner, label)
            .await?;
        provisioning
            .create_account_with_known_secret(
                key,
                owner,
                Facade::Navidrome,
                owner,
                label,
                &subsonic.secret,
            )
            .await?;
        Ok((subsonic.credential_id, subsonic.secret))
    }

    pub fn account_id(raw: uuid::Uuid) -> FacadeAccountId {
        FacadeAccountId::from_uuid(raw)
    }
}

pub fn credentials(
    pool: sqlx::PgPool,
    key: crate::features::auth::users::secrets::CredentialKey,
    throttle: crate::features::auth::users::LoginThrottleConfig,
) -> FacadeCredentialService {
    storage::credentials(pool, key, throttle)
}

pub fn provision(pool: sqlx::PgPool) -> provisioning::FacadeProvisioningService {
    storage::provisioning_service(pool)
}
