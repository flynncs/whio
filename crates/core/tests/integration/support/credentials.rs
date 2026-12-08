// fixtures are a toolbox; each suite uses a subset
#![allow(dead_code)]

use std::{
    collections::HashMap,
    sync::{Arc, Mutex},
};

use async_trait::async_trait;
use base64::Engine;
use base64::engine::general_purpose::STANDARD_NO_PAD;
use uuid::Uuid;
use whio_core::features::auth::Access;
use whio_core::features::auth::app_logins::{
    Facade, FacadeAccount, FacadeCredentialService,
    test_support::{FacadeAccountRepository, StoredAppPassword, account_id},
};
use whio_core::features::auth::users::{
    LoginThrottleConfig,
    domain::{User, UserId, UserRole},
    secrets::{CredentialKey, encrypt_secret, generate_app_secret, lookup_digest},
    service::UserDirectory,
    test_support::{CredentialRepository, CredentialStoreError},
};

pub const TEST_USERNAME: &str = "test-user";
pub const TEST_PASSWORD: &str = "whio-test-password";
pub const NATIVE_AUTH_QUERY: &str = "?u=test-user&v=1.16.1&c=integration-test&p=whio-test-password";

/// Both credential planes over one in-memory store.
pub fn memory_access(
    store: Arc<MemoryCredentialStore>,
    key: CredentialKey,
    throttle: LoginThrottleConfig,
) -> Access {
    Access {
        directory: Arc::new(UserDirectory::new(store.clone())),
        native: Arc::new(
            whio_core::features::auth::sessions::test_support::memory_service(Arc::new(
                whio_core::features::auth::sessions::test_support::MemoryNativeAuthStore::default(),
            )),
        ),
        facades: Arc::new(FacadeCredentialService::new(store, key, throttle)),
    }
}

pub fn credential_service() -> Access {
    let key =
        CredentialKey::from_base64(&STANDARD_NO_PAD.encode([11u8; 32])).expect("valid test key");
    let store = Arc::new(MemoryCredentialStore::new());
    let user_id = UserId::from_uuid(Uuid::now_v7());
    store.insert_user(User {
        id: user_id,
        username: TEST_USERNAME.to_owned(),
        display_name: "Integration Test".to_owned(),
        role: UserRole::Member,
    });
    store.insert_app_password(&key, TEST_PASSWORD, user_id);
    memory_access(store, key, LoginThrottleConfig::default())
}

pub fn credential_service_with_storage_failure() -> Access {
    let key =
        CredentialKey::from_base64(&STANDARD_NO_PAD.encode([11u8; 32])).expect("valid test key");
    let store = Arc::new(UnavailableCredentialStore);
    Access {
        directory: Arc::new(UserDirectory::new(store.clone())),
        native: Arc::new(
            whio_core::features::auth::sessions::test_support::memory_service(Arc::new(
                whio_core::features::auth::sessions::test_support::MemoryNativeAuthStore::default(),
            )),
        ),
        facades: Arc::new(FacadeCredentialService::new(
            store,
            key,
            LoginThrottleConfig::default(),
        )),
    }
}

struct UnavailableCredentialStore;

#[async_trait]
impl CredentialRepository for UnavailableCredentialStore {
    async fn find_user_by_username(
        &self,
        _username: &str,
    ) -> Result<Option<User>, CredentialStoreError> {
        Err(CredentialStoreError::Unavailable)
    }

    async fn list_users(&self) -> Result<Vec<User>, CredentialStoreError> {
        Err(CredentialStoreError::Unavailable)
    }

    async fn find_user_by_id(&self, _id: UserId) -> Result<Option<User>, CredentialStoreError> {
        Err(CredentialStoreError::Unavailable)
    }
}

#[async_trait]
impl FacadeAccountRepository for UnavailableCredentialStore {
    async fn find_active_account(
        &self,
        _facade: Facade,
        _username: &str,
    ) -> Result<Option<FacadeAccount>, CredentialStoreError> {
        Err(CredentialStoreError::Unavailable)
    }

    async fn list_active_app_passwords(
        &self,
        _account: whio_core::features::auth::app_logins::FacadeAccountId,
    ) -> Result<Vec<StoredAppPassword>, CredentialStoreError> {
        Err(CredentialStoreError::Unavailable)
    }

    async fn find_account_by_app_password(
        &self,
        _credential_id: Uuid,
    ) -> Result<Option<FacadeAccount>, CredentialStoreError> {
        Err(CredentialStoreError::Unavailable)
    }

    async fn find_account_by_api_key(
        &self,
        _digest: [u8; 32],
    ) -> Result<Option<FacadeAccount>, CredentialStoreError> {
        Err(CredentialStoreError::Unavailable)
    }
}

