use std::borrow::Cow;

use base64::Engine;
use base64::engine::general_purpose::STANDARD_NO_PAD;
use sqlx::PgPool;
use uuid::Uuid;

use super::PostgresFacadeAccountRepository;
use super::repository::FacadeAccountRepository;
use crate::features::auth::app_logins::domain::{Facade, FacadeAccountId, PresentedAuth};
use crate::features::auth::app_logins::provisioning::FacadeProvisioningError;
use crate::features::auth::users::LoginThrottleConfig;
use crate::features::auth::users::secrets::{
    CredentialKey, decrypt_secret, encrypt_secret, generate_app_secret, lookup_digest,
};
use crate::features::auth::users::service::AuthError;
use whio_platform::request::{RequestContext, RequestId};

fn test_key() -> CredentialKey {
    CredentialKey::from_base64(&STANDARD_NO_PAD.encode([11u8; 32])).expect("valid test key")
}

fn context() -> RequestContext {
    RequestContext::new(RequestId::generate())
}

async fn insert_user(pool: &PgPool, username: &str) -> Uuid {
    let id = Uuid::now_v7();
    sqlx::query("INSERT INTO users (id, username, display_name) VALUES ($1, $2, $3)")
        .bind(id)
        .bind(username)
        .bind("Display Name")
        .execute(pool)
        .await
        .unwrap();
    id
}

fn password(username: &str, password: &str) -> PresentedAuth {
    PresentedAuth::Password {
        username: username.to_owned(),
        password: password.to_owned(),
    }
}

#[sqlx::test(migrator = "whio_db::MIGRATOR")]
async fn an_account_opens_only_its_own_facade(pool: PgPool) {
    insert_user(&pool, "flynn").await;
    let key = test_key();
    let provisioning = super::provisioning_service(pool.clone());
    let issued = provisioning
        .create_account(
            &key,
            "flynn",
            Facade::Subsonic,
            "flynn-navibeat",
            "NaviBeat",
        )
        .await
        .unwrap();
    let service = super::credentials(pool, key, LoginThrottleConfig::default());

    let principal = service
        .authenticate(
            Facade::Subsonic,
            &password("FLYNN-NaviBeat", &issued.secret),
            &context(),
        )
        .await
        .expect("subsonic login");
    assert_eq!(principal.account_id, issued.account_id);
    assert_eq!(principal.username, "flynn-navibeat");

    assert_eq!(
        service
            .authenticate(
                Facade::Navidrome,
                &password("flynn-navibeat", &issued.secret),
                &context(),
            )
            .await,
        Err(AuthError::InvalidCredentials)
    );
    assert_eq!(
        service
            .authenticate(
                Facade::Subsonic,
                &password("flynn", &issued.secret),
                &context()
            )
            .await,
        Err(AuthError::InvalidCredentials),
        "the native username is not a facade login"
    );
}

#[sqlx::test(migrator = "whio_db::MIGRATOR")]
async fn usernames_are_unique_per_facade_among_active_accounts(pool: PgPool) {
    insert_user(&pool, "flynn").await;
    insert_user(&pool, "other").await;
    let key = test_key();
    let provisioning = super::provisioning_service(pool);

    let first = provisioning
        .create_account(&key, "flynn", Facade::Subsonic, "phone", "phone")
        .await
        .unwrap();
    assert!(matches!(
        provisioning
            .create_account(&key, "other", Facade::Subsonic, "PHONE", "phone")
            .await,
        Err(FacadeProvisioningError::UsernameTaken)
    ));
    provisioning
        .create_account(&key, "other", Facade::Navidrome, "phone", "phone")
        .await
        .expect("the same name is free on another facade");

    assert!(
        provisioning
            .revoke(first.account_id.as_uuid())
            .await
            .unwrap()
    );
    provisioning
        .create_account(&key, "other", Facade::Subsonic, "phone", "phone")
        .await
        .expect("a revoked account frees its name");
    assert!(matches!(
        provisioning
            .create_account(&key, "nobody", Facade::Subsonic, "x", "x")
            .await,
        Err(FacadeProvisioningError::UserNotFound)
    ));
}

