use async_trait::async_trait;

use super::super::domain::{User, UserId};

#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum CredentialStoreError {
    #[error("credential storage is unavailable")]
    Unavailable,

    #[error("credential storage returned invalid data")]
    InvalidData,
}

#[async_trait]
pub trait CredentialRepository: Send + Sync {
    async fn find_user_by_username(
        &self,
        username: &str,
    ) -> Result<Option<User>, CredentialStoreError>;

    async fn list_users(&self) -> Result<Vec<User>, CredentialStoreError>;

    async fn find_user_by_id(&self, id: UserId) -> Result<Option<User>, CredentialStoreError>;
}