/// Users plus their facade accounts. App passwords land on a subsonic and a
/// navidrome account named after the user, as migrated passwords do.
pub struct MemoryCredentialStore {
    users: Mutex<HashMap<String, User>>,
    accounts: Mutex<Vec<FacadeAccount>>,
    api_keys: Mutex<Vec<([u8; 32], Uuid)>>,
    app_passwords: Mutex<Vec<StoredAppPassword>>,
}

impl MemoryCredentialStore {
    pub fn new() -> Self {
        Self {
            users: Mutex::new(HashMap::new()),
            accounts: Mutex::new(Vec::new()),
            api_keys: Mutex::new(Vec::new()),
            app_passwords: Mutex::new(Vec::new()),
        }
    }

    pub fn insert_user(&self, user: User) {
        self.users
            .lock()
            .expect("users lock")
            .insert(user.username.to_lowercase(), user);
    }

    fn account_for(&self, user_id: UserId, facade: Facade) -> FacadeAccount {
        let username = self
            .users
            .lock()
            .expect("users lock")
            .values()
            .find(|user| user.id == user_id)
            .map(|user| user.username.clone())
            .expect("facade accounts belong to a known user");
        let mut accounts = self.accounts.lock().expect("accounts lock");
        if let Some(account) = accounts
            .iter()
            .find(|account| account.user_id == user_id && account.facade == facade)
        {
            return account.clone();
        }
        let account = FacadeAccount {
            id: account_id(Uuid::now_v7()),
            user_id,
            facade,
            username: username.clone(),
            label: username,
            migrated: true,
        };
        accounts.push(account.clone());
        account
    }

    pub fn insert_api_key(&self, user_id: UserId, secret: &str) {
        let account = self.account_for(user_id, Facade::Subsonic);
        self.api_keys
            .lock()
            .expect("api keys lock")
            .push((lookup_digest(secret), account.id.as_uuid()));
    }

    pub fn insert_app_password(&self, key: &CredentialKey, secret: &str, user_id: UserId) {
        for facade in [Facade::Subsonic, Facade::Navidrome] {
            let account = self.account_for(user_id, facade);
            let credential_id = Uuid::now_v7();
            let encrypted_secret = encrypt_secret(key, secret.as_bytes(), credential_id.as_bytes())
                .expect("valid inputs");
            self.app_passwords
                .lock()
                .expect("app passwords lock")
                .push(StoredAppPassword {
                    id: credential_id,
                    account_id: account.id,
                    secret_context: credential_id,
                    encrypted_secret,
                });
        }
    }

    fn account(&self, id: Uuid) -> Option<FacadeAccount> {
        self.accounts
            .lock()
            .expect("accounts lock")
            .iter()
            .find(|account| account.id.as_uuid() == id)
            .cloned()
    }
}

impl Default for MemoryCredentialStore {
    fn default() -> Self {
        Self::new()
    }
}

#[async_trait]
impl CredentialRepository for MemoryCredentialStore {
    async fn find_user_by_username(
        &self,
        username: &str,
    ) -> Result<Option<User>, CredentialStoreError> {
        Ok(self
            .users
            .lock()
            .expect("users lock")
            .get(&username.to_lowercase())
            .cloned())
    }

    async fn list_users(&self) -> Result<Vec<User>, CredentialStoreError> {
        let mut users: Vec<User> = self
            .users
            .lock()
            .expect("users lock")
            .values()
            .cloned()
            .collect();
        users.sort_by(|a, b| {
            a.username
                .to_lowercase()
                .cmp(&b.username.to_lowercase())
                .then_with(|| a.id.as_uuid().cmp(&b.id.as_uuid()))
        });
        Ok(users)
    }

    async fn find_user_by_id(&self, id: UserId) -> Result<Option<User>, CredentialStoreError> {
        Ok(self
            .users
            .lock()
            .expect("users lock")
            .values()
            .find(|user| user.id == id)
            .cloned())
    }
}

#[async_trait]
impl FacadeAccountRepository for MemoryCredentialStore {
    async fn find_active_account(
        &self,
        facade: Facade,
        username: &str,
    ) -> Result<Option<FacadeAccount>, CredentialStoreError> {
        Ok(self
            .accounts
            .lock()
            .expect("accounts lock")
            .iter()
            .find(|account| {
                account.facade == facade && account.username.eq_ignore_ascii_case(username)
            })
            .cloned())
    }

    async fn list_active_app_passwords(
        &self,
        account: whio_core::features::auth::app_logins::FacadeAccountId,
    ) -> Result<Vec<StoredAppPassword>, CredentialStoreError> {
        Ok(self
            .app_passwords
            .lock()
            .expect("app passwords lock")
            .iter()
            .filter(|credential| credential.account_id == account)
            .cloned()
            .collect())
    }

