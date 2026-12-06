use std::sync::Arc;

use async_trait::async_trait;
use thiserror::Error;
use uuid::Uuid;

use super::domain::{Facade, FacadeAccount, FacadeAccountId};
use crate::features::identity::domain::UserId;
use crate::features::identity::secrets::{
    CredentialKey, SecretError, encrypt_secret, generate_app_secret,
};

#[derive(Debug, Error)]
pub enum FacadeProvisioningError {
    #[error("user was not found")]
    UserNotFound,

    #[error("facade account was not found")]
    AccountNotFound,

    #[error("that username is already taken on this facade")]
    UsernameTaken,

    #[error("credential storage failed")]
    Storage(#[source] FacadeProvisioningStoreError),

    #[error("credential secret could not be encrypted")]
    Secret(#[from] SecretError),
}

#[derive(Debug, Error)]
pub enum FacadeProvisioningStoreError {
    #[error("that username is already taken on this facade")]
    UsernameTaken,

    #[error("credential storage unavailable")]
    Unavailable(#[source] Box<dyn std::error::Error + Send + Sync>),
}

#[async_trait]
pub(crate) trait FacadeProvisioningStore: Send + Sync {
    async fn user_id(&self, username: &str)
    -> Result<Option<UserId>, FacadeProvisioningStoreError>;
    async fn insert_account(
        &self,
        id: FacadeAccountId,
        user_id: UserId,
        facade: Facade,
        username: &str,
        label: &str,
    ) -> Result<(), FacadeProvisioningStoreError>;
    async fn account_active(
        &self,
        id: FacadeAccountId,
    ) -> Result<bool, FacadeProvisioningStoreError>;
    async fn insert_app_password(
        &self,
        id: Uuid,
        account_id: FacadeAccountId,
        label: &str,
        encrypted_secret: Vec<u8>,
        secret_context: Uuid,
    ) -> Result<(), FacadeProvisioningStoreError>;
    async fn list_accounts(
        &self,
        user_id: UserId,
    ) -> Result<Vec<FacadeAccount>, FacadeProvisioningStoreError>;
    async fn revoke(&self, id: Uuid) -> Result<bool, FacadeProvisioningStoreError>;
}

/// The secret is returned once and never stored in plaintext.
#[derive(Debug, Clone)]
pub struct IssuedCredential {
    pub account_id: FacadeAccountId,
    pub credential_id: Uuid,
    pub secret: String,
}

pub struct FacadeProvisioningService {
    store: Arc<dyn FacadeProvisioningStore>,
}

impl FacadeProvisioningService {
    pub(crate) fn new(store: Arc<dyn FacadeProvisioningStore>) -> Self {
        Self { store }
    }

    /// Creates a facade account for the native user `owner` with one app
    /// password.
    pub async fn create_account(
        &self,
        key: &CredentialKey,
        owner: &str,
        facade: Facade,
        username: &str,
        label: &str,
    ) -> Result<IssuedCredential, FacadeProvisioningError> {
        self.create_account_with_secret(key, owner, facade, username, label, &generate_app_secret())
            .await
    }

    /// Adds another app password to an active account, for rotation.
    pub async fn add_app_password(
        &self,
        key: &CredentialKey,
        account_id: FacadeAccountId,
        label: &str,
    ) -> Result<IssuedCredential, FacadeProvisioningError> {
        if !self
            .store
            .account_active(account_id)
            .await
            .map_err(map_storage_error)?
        {
            return Err(FacadeProvisioningError::AccountNotFound);
        }
        self.insert_password(key, account_id, label, generate_app_secret())
            .await
    }

    pub async fn list_accounts(
        &self,
        owner: &str,
    ) -> Result<Vec<FacadeAccount>, FacadeProvisioningError> {
        let user_id = self.owner(owner).await?;
        self.store
            .list_accounts(user_id)
            .await
            .map_err(map_storage_error)
    }

    /// Revokes a facade account (with every credential under it), or a single
    /// app password or api key.
    pub async fn revoke(&self, id: Uuid) -> Result<bool, FacadeProvisioningError> {
        self.store.revoke(id).await.map_err(map_storage_error)
    }

    /// Fixtures need one known secret on several accounts, the shape the
    /// migration gives existing passwords.
    #[cfg(any(test, feature = "postgres-integration"))]
    pub async fn create_account_with_known_secret(
        &self,
        key: &CredentialKey,
        owner: &str,
        facade: Facade,
        username: &str,
        label: &str,
        secret: &str,
    ) -> Result<IssuedCredential, FacadeProvisioningError> {
        self.create_account_with_secret(key, owner, facade, username, label, secret)
            .await
    }

    async fn create_account_with_secret(
        &self,
        key: &CredentialKey,
        owner: &str,
        facade: Facade,
        username: &str,
        label: &str,
        secret: &str,
    ) -> Result<IssuedCredential, FacadeProvisioningError> {
        let user_id = self.owner(owner).await?;
        let account_id = FacadeAccountId::from_uuid(Uuid::now_v7());
        self.store
            .insert_account(account_id, user_id, facade, username, label)
            .await
            .map_err(map_storage_error)?;
        self.insert_password(key, account_id, label, secret.to_owned())
            .await
    }

    async fn insert_password(
        &self,
        key: &CredentialKey,
        account_id: FacadeAccountId,
        label: &str,
        secret: String,
    ) -> Result<IssuedCredential, FacadeProvisioningError> {
        let credential_id = Uuid::now_v7();
        let encrypted_secret = encrypt_secret(key, secret.as_bytes(), credential_id.as_bytes())?;
        self.store
            .insert_app_password(
                credential_id,
                account_id,
                label,
                encrypted_secret,
                credential_id,
            )
            .await
            .map_err(map_storage_error)?;
        Ok(IssuedCredential {
            account_id,
            credential_id,
            secret,
        })
    }

    async fn owner(&self, owner: &str) -> Result<UserId, FacadeProvisioningError> {
        self.store
            .user_id(owner)
            .await
            .map_err(map_storage_error)?
            .ok_or(FacadeProvisioningError::UserNotFound)
    }
}

fn map_storage_error(error: FacadeProvisioningStoreError) -> FacadeProvisioningError {
    match error {
        FacadeProvisioningStoreError::UsernameTaken => FacadeProvisioningError::UsernameTaken,
        other => FacadeProvisioningError::Storage(other),
    }
}
