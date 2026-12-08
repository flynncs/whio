use std::sync::Arc;

use async_trait::async_trait;
use chrono::{DateTime, Utc};
use thiserror::Error;
use uuid::Uuid;

use super::domain::{Facade, FacadeAccount, FacadeAccountId};
use crate::features::auth::users::domain::UserId;
use crate::features::auth::users::secrets::{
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

    #[error("usernames are 1 to 64 letters, digits, or . _ - @ +")]
    InvalidUsername,

    #[error("labels are 1 to 200 characters with no control characters")]
    InvalidLabel,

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
    /// Inserts the account and returns when it was created.
    async fn insert_account(
        &self,
        id: FacadeAccountId,
        user_id: UserId,
        facade: Facade,
        username: &str,
        label: &str,
    ) -> Result<DateTime<Utc>, FacadeProvisioningStoreError>;
    /// The owner of an unrevoked account.
    async fn active_account_owner(
        &self,
        id: FacadeAccountId,
    ) -> Result<Option<UserId>, FacadeProvisioningStoreError>;
    async fn insert_app_password(
        &self,
        password: NewAppPassword,
    ) -> Result<(), FacadeProvisioningStoreError>;
    /// Revokes every active app password of the account and inserts
    /// `password`, atomically.
    async fn replace_app_passwords(
        &self,
        password: NewAppPassword,
    ) -> Result<(), FacadeProvisioningStoreError>;
    async fn list_accounts(
        &self,
        user_id: UserId,
    ) -> Result<Vec<OwnedFacadeAccount>, FacadeProvisioningStoreError>;
    async fn revoke(&self, id: Uuid) -> Result<bool, FacadeProvisioningStoreError>;
    /// Revokes the account only if `user_id` owns it.
    async fn revoke_account_of(
        &self,
        user_id: UserId,
        id: FacadeAccountId,
    ) -> Result<bool, FacadeProvisioningStoreError>;
}

/// A sealed app password ready to store. `id` doubles as the sealing context.
#[derive(Debug, Clone)]
pub(crate) struct NewAppPassword {
    pub(crate) id: Uuid,
    pub(crate) account_id: FacadeAccountId,
    pub(crate) label: String,
    pub(crate) encrypted_secret: Vec<u8>,
}

/// A facade account as its owner sees it in settings.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct OwnedFacadeAccount {
    pub account: FacadeAccount,
    pub created_at: DateTime<Utc>,
}

/// A newly created account with its first password, shown once.
#[derive(Debug, Clone)]
pub struct IssuedAccount {
    pub account: OwnedFacadeAccount,
    pub credential: IssuedCredential,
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
        let user_id = self.owner(owner).await?;
        self.create_with_secret(key, user_id, facade, username, label, generate_app_secret())
            .await
            .map(|issued| issued.credential)
    }

    /// Creates a facade account for a signed-in user, from settings.
    pub async fn create_account_for(
        &self,
        key: &CredentialKey,
        user_id: UserId,
        facade: Facade,
        username: &str,
        label: &str,
    ) -> Result<IssuedAccount, FacadeProvisioningError> {
        self.create_with_secret(key, user_id, facade, username, label, generate_app_secret())
            .await
    }

    /// Adds another app password to an active account, for rotation.
    pub async fn add_app_password(
        &self,
        key: &CredentialKey,
        account_id: FacadeAccountId,
        label: &str,
    ) -> Result<IssuedCredential, FacadeProvisioningError> {
        let label = valid_label(label)?;
        if self.active_owner(account_id).await?.is_none() {
            return Err(FacadeProvisioningError::AccountNotFound);
        }
        let password = seal(key, account_id, label, generate_app_secret())?;
        self.store
            .insert_app_password(password.0)
            .await
            .map_err(map_storage_error)?;
        Ok(password.1)
    }

    /// Replaces every password of `user_id`'s account with a new one. Apps
    /// still using an old password, and their Navidrome sessions, stop working.
    pub async fn rotate_password_for(
        &self,
        key: &CredentialKey,
        user_id: UserId,
        account_id: FacadeAccountId,
    ) -> Result<IssuedCredential, FacadeProvisioningError> {
        if self.active_owner(account_id).await? != Some(user_id) {
            return Err(FacadeProvisioningError::AccountNotFound);
        }
        let (password, issued) = seal(key, account_id, "rotated", generate_app_secret())?;
        self.store
            .replace_app_passwords(password)
            .await
            .map_err(map_storage_error)?;
        Ok(issued)
    }

    pub async fn list_accounts(
        &self,
        owner: &str,
    ) -> Result<Vec<OwnedFacadeAccount>, FacadeProvisioningError> {
        let user_id = self.owner(owner).await?;
        self.accounts_of(user_id).await
    }

    pub async fn accounts_of(
        &self,
        user_id: UserId,
    ) -> Result<Vec<OwnedFacadeAccount>, FacadeProvisioningError> {
        self.store
            .list_accounts(user_id)
            .await
            .map_err(map_storage_error)
    }

    /// Revokes a facade account (with every credential under it), or a single
    /// app password or api key. Operator-only: it does not check ownership.
    pub async fn revoke(&self, id: Uuid) -> Result<bool, FacadeProvisioningError> {
        self.store.revoke(id).await.map_err(map_storage_error)
    }

    /// Revokes one of `user_id`'s own accounts. Another user's account is
    /// reported as not found.
    pub async fn revoke_account_for(
        &self,
        user_id: UserId,
        account_id: FacadeAccountId,
    ) -> Result<(), FacadeProvisioningError> {
        if self
            .store
            .revoke_account_of(user_id, account_id)
            .await
            .map_err(map_storage_error)?
        {
            Ok(())
        } else {
            Err(FacadeProvisioningError::AccountNotFound)
        }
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
        let user_id = self.owner(owner).await?;
        self.create_with_secret(key, user_id, facade, username, label, secret.to_owned())
            .await
            .map(|issued| issued.credential)
    }

    async fn create_with_secret(
        &self,
        key: &CredentialKey,
        user_id: UserId,
        facade: Facade,
        username: &str,
        label: &str,
        secret: String,
    ) -> Result<IssuedAccount, FacadeProvisioningError> {
        let username = valid_username(username)?;
        let label = valid_label(label)?;
        let account_id = FacadeAccountId::from_uuid(Uuid::now_v7());
        let (password, credential) = seal(key, account_id, label, secret)?;
        let created_at = self
            .store
            .insert_account(account_id, user_id, facade, username, label)
            .await
            .map_err(map_storage_error)?;
        self.store
            .insert_app_password(password)
            .await
            .map_err(map_storage_error)?;
        Ok(IssuedAccount {
            account: OwnedFacadeAccount {
                account: FacadeAccount {
                    id: account_id,
                    user_id,
                    facade,
                    username: username.to_owned(),
                    label: label.to_owned(),
                    migrated: false,
                },
                created_at,
            },
            credential,
        })
    }

    async fn active_owner(
        &self,
        account_id: FacadeAccountId,
    ) -> Result<Option<UserId>, FacadeProvisioningError> {
        self.store
            .active_account_owner(account_id)
            .await
            .map_err(map_storage_error)
    }

    async fn owner(&self, owner: &str) -> Result<UserId, FacadeProvisioningError> {
        self.store
            .user_id(owner)
            .await
            .map_err(map_storage_error)?
            .ok_or(FacadeProvisioningError::UserNotFound)
    }
}