    async fn find_account_by_app_password(
        &self,
        credential_id: Uuid,
    ) -> Result<Option<FacadeAccount>, CredentialStoreError> {
        let account = self
            .app_passwords
            .lock()
            .expect("app passwords lock")
            .iter()
            .find(|credential| credential.id == credential_id)
            .map(|credential| credential.account_id.as_uuid());
        Ok(account.and_then(|id| self.account(id)))
    }

    async fn find_account_by_api_key(
        &self,
        digest: [u8; 32],
    ) -> Result<Option<FacadeAccount>, CredentialStoreError> {
        let account = self
            .api_keys
            .lock()
            .expect("api keys lock")
            .iter()
            .find(|(stored, _)| *stored == digest)
            .map(|(_, account)| *account);
        Ok(account.and_then(|id| self.account(id)))
    }
}

fn test_credential_key() -> CredentialKey {
    CredentialKey::from_base64(&STANDARD_NO_PAD.encode([11u8; 32])).expect("valid test key")
}

// a service whose store knows `flynn` plus one api key; returns the secret
pub fn credential_service_with_known_api_key() -> (Access, String) {
    let key = test_credential_key();
    let store = Arc::new(MemoryCredentialStore::new());
    let user_id = UserId::from_uuid(Uuid::now_v7());
    store.insert_user(User {
        id: user_id,
        username: "flynn".to_owned(),
        display_name: "Flynn".to_owned(),
        role: UserRole::Member,
    });

    let secret = generate_app_secret();
    store.insert_api_key(user_id, &secret);

    (
        memory_access(store, key, LoginThrottleConfig::default()),
        secret,
    )
}

// a service whose store knows `flynn` plus one recoverable app password
pub fn credential_service_with_known_app_password() -> (Access, String) {
    credential_service_with_known_app_password_and_throttle(LoginThrottleConfig::default())
}

pub fn credential_service_with_known_app_password_and_throttle(
    throttle: LoginThrottleConfig,
) -> (Access, String) {
    let key = test_credential_key();
    let store = Arc::new(MemoryCredentialStore::new());
    let user_id = UserId::from_uuid(Uuid::now_v7());
    store.insert_user(User {
        id: user_id,
        username: "flynn".to_owned(),
        display_name: "Flynn".to_owned(),
        role: UserRole::Member,
    });

    let secret = generate_app_secret();
    store.insert_app_password(&key, &secret, user_id);

    (memory_access(store, key, throttle), secret)
}

pub struct RoleFixture {
    pub service: Access,
    pub member: &'static str,
    pub member_secret: String,
    pub admin: &'static str,
    pub admin_secret: String,
    pub second_admin: &'static str,
}

pub fn credential_service_with_roles() -> RoleFixture {
    let key = test_credential_key();
    let store = Arc::new(MemoryCredentialStore::new());
    let member_id = UserId::from_uuid(Uuid::now_v7());
    let admin_id = UserId::from_uuid(Uuid::now_v7());
    let second_admin_id = UserId::from_uuid(Uuid::now_v7());
    store.insert_user(User {
        id: member_id,
        username: "flynn".to_owned(),
        display_name: "Flynn".to_owned(),
        role: UserRole::Member,
    });
    store.insert_user(User {
        id: admin_id,
        username: "admin".to_owned(),
        display_name: "Admin".to_owned(),
        role: UserRole::Admin,
    });
    store.insert_user(User {
        id: second_admin_id,
        username: "ops".to_owned(),
        display_name: "Ops".to_owned(),
        role: UserRole::Admin,
    });

    let member_secret = generate_app_secret();
    let admin_secret = generate_app_secret();
    store.insert_app_password(&key, &member_secret, member_id);
    store.insert_app_password(&key, &admin_secret, admin_id);

    RoleFixture {
        service: memory_access(store, key, LoginThrottleConfig::default()),
        member: "flynn",
        member_secret,
        admin: "admin",
        admin_secret,
        second_admin: "ops",
    }
}

#[cfg(feature = "postgres-integration")]
pub async fn database_credential_service(pool: sqlx::PgPool) -> (Access, String) {
    let key = test_credential_key();
    let provisioning = whio_core::features::auth::users::provision(pool.clone());
    provisioning.create_user("flynn", "Flynn").await.unwrap();
    let (_, secret) = whio_core::features::auth::app_logins::test_support::mint_app_password(
        &pool,
        &key,
        "flynn",
        "integration",
    )
    .await
    .unwrap();
    (
        whio_core::features::auth::app_logins::test_support::database_access(
            pool,
            key,
            LoginThrottleConfig::default(),
        ),
        secret,
    )
}
