use std::sync::Arc;

use crate::features::auth::users::domain::User;

use super::domain::{Principal, UserId, UserRole};
use super::storage::repository::{CredentialRepository, CredentialStoreError};

#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum AuthError {
    #[error("invalid credentials")]
    InvalidCredentials,

    #[error("credential storage failed")]
    Storage(#[from] CredentialStoreError),
}

/// Native users: lookups and visibility. Authentication lives elsewhere:
/// facade credentials in `facade_access`, native sessions in this feature.
pub struct UserDirectory {
    repository: Arc<dyn CredentialRepository>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DirectoryUser {
    pub id: UserId,
    pub username: String,
    pub display_name: String,
    pub role: UserRole,
}

fn directory_user(user: User) -> DirectoryUser {
    DirectoryUser {
        id: user.id,
        username: user.username,
        display_name: user.display_name,
        role: user.role,
    }
}

impl UserDirectory {
    pub fn new(repository: Arc<dyn CredentialRepository>) -> Self {
        Self { repository }
    }

    pub async fn user(&self, id: UserId) -> Result<Option<DirectoryUser>, CredentialStoreError> {
        Ok(self
            .repository
            .find_user_by_id(id)
            .await?
            .map(directory_user))
    }

    pub async fn directory(
        &self,
        viewer: &Principal,
    ) -> Result<Vec<DirectoryUser>, CredentialStoreError> {
        let users = self.repository.list_users().await?;
        if viewer.is_admin() {
            return Ok(users.into_iter().map(directory_user).collect());
        }
        Ok(users
            .into_iter()
            .filter(|user| user.id == viewer.user_id)
            .map(directory_user)
            .collect())
    }

    pub async fn visible_user(
        &self,
        viewer: &Principal,
        username: &str,
    ) -> Result<Option<DirectoryUser>, CredentialStoreError> {
        let user = self.repository.find_user_by_username(username).await?;
        Ok(user
            .filter(|user| user.id == viewer.user_id || viewer.is_admin())
            .map(directory_user))
    }
}

#[cfg(test)]
#[path = "service_tests.rs"]
mod tests;