/// Seals `secret` for a new app password on `account_id`.
fn seal(
    key: &CredentialKey,
    account_id: FacadeAccountId,
    label: &str,
    secret: String,
) -> Result<(NewAppPassword, IssuedCredential), FacadeProvisioningError> {
    let credential_id = Uuid::now_v7();
    let encrypted_secret = encrypt_secret(key, secret.as_bytes(), credential_id.as_bytes())?;
    Ok((
        NewAppPassword {
            id: credential_id,
            account_id,
            label: label.to_owned(),
            encrypted_secret,
        },
        IssuedCredential {
            account_id,
            credential_id,
            secret,
        },
    ))
}

/// Facade usernames travel in query strings and Basic auth, so they stay
/// to characters every client passes through unharmed.
fn valid_username(username: &str) -> Result<&str, FacadeProvisioningError> {
    let allowed = |c: char| c.is_ascii_alphanumeric() || matches!(c, '.' | '_' | '-' | '@' | '+');
    if (1..=64).contains(&username.len()) && username.chars().all(allowed) {
        Ok(username)
    } else {
        Err(FacadeProvisioningError::InvalidUsername)
    }
}

fn valid_label(label: &str) -> Result<&str, FacadeProvisioningError> {
    let label = label.trim();
    if (1..=200).contains(&label.chars().count()) && !label.chars().any(char::is_control) {
        Ok(label)
    } else {
        Err(FacadeProvisioningError::InvalidLabel)
    }
}

fn map_storage_error(error: FacadeProvisioningStoreError) -> FacadeProvisioningError {
    match error {
        FacadeProvisioningStoreError::UsernameTaken => FacadeProvisioningError::UsernameTaken,
        other => FacadeProvisioningError::Storage(other),
    }
}

#[cfg(test)]
mod validation_tests {
    use super::*;

    #[test]
    fn usernames_are_client_safe() {
        for good in ["navibeat", "flynn.phone", "a_b-c@d+e", &"x".repeat(64)] {
            assert!(valid_username(good).is_ok(), "{good}");
        }
        for bad in ["", "has space", "colon:name", "émile", &"x".repeat(65)] {
            assert!(valid_username(bad).is_err(), "{bad}");
        }
    }

    #[test]
    fn labels_are_trimmed_and_printable() {
        assert_eq!(valid_label("  Phone  ").unwrap(), "Phone");
        assert!(valid_label("   ").is_err());
        assert!(valid_label("tab\there").is_err());
        assert!(valid_label(&"é".repeat(200)).is_ok());
        assert!(valid_label(&"é".repeat(201)).is_err());
    }
}
