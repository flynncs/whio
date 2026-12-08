use async_trait::async_trait;
use uuid::Uuid;

use crate::features::auth::app_logins::domain::{
    Facade, FacadeAccount, FacadeAccountId, StoredAppPassword,
};
pub use crate::features::auth::users::CredentialStoreError;

/// Read side of facade credentials. Every lookup is scoped to active
/// (unrevoked) accounts and credentials.
#[async_trait]
pub trait FacadeAccountRepository: Send + Sync {
    async fn find_active_account(
        &self,
        facade: Facade,
        username: &str,
    ) -> Result<Option<FacadeAccount>, CredentialStoreError>;

    async fn list_active_app_passwords(
        &self,
        account: FacadeAccountId,
    ) -> Result<Vec<StoredAppPassword>, CredentialStoreError>;

    /// The active account owning an active app password.
    async fn find_account_by_app_password(
        &self,
        credential_id: Uuid,
    ) -> Result<Option<FacadeAccount>, CredentialStoreError>;

    /// The active account owning an active api key with this digest.
    async fn find_account_by_api_key(
        &self,
        digest: [u8; 32],
    ) -> Result<Option<FacadeAccount>, CredentialStoreError>;
}
