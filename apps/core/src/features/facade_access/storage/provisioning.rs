use async_trait::async_trait;
use sqlx::PgPool;
use uuid::Uuid;

use super::postgres::{ACCOUNT_COLUMNS, account};
use crate::features::facade_access::domain::{Facade, FacadeAccount, FacadeAccountId};
use crate::features::facade_access::provisioning::{
    FacadeProvisioningStore, FacadeProvisioningStoreError,
};
use crate::features::identity::domain::UserId;

pub(super) struct PostgresFacadeProvisioningStore {
    pool: PgPool,
}

impl PostgresFacadeProvisioningStore {
    pub(super) fn new(pool: PgPool) -> Self {
        Self { pool }
    }
}

#[async_trait]
impl FacadeProvisioningStore for PostgresFacadeProvisioningStore {
    async fn user_id(
        &self,
        username: &str,
    ) -> Result<Option<UserId>, FacadeProvisioningStoreError> {
        sqlx::query_scalar::<_, Uuid>("SELECT id FROM users WHERE lower(username) = lower($1)")
            .bind(username)
            .fetch_optional(&self.pool)
            .await
            .map(|id| id.map(UserId::from_uuid))
            .map_err(unavailable)
    }

    async fn insert_account(
        &self,
        id: FacadeAccountId,
        user_id: UserId,
        facade: Facade,
        username: &str,
        label: &str,
    ) -> Result<(), FacadeProvisioningStoreError> {
        sqlx::query(
            "INSERT INTO facade_accounts (id, user_id, facade, username, label)
             VALUES ($1, $2, $3, $4, $5)",
        )
        .bind(id.as_uuid())
        .bind(user_id.as_uuid())
        .bind(facade.as_str())
        .bind(username)
        .bind(label)
        .execute(&self.pool)
        .await
        .map_err(|error| {
            if let sqlx::Error::Database(database_error) = &error
                && database_error.code().as_deref() == Some("23505")
            {
                return FacadeProvisioningStoreError::UsernameTaken;
            }
            unavailable(error)
        })?;
        Ok(())
    }

    async fn account_active(
        &self,
        id: FacadeAccountId,
    ) -> Result<bool, FacadeProvisioningStoreError> {
        sqlx::query_scalar::<_, bool>(
            "SELECT EXISTS (SELECT 1 FROM facade_accounts WHERE id = $1 AND revoked_at IS NULL)",
        )
        .bind(id.as_uuid())
        .fetch_one(&self.pool)
        .await
        .map_err(unavailable)
    }

    async fn insert_app_password(
        &self,
        id: Uuid,
        account_id: FacadeAccountId,
        label: &str,
        encrypted_secret: Vec<u8>,
        secret_context: Uuid,
    ) -> Result<(), FacadeProvisioningStoreError> {
        sqlx::query(
            "INSERT INTO facade_app_passwords
                 (id, facade_account_id, label, encrypted_secret, secret_context)
             VALUES ($1, $2, $3, $4, $5)",
        )
        .bind(id)
        .bind(account_id.as_uuid())
        .bind(label)
        .bind(encrypted_secret)
        .bind(secret_context)
        .execute(&self.pool)
        .await
        .map_err(unavailable)?;
        Ok(())
    }

    async fn list_accounts(
        &self,
        user_id: UserId,
    ) -> Result<Vec<FacadeAccount>, FacadeProvisioningStoreError> {
        let rows = sqlx::query_as(&format!(
            "SELECT {ACCOUNT_COLUMNS} FROM facade_accounts a
             WHERE a.user_id = $1 AND a.revoked_at IS NULL
             ORDER BY a.facade, lower(a.username), a.id"
        ))
        .bind(user_id.as_uuid())
        .fetch_all(&self.pool)
        .await
        .map_err(unavailable)?;
        rows.into_iter()
            .map(|row| {
                account(row)
                    .map_err(|error| FacadeProvisioningStoreError::Unavailable(Box::new(error)))
            })
            .collect()
    }

    async fn revoke(&self, id: Uuid) -> Result<bool, FacadeProvisioningStoreError> {
        for statement in [
            "UPDATE facade_accounts SET revoked_at = CURRENT_TIMESTAMP WHERE id = $1 AND revoked_at IS NULL",
            "UPDATE facade_app_passwords SET revoked_at = CURRENT_TIMESTAMP WHERE id = $1 AND revoked_at IS NULL",
            "UPDATE facade_api_keys SET revoked_at = CURRENT_TIMESTAMP WHERE id = $1 AND revoked_at IS NULL",
        ] {
            let result = sqlx::query(statement)
                .bind(id)
                .execute(&self.pool)
                .await
                .map_err(unavailable)?;
            if result.rows_affected() > 0 {
                return Ok(true);
            }
        }
        Ok(false)
    }
}

fn unavailable(error: sqlx::Error) -> FacadeProvisioningStoreError {
    FacadeProvisioningStoreError::Unavailable(Box::new(error))
}
