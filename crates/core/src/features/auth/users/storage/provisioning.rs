use async_trait::async_trait;
use sqlx::PgPool;
use uuid::Uuid;

use crate::features::auth::users::domain::{UserId, UserRole};
use crate::features::auth::users::provisioning::{ProvisioningStore, ProvisioningStoreError};

pub(super) struct PostgresProvisioningStore {
    pool: PgPool,
}

impl PostgresProvisioningStore {
    pub(super) fn new(pool: PgPool) -> Self {
        Self { pool }
    }
}

#[async_trait]
impl ProvisioningStore for PostgresProvisioningStore {
    async fn insert_user(
        &self,
        id: Uuid,
        username: &str,
        display_name: &str,
    ) -> Result<(), ProvisioningStoreError> {
        sqlx::query("INSERT INTO users (id, username, display_name) VALUES ($1, $2, $3)")
            .bind(id)
            .bind(username)
            .bind(display_name)
            .execute(&self.pool)
            .await
            .map_err(map_database_error)?;
        Ok(())
    }

    async fn user_id(&self, username: &str) -> Result<Option<Uuid>, ProvisioningStoreError> {
        sqlx::query_scalar::<_, Uuid>("SELECT id FROM users WHERE lower(username) = lower($1)")
            .bind(username)
            .fetch_optional(&self.pool)
            .await
            .map_err(unavailable)
    }

    async fn set_role(
        &self,
        user_id: UserId,
        role: UserRole,
    ) -> Result<(), ProvisioningStoreError> {
        sqlx::query("UPDATE users SET role = $1 WHERE id = $2")
            .bind(role.as_str())
            .bind(user_id.as_uuid())
            .execute(&self.pool)
            .await
            .map_err(unavailable)?;
        Ok(())
    }
}

fn map_database_error(error: sqlx::Error) -> ProvisioningStoreError {
    if let sqlx::Error::Database(database_error) = &error
        && database_error.code().as_deref() == Some("23505")
    {
        return ProvisioningStoreError::UserAlreadyExists;
    }
    unavailable(error)
}

fn unavailable(error: sqlx::Error) -> ProvisioningStoreError {
    ProvisioningStoreError::Unavailable(Box::new(error))
}
