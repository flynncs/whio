use std::sync::Arc;

use base64::{Engine, engine::general_purpose::STANDARD_NO_PAD};
use sqlx::PgPool;
use uuid::Uuid;

use whio::auth::{
    Access,
    app_logins::{self, Facade},
    sessions,
    users::{self, LoginThrottleConfig, secrets::CredentialKey},
};

pub const TEST_USERNAME: &str = "test-user";
pub const TEST_PASSWORD: &str = "integration-test-password";
pub const NATIVE_AUTH_QUERY: &str = "?u=test-user&p=integration-test-password&v=1.16.1&c=whio-test";

pub fn test_credential_key() -> CredentialKey {
    CredentialKey::from_base64(&STANDARD_NO_PAD.encode([7u8; 32])).expect("valid test key")
}

pub fn access_for_pool(pool: PgPool, key: CredentialKey) -> Access {
    Access {
        directory: Arc::new(users::directory(pool.clone())),
        native: Arc::new(sessions::service(pool.clone())),
        facades: Arc::new(app_logins::credentials(
            pool,
            key,
            LoginThrottleConfig::default(),
        )),
    }
}

pub async fn seeded_access(pool: PgPool) -> (Access, Uuid, CredentialKey) {
    let key = test_credential_key();
    if let Some(existing_id) =
        sqlx::query_scalar::<_, Uuid>("SELECT id FROM users WHERE username = $1")
            .bind(TEST_USERNAME)
            .fetch_optional(&pool)
            .await
            .expect("lookup test user")
    {
        return (access_for_pool(pool, key.clone()), existing_id, key);
    }
    let user_id = users::provision(pool.clone())
        .create_user(TEST_USERNAME, "Integration Test")
        .await
        .expect("create test user");
    let prov = app_logins::provision(pool.clone());
    for facade in [Facade::Subsonic, Facade::Navidrome] {
        prov.create_account_with_known_secret(
            &key,
            TEST_USERNAME,
            facade,
            TEST_USERNAME,
            "test",
            TEST_PASSWORD,
        )
        .await
        .expect("seed facade login");
    }
    (access_for_pool(pool, key.clone()), user_id, key)
}
