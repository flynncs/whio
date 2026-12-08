use async_trait::async_trait;
use sqlx::PgPool;
use uuid::Uuid;

use super::repository::{CredentialStoreError, FacadeAccountRepository};
use crate::features::auth::app_logins::domain::{
    Facade, FacadeAccount, FacadeAccountId, StoredAppPassword,
};
use crate::features::auth::users::domain::UserId;

pub struct PostgresFacadeAccountRepository {
    pool: PgPool,
}

impl PostgresFacadeAccountRepository {
    pub fn new(pool: PgPool) -> Self {
        Self { pool }
    }
}

type AccountRow = (Uuid, Uuid, String, String, String, bool);

pub(super) const ACCOUNT_COLUMNS: &str =
    "a.id, a.user_id, a.facade, a.username, a.label, a.migrated";

pub(super) fn account(row: AccountRow) -> Result<FacadeAccount, CredentialStoreError> {
    let (id, user_id, facade, username, label, migrated) = row;
    Ok(FacadeAccount {
        id: FacadeAccountId::from_uuid(id),
        user_id: UserId::from_uuid(user_id),
        facade: Facade::parse(&facade).ok_or(CredentialStoreError::InvalidData)?,
        username,
        label,
        migrated,
    })
}

fn unavailable(_: sqlx::Error) -> CredentialStoreError {
    CredentialStoreError::Unavailable
}

#[async_trait]
impl FacadeAccountRepository for PostgresFacadeAccountRepository {
    async fn find_active_account(
        &self,
        facade: Facade,
        username: &str,
    ) -> Result<Option<FacadeAccount>, CredentialStoreError> {
        sqlx::query_as::<_, AccountRow>(&format!(
            "SELECT {ACCOUNT_COLUMNS} FROM facade_accounts a
             WHERE a.facade = $1 AND lower(a.username) = lower($2) AND a.revoked_at IS NULL"
        ))
        .bind(facade.as_str())
        .bind(username)
        .fetch_optional(&self.pool)
        .await
        .map_err(unavailable)?
        .map(account)
        .transpose()
    }

    async fn list_active_app_passwords(
        &self,
        account_id: FacadeAccountId,
    ) -> Result<Vec<StoredAppPassword>, CredentialStoreError> {
        let rows = sqlx::query_as::<_, (Uuid, Uuid, Uuid, Vec<u8>)>(
            r#"
            SELECT id, facade_account_id, secret_context, encrypted_secret
            FROM facade_app_passwords
            WHERE facade_account_id = $1 AND revoked_at IS NULL
            ORDER BY created_at, id
            "#,
        )
        .bind(account_id.as_uuid())
        .fetch_all(&self.pool)
        .await
        .map_err(unavailable)?;

        Ok(rows
            .into_iter()
            .map(
                |(id, account_id, secret_context, encrypted_secret)| StoredAppPassword {
                    id,
                    account_id: FacadeAccountId::from_uuid(account_id),
                    secret_context,
                    encrypted_secret,
                },
            )
            .collect())
    }

    async fn find_account_by_app_password(
        &self,
        credential_id: Uuid,
    ) -> Result<Option<FacadeAccount>, CredentialStoreError> {
        sqlx::query_as::<_, AccountRow>(&format!(
            "SELECT {ACCOUNT_COLUMNS}
             FROM facade_app_passwords p
             JOIN facade_accounts a ON a.id = p.facade_account_id
             WHERE p.id = $1 AND p.revoked_at IS NULL AND a.revoked_at IS NULL"
        ))
        .bind(credential_id)
        .fetch_optional(&self.pool)
        .await
        .map_err(unavailable)?
        .map(account)
        .transpose()
    }

    async fn find_account_by_api_key(
        &self,
        digest: [u8; 32],
    ) -> Result<Option<FacadeAccount>, CredentialStoreError> {
        sqlx::query_as::<_, AccountRow>(&format!(
            "SELECT {ACCOUNT_COLUMNS}
             FROM facade_api_keys k
             JOIN facade_accounts a ON a.id = k.facade_account_id
             WHERE k.lookup_digest = $1 AND k.revoked_at IS NULL AND a.revoked_at IS NULL"
        ))
        .bind(digest.as_slice())
        .fetch_optional(&self.pool)
        .await
        .map_err(unavailable)?
        .map(account)
        .transpose()
    }
}