#[sqlx::test(migrator = "whio_db::MIGRATOR")]
async fn revoking_an_account_revokes_every_credential_under_it(pool: PgPool) {
    insert_user(&pool, "flynn").await;
    let key = test_key();
    let provisioning = super::provisioning_service(pool.clone());
    let issued = provisioning
        .create_account(&key, "flynn", Facade::Navidrome, "feishin", "Feishin")
        .await
        .unwrap();
    let second = provisioning
        .add_app_password(&key, issued.account_id, "rotated")
        .await
        .unwrap();
    let service = super::credentials(pool, key.clone(), LoginThrottleConfig::default());

    for secret in [&issued.secret, &second.secret] {
        assert!(
            service
                .authenticate(Facade::Navidrome, &password("feishin", secret), &context())
                .await
                .is_ok()
        );
    }
    assert!(
        service
            .active_credential(Facade::Navidrome, second.credential_id)
            .await
            .unwrap()
            .is_some()
    );

    assert!(provisioning.revoke(issued.credential_id).await.unwrap());
    assert_eq!(
        service
            .authenticate(
                Facade::Navidrome,
                &password("feishin", &issued.secret),
                &context()
            )
            .await,
        Err(AuthError::InvalidCredentials)
    );

    assert!(
        provisioning
            .revoke(issued.account_id.as_uuid())
            .await
            .unwrap()
    );
    assert_eq!(
        service
            .authenticate(
                Facade::Navidrome,
                &password("feishin", &second.secret),
                &context()
            )
            .await,
        Err(AuthError::InvalidCredentials)
    );
    assert!(
        service
            .active_credential(Facade::Navidrome, second.credential_id)
            .await
            .unwrap()
            .is_none(),
        "navidrome session tokens die with their account"
    );
    assert!(matches!(
        provisioning
            .add_app_password(&key, issued.account_id, "late")
            .await,
        Err(FacadeProvisioningError::AccountNotFound)
    ));
    assert!(!provisioning.revoke(Uuid::now_v7()).await.unwrap());
}

#[sqlx::test(migrator = "whio_db::MIGRATOR")]
async fn api_key_lookups_match_active_digests_on_active_accounts_only(pool: PgPool) {
    insert_user(&pool, "flynn").await;
    let provisioning = super::provisioning_service(pool.clone());
    let issued = provisioning
        .create_account(&test_key(), "flynn", Facade::Subsonic, "flynn", "keys")
        .await
        .unwrap();

    let active = generate_app_secret();
    let revoked = generate_app_secret();
    for (secret, revoked_at) in [(&active, None), (&revoked, Some(chrono::Utc::now()))] {
        sqlx::query(
            "INSERT INTO facade_api_keys (id, facade_account_id, label, lookup_digest, revoked_at)
             VALUES ($1, $2, 'test', $3, $4)",
        )
        .bind(Uuid::now_v7())
        .bind(issued.account_id.as_uuid())
        .bind(lookup_digest(secret).as_slice())
        .bind(revoked_at)
        .execute(&pool)
        .await
        .unwrap();
    }

    let repository = PostgresFacadeAccountRepository::new(pool);
    let found = repository
        .find_account_by_api_key(lookup_digest(&active))
        .await
        .unwrap()
        .expect("active digest resolves");
    assert_eq!(found.id, issued.account_id);
    assert!(
        repository
            .find_account_by_api_key(lookup_digest(&revoked))
            .await
            .unwrap()
            .is_none()
    );

    provisioning
        .revoke(issued.account_id.as_uuid())
        .await
        .unwrap();
    assert!(
        repository
            .find_account_by_api_key(lookup_digest(&active))
            .await
            .unwrap()
            .is_none(),
        "a revoked account's keys stop resolving"
    );
}

#[sqlx::test(migrator = "whio_db::MIGRATOR")]
async fn app_password_listing_is_active_only_ordered_and_round_trips(pool: PgPool) {
    insert_user(&pool, "flynn").await;
    let key = test_key();
    let provisioning = super::provisioning_service(pool.clone());
    let first = provisioning
        .create_account(&key, "flynn", Facade::Subsonic, "flynn", "first")
        .await
        .unwrap();
    let second = provisioning
        .add_app_password(&key, first.account_id, "second")
        .await
        .unwrap();
    let revoked = provisioning
        .add_app_password(&key, first.account_id, "revoked")
        .await
        .unwrap();
    provisioning.revoke(revoked.credential_id).await.unwrap();

    let repository = PostgresFacadeAccountRepository::new(pool);
    let listed = repository
        .list_active_app_passwords(first.account_id)
        .await
        .unwrap();
    assert_eq!(
        listed.iter().map(|c| c.id).collect::<Vec<_>>(),
        vec![first.credential_id, second.credential_id]
    );
    for (credential, expected) in listed.iter().zip([&first.secret, &second.secret]) {
        let recovered = decrypt_secret(
            &key,
            &credential.encrypted_secret,
            credential.secret_context.as_bytes(),
        )
        .expect("round trip through storage preserves decryptability");
        assert_eq!(recovered, expected.as_bytes());
    }
    assert!(
        repository
            .list_active_app_passwords(FacadeAccountId::from_uuid(Uuid::now_v7()))
            .await
            .unwrap()
            .is_empty()
    );
}

