use super::PostgresCredentialRepository;
use super::provisioning::PostgresProvisioningStore;
use super::repository::{CredentialRepository, CredentialStoreError};
use crate::features::auth::users::domain::{UserId, UserRole};
use crate::features::auth::users::provisioning::{
    ProvisioningError, ProvisioningService, ProvisioningStore,
};
use sqlx::PgPool;
use std::sync::Arc;
use uuid::Uuid;

async fn insert_user(pool: &PgPool, id: Uuid, username: &str) {
    sqlx::query("INSERT INTO users (id, username, display_name) VALUES ($1, $2, $3)")
        .bind(id)
        .bind(username)
        .bind("Display Name")
        .execute(pool)
        .await
        .unwrap();
}

#[sqlx::test(migrator = "whio_db::MIGRATOR")]

async fn users_are_found_case_insensitively_and_stored_form_is_preserved(pool: PgPool) {
    let user_id = Uuid::now_v7();
    insert_user(&pool, user_id, "Flynn").await;
    let repository = PostgresCredentialRepository::new(pool);

    let found = repository
        .find_user_by_username("fLyNn")
        .await
        .unwrap()
        .expect("case-insensitive match");

    assert_eq!(found.id.as_uuid(), user_id);
    assert_eq!(found.username, "Flynn");

    assert!(
        repository
            .find_user_by_username("nobody")
            .await
            .unwrap()
            .is_none()
    );
}

#[sqlx::test(migrator = "whio_db::MIGRATOR")]
async fn migration_backfills_existing_users_as_members(pool: PgPool) {
    let id = Uuid::now_v7();
    sqlx::query("INSERT INTO users (id, username, display_name) VALUES ($1, 'legacy', 'Legacy')")
        .bind(id)
        .execute(&pool)
        .await
        .unwrap();

    let stored: String = sqlx::query_scalar("SELECT role FROM users WHERE id = $1")
        .bind(id)
        .fetch_one(&pool)
        .await
        .unwrap();
    assert_eq!(stored, "member");

    let repository = PostgresCredentialRepository::new(pool);
    let user = repository
        .find_user_by_username("legacy")
        .await
        .unwrap()
        .expect("row inserted before the role column existed");
    assert_eq!(user.role, UserRole::Member);
}

#[sqlx::test(migrator = "whio_db::MIGRATOR")]
async fn role_round_trips_through_storage(pool: PgPool) {
    let id = Uuid::now_v7();
    insert_user(&pool, id, "flynn").await;

    let store = PostgresProvisioningStore::new(pool.clone());
    store
        .set_role(UserId::from_uuid(id), UserRole::Admin)
        .await
        .unwrap();

    let repository = PostgresCredentialRepository::new(pool.clone());
    let user = repository
        .find_user_by_username("flynn")
        .await
        .unwrap()
        .expect("user exists");
    assert_eq!(user.role, UserRole::Admin);

    let fresh_connection = PostgresCredentialRepository::new(pool);
    let listed = fresh_connection.list_users().await.unwrap();
    assert_eq!(listed.len(), 1);
    assert_eq!(listed[0].id, UserId::from_uuid(id));
    assert_eq!(listed[0].role, UserRole::Admin);
}

#[sqlx::test(migrator = "whio_db::MIGRATOR")]
async fn assign_admin_is_idempotent_and_reports_the_role(pool: PgPool) {
    let service = ProvisioningService::new(Arc::new(PostgresProvisioningStore::new(pool.clone())));
    service.create_user("flynn", "Flynn").await.unwrap();

    assert_eq!(
        service.assign_admin("flynn").await.unwrap(),
        UserRole::Admin
    );
    assert_eq!(
        service.assign_admin("fLyNn").await.unwrap(),
        UserRole::Admin
    );
    assert!(matches!(
        service.assign_admin("nobody").await,
        Err(ProvisioningError::UserNotFound)
    ));

    let repository = PostgresCredentialRepository::new(pool);
    let listed = repository.list_users().await.unwrap();
    assert_eq!(listed.len(), 1);
    assert_eq!(listed[0].role, UserRole::Admin);
}

#[sqlx::test(migrator = "whio_db::MIGRATOR")]
async fn unknown_stored_role_is_invalid_data(pool: PgPool) {
    let rejected = sqlx::query(
        "INSERT INTO users (id, username, display_name, role) VALUES ($1, 'root-user', 'Root', 'root')",
    )
    .bind(Uuid::now_v7())
    .execute(&pool)
    .await;
    assert!(
        rejected.is_err(),
        "the CHECK constraint must reject roles outside the allowlist"
    );

    assert_eq!(UserRole::parse("root"), None);
    assert_eq!(UserRole::parse("Admin"), None);

    sqlx::query("ALTER TABLE users DROP CONSTRAINT users_role_check")
        .execute(&pool)
        .await
        .unwrap();
    let id = Uuid::now_v7();
    sqlx::query(
        "INSERT INTO users (id, username, display_name, role) VALUES ($1, 'legacy-root', 'Root', 'root')",
    )
    .bind(id)
    .execute(&pool)
    .await
    .unwrap();

    let repository = PostgresCredentialRepository::new(pool);
    assert_eq!(
        repository
            .find_user_by_username("legacy-root")
            .await
            .unwrap_err(),
        CredentialStoreError::InvalidData
    );
    assert_eq!(
        repository.list_users().await.unwrap_err(),
        CredentialStoreError::InvalidData
    );
}
