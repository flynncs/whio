use async_trait::async_trait;
use chrono::{DateTime, Utc};
use sqlx::PgPool;
use uuid::Uuid;

use super::postgres::{ACCOUNT_COLUMNS, account};
use crate::features::auth::app_logins::domain::{Facade, FacadeAccountId};
use crate::features::auth::app_logins::provisioning::{
    FacadeProvisioningStore, FacadeProvisioningStoreError, NewAppPassword, OwnedFacadeAccount,
};
use crate::features::auth::users::domain::UserId;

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
    ) -> Result<DateTime<Utc>, FacadeProvisioningStoreError> {
        sqlx::query_scalar(
            "INSERT INTO facade_accounts (id, user_id, facade, username, label)
             VALUES ($1, $2, $3, $4, $5)
             RETURNING created_at",
        )
        .bind(id.as_uuid())
        .bind(user_id.as_uuid())
        .bind(facade.as_str())
        .bind(username)
        .bind(label)
        .fetch_one(&self.pool)
        .await
        .map_err(|error| {
            if let sqlx::Error::Database(database_error) = &error
                && database_error.code().as_deref() == Some("23505")
            {
                return FacadeProvisioningStoreError::UsernameTaken;
            }
            unavailable(error)
        })
    }

    async fn active_account_owner(
        &self,
        id: FacadeAccountId,
    ) -> Result<Option<UserId>, FacadeProvisioningStoreError> {
        sqlx::query_scalar::<_, Uuid>(
            "SELECT user_id FROM facade_accounts WHERE id = $1 AND revoked_at IS NULL",
        )
        .bind(id.as_uuid())
        .fetch_optional(&self.pool)
        .await
        .map(|owner| owner.map(UserId::from_uuid))
        .map_err(unavailable)
    }

    async fn insert_app_password(
        &self,
        password: NewAppPassword,
    ) -> Result<(), FacadeProvisioningStoreError> {
        insert_password(&self.pool, &password).await
    }

    async fn replace_app_passwords(
        &self,
        password: NewAppPassword,
    ) -> Result<(), FacadeProvisioningStoreError> {
        let mut transaction = self.pool.begin().await.map_err(unavailable)?;
        sqlx::query(
            "UPDATE facade_app_passwords SET revoked_at = CURRENT_TIMESTAMP
             WHERE facade_account_id = $1 AND revoked_at IS NULL",
        )
        .bind(password.account_id.as_uuid())
        .execute(&mut *transaction)
        .await
        .map_err(unavailable)?;
        insert_password(&mut *transaction, &password).await?;
        transaction.commit().await.map_err(unavailable)
    }

    async fn list_accounts(
        &self,
        user_id: UserId,
    ) -> Result<Vec<OwnedFacadeAccount>, FacadeProvisioningStoreError> {
        let rows: Vec<(Uuid, Uuid, String, String, String, bool, DateTime<Utc>)> =
            sqlx::query_as(&format!(
                "SELECT {ACCOUNT_COLUMNS}, a.created_at FROM facade_accounts a
             WHERE a.user_id = $1 AND a.revoked_at IS NULL
             ORDER BY a.facade, lower(a.username), a.id"
            ))
            .bind(user_id.as_uuid())
            .fetch_all(&self.pool)
            .await
            .map_err(unavailable)?;
        rows.into_iter()
            .map(
                |(id, user_id, facade, username, label, migrated, created_at)| {
                    account((id, user_id, facade, username, label, migrated))
                        .map(|account| OwnedFacadeAccount {
                            account,
                            created_at,
                        })
                        .map_err(|error| FacadeProvisioningStoreError::Unavailable(Box::new(error)))
                },
            )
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

    async fn revoke_account_of(
        &self,
        user_id: UserId,
        id: FacadeAccountId,
    ) -> Result<bool, FacadeProvisioningStoreError> {
        let result = sqlx::query(
            "UPDATE facade_accounts SET revoked_at = CURRENT_TIMESTAMP
             WHERE id = $1 AND user_id = $2 AND revoked_at IS NULL",
        )
        .bind(id.as_uuid())
        .bind(user_id.as_uuid())
        .execute(&self.pool)
        .await
        .map_err(unavailable)?;
        Ok(result.rows_affected() > 0)
    }
}

async fn insert_password<'e>(
    executor: impl sqlx::PgExecutor<'e>,
    password: &NewAppPassword,
) -> Result<(), FacadeProvisioningStoreError> {
    sqlx::query(
        "INSERT INTO facade_app_passwords
             (id, facade_account_id, label, encrypted_secret, secret_context)
         VALUES ($1, $2, $3, $4, $1)",
    )
    .bind(password.id)
    .bind(password.account_id.as_uuid())
    .bind(&password.label)
    .bind(&password.encrypted_secret)
    .execute(executor)
    .await
    .map_err(unavailable)?;
    Ok(())
}

fn unavailable(error: sqlx::Error) -> FacadeProvisioningStoreError {
    FacadeProvisioningStoreError::Unavailable(Box::new(error))
}