// the backfill runs against rows written under the pre-facade schema
#[sqlx::test(migrations = false)]
async fn migration_moves_existing_credentials_onto_both_facades(pool: PgPool) {
    let full = sqlx::migrate!("../db/migrations");
    let mut before = sqlx::migrate!("../db/migrations");
    before.migrations = Cow::Owned(
        full.migrations
            .iter()
            .filter(|migration| migration.version < 43)
            .cloned()
            .collect(),
    );
    before.run(&pool).await.unwrap();

    let key = test_key();
    let flynn = insert_user(&pool, "Flynn").await;
    let idle = insert_user(&pool, "idle").await;
    let credential = Uuid::now_v7();
    let secret = generate_app_secret();
    sqlx::query(
        "INSERT INTO subsonic_app_passwords (id, user_id, label, encrypted_secret)
         VALUES ($1, $2, 'feishin', $3)",
    )
    .bind(credential)
    .bind(flynn)
    .bind(encrypt_secret(&key, secret.as_bytes(), credential.as_bytes()).unwrap())
    .execute(&pool)
    .await
    .unwrap();
    let api_key = generate_app_secret();
    sqlx::query(
        "INSERT INTO api_credentials (id, user_id, label, lookup_digest)
         VALUES ($1, $2, 'script', $3)",
    )
    .bind(Uuid::now_v7())
    .bind(flynn)
    .bind(lookup_digest(&api_key).as_slice())
    .execute(&pool)
    .await
    .unwrap();

    full.run(&pool).await.unwrap();

    let accounts: Vec<(Uuid, String, String, bool)> = sqlx::query_as(
        "SELECT user_id, facade, username, migrated FROM facade_accounts ORDER BY facade",
    )
    .fetch_all(&pool)
    .await
    .unwrap();
    assert_eq!(
        accounts,
        vec![
            (flynn, "navidrome".to_owned(), "Flynn".to_owned(), true),
            (flynn, "subsonic".to_owned(), "Flynn".to_owned(), true),
        ],
        "only users holding credentials get accounts"
    );
    assert!(!accounts.iter().any(|(user, ..)| *user == idle));

    let service = super::credentials(pool.clone(), key, LoginThrottleConfig::default());
    for facade in [Facade::Subsonic, Facade::Navidrome] {
        let principal = service
            .authenticate(facade, &password("flynn", &secret), &context())
            .await
            .unwrap_or_else(|error| panic!("{facade}: {error}"));
        assert_eq!(principal.user_id.as_uuid(), flynn);
        assert_eq!(principal.facade, facade);
    }
    assert!(
        service
            .active_credential(Facade::Navidrome, credential)
            .await
            .unwrap()
            .is_some(),
        "navidrome copies keep the original id, so issued session tokens survive"
    );
    assert!(
        service
            .authenticate(
                Facade::Subsonic,
                &PresentedAuth::ApiKey {
                    secret: api_key.clone()
                },
                &context()
            )
            .await
            .is_ok()
    );
    assert_eq!(
        service
            .authenticate(
                Facade::Navidrome,
                &PresentedAuth::ApiKey { secret: api_key },
                &context()
            )
            .await,
        Err(AuthError::InvalidCredentials),
        "api keys move to the subsonic account only"
    );

    for table in ["subsonic_app_passwords", "api_credentials"] {
        let exists: bool = sqlx::query_scalar("SELECT to_regclass($1) IS NOT NULL")
            .bind(table)
            .fetch_one(&pool)
            .await
            .unwrap();
        assert!(!exists, "{table} is dropped");
    }
}
