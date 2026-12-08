use std::collections::HashMap;
use std::sync::{
    Arc, Mutex,
    atomic::{AtomicBool, AtomicUsize, Ordering},
};

use async_trait::async_trait;
use base64::Engine;
use base64::engine::general_purpose::{STANDARD_NO_PAD, URL_SAFE_NO_PAD};
use md5::{Digest, Md5};
use uuid::Uuid;

use super::*;
use crate::features::auth::app_logins::domain::{FacadeAccountId, StoredAppPassword};
use crate::features::auth::app_logins::storage::repository::CredentialStoreError;
use crate::features::auth::users::domain::{UserId, UserRole};
use crate::features::auth::users::secrets::{encrypt_secret, generate_app_secret};

// test-local fixture standing in for postgres
struct StubRepository {
    accounts: Mutex<HashMap<(Facade, String), FacadeAccount>>,
    app_passwords: Mutex<Vec<StoredAppPassword>>,
    api_keys: Mutex<Vec<([u8; 32], FacadeAccountId)>>,
    calls: AtomicUsize,
    fail_account_lookup: AtomicBool,
}

impl StubRepository {
    fn insert_account(&self, user_id: UserId, facade: Facade, username: &str) -> FacadeAccountId {
        let account = FacadeAccount {
            id: FacadeAccountId::from_uuid(Uuid::now_v7()),
            user_id,
            facade,
            username: username.to_owned(),
            label: username.to_owned(),
            migrated: false,
        };
        let id = account.id;
        self.accounts
            .lock()
            .expect("accounts lock")
            .insert((facade, username.to_lowercase()), account);
        id
    }

    fn insert_app_password(
        &self,
        key: &CredentialKey,
        account_id: FacadeAccountId,
        secret: &str,
    ) -> Uuid {
        let id = Uuid::now_v7();
        let encrypted_secret =
            encrypt_secret(key, secret.as_bytes(), id.as_bytes()).expect("valid inputs");
        self.app_passwords
            .lock()
            .expect("app passwords lock")
            .push(StoredAppPassword {
                id,
                account_id,
                secret_context: id,
                encrypted_secret,
            });
        id
    }

    fn insert_api_key(&self, account_id: FacadeAccountId, secret: &str) {
        self.api_keys
            .lock()
            .expect("api keys lock")
            .push((lookup_digest(secret), account_id));
    }

    fn account(&self, id: FacadeAccountId) -> Option<FacadeAccount> {
        self.accounts
            .lock()
            .expect("accounts lock")
            .values()
            .find(|account| account.id == id)
            .cloned()
    }
}

#[async_trait]
impl FacadeAccountRepository for StubRepository {
    async fn find_active_account(
        &self,
        facade: Facade,
        username: &str,
    ) -> Result<Option<FacadeAccount>, CredentialStoreError> {
        self.calls.fetch_add(1, Ordering::Relaxed);
        if self.fail_account_lookup.load(Ordering::Relaxed) {
            return Err(CredentialStoreError::Unavailable);
        }
        Ok(self
            .accounts
            .lock()
            .expect("accounts lock")
            .get(&(facade, username.to_lowercase()))
            .cloned())
    }

    async fn list_active_app_passwords(
        &self,
        account: FacadeAccountId,
    ) -> Result<Vec<StoredAppPassword>, CredentialStoreError> {
        self.calls.fetch_add(1, Ordering::Relaxed);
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
        let account_id = self
            .app_passwords
            .lock()
            .expect("app passwords lock")
            .iter()
            .find(|credential| credential.id == credential_id)
            .map(|credential| credential.account_id);
        Ok(account_id.and_then(|id| self.account(id)))
    }

    async fn find_account_by_api_key(
        &self,
        digest: [u8; 32],
    ) -> Result<Option<FacadeAccount>, CredentialStoreError> {
        let account_id = self
            .api_keys
            .lock()
            .expect("api keys lock")
            .iter()
            .find(|(stored, _)| *stored == digest)
            .map(|(_, account)| *account);
        Ok(account_id.and_then(|id| self.account(id)))
    }
}

struct Fixture {
    service: FacadeCredentialService,
    repository: Arc<StubRepository>,
    key: CredentialKey,
    user_id: UserId,
    subsonic: FacadeAccountId,
    navidrome: FacadeAccountId,
    now: Arc<Mutex<chrono::DateTime<chrono::Utc>>>,
}

fn fixture() -> Fixture {
    fixture_with_burst(10)
}

fn fixture_with_burst(burst: u32) -> Fixture {
    let key = CredentialKey::from_base64(&STANDARD_NO_PAD.encode([11u8; 32])).expect("valid key");
    let repository = Arc::new(StubRepository {
        accounts: Mutex::new(HashMap::new()),
        app_passwords: Mutex::new(Vec::new()),
        api_keys: Mutex::new(Vec::new()),
        calls: AtomicUsize::new(0),
        fail_account_lookup: AtomicBool::new(false),
    });
    let user_id = UserId::from_uuid(Uuid::now_v7());
    let subsonic = repository.insert_account(user_id, Facade::Subsonic, "flynn");
    let navidrome = repository.insert_account(user_id, Facade::Navidrome, "flynn-feishin");

    let (clock, now) = manual_clock();
    let service = FacadeCredentialService::new_with_clock(
        repository.clone(),
        key.clone(),
        throttle_config(burst),
        clock,
    );
    Fixture {
        service,
        repository,
        key,
        user_id,
        subsonic,
        navidrome,
        now,
    }
}

fn throttle_config(burst: u32) -> LoginThrottleConfig {
    LoginThrottleConfig {
        burst: std::num::NonZeroU32::new(burst).unwrap(),
        replenish: std::time::Duration::from_secs(60),
    }
}

fn manual_clock() -> (Clock, Arc<Mutex<chrono::DateTime<chrono::Utc>>>) {
    let now = Arc::new(Mutex::new(chrono::Utc::now()));
    let clock_now = Arc::clone(&now);
    (
        Clock::from_fn(move || *clock_now.lock().expect("clock lock")),
        now,
    )
}

fn context() -> RequestContext {
    RequestContext::new(crate::platform::request::RequestId::generate())
}

fn context_with_ip(ip: &str) -> RequestContext {
    context().with_client_ip(ip.parse().unwrap())
}

// a fresh app password on flynn's subsonic account
fn mint(fixture: &Fixture) -> String {
    let secret = generate_app_secret();
    fixture
        .repository
        .insert_app_password(&fixture.key, fixture.subsonic, &secret);
    secret
}

fn subsonic_principal(fixture: &Fixture) -> FacadePrincipal {
    FacadePrincipal {
        user_id: fixture.user_id,
        account_id: fixture.subsonic,
        facade: Facade::Subsonic,
        username: "flynn".to_owned(),
    }
}

fn subsonic_token(password: &str, salt: &str) -> String {
    let mut hasher = Md5::new();
    hasher.update(password.as_bytes());
    hasher.update(salt.as_bytes());
    hasher
        .finalize()
        .iter()
        .map(|b| format!("{b:02x}"))
        .collect()
}

async fn password_login(
    fixture: &Fixture,
    username: &str,
    password: &str,
) -> Result<FacadePrincipal, AuthError> {
    fixture
        .service
        .authenticate_password(Facade::Subsonic, username, password, &context())
        .await
        .map(|(principal, _)| principal)
}

#[tokio::test]
async fn api_key_authenticates_to_its_account() {
    let fixture = fixture();
    let secret = generate_app_secret();
    fixture.repository.insert_api_key(fixture.subsonic, &secret);

    let result = fixture
        .service
        .authenticate(
            Facade::Subsonic,
            &PresentedAuth::ApiKey { secret },
            &context(),
        )
        .await;

    assert_eq!(result, Ok(subsonic_principal(&fixture)));
}

#[tokio::test]
async fn api_key_is_refused_on_another_facade() {
    let fixture = fixture();
    let secret = generate_app_secret();
    fixture.repository.insert_api_key(fixture.subsonic, &secret);

    let result = fixture
        .service
        .authenticate(
            Facade::Navidrome,
            &PresentedAuth::ApiKey { secret },
            &context(),
        )
        .await;

    assert_eq!(result, Err(AuthError::InvalidCredentials));
}

#[tokio::test]
async fn api_key_with_unknown_secret_is_rejected() {
    let fixture = fixture();

    let result = fixture
        .service
        .authenticate(
            Facade::Subsonic,
            &PresentedAuth::ApiKey {
                secret: format!("whio_{}", URL_SAFE_NO_PAD.encode([9u8; 32])),
            },
            &context(),
        )
        .await;

    assert_eq!(result, Err(AuthError::InvalidCredentials));
}

#[tokio::test]
async fn token_authenticates_with_minted_password() {
    let fixture = fixture();
    let secret = mint(&fixture);
    let salt = "abcdef123456";

    let result = fixture
        .service
        .authenticate(
            Facade::Subsonic,
            &PresentedAuth::Token {
                username: "flynn".to_string(),
                token: subsonic_token(&secret, salt),
                salt: salt.to_string(),
            },
            &context(),
        )
        .await;

    assert_eq!(result, Ok(subsonic_principal(&fixture)));
}

#[tokio::test]
async fn token_with_wrong_salt_is_rejected() {
    let fixture = fixture();
    let secret = mint(&fixture);

    let result = fixture
        .service
        .authenticate(
            Facade::Subsonic,
            &PresentedAuth::Token {
                username: "flynn".to_string(),
                token: subsonic_token(&secret, "other-salt"),
                salt: "real-salt".to_string(),
            },
            &context(),
        )
        .await;

    assert_eq!(result, Err(AuthError::InvalidCredentials));
}

#[tokio::test]
async fn a_subsonic_password_is_refused_on_the_navidrome_facade() {
    let fixture = fixture();
    let secret = mint(&fixture);

    for username in ["flynn", "flynn-feishin"] {
        let result = fixture
            .service
            .authenticate(
                Facade::Navidrome,
                &PresentedAuth::Password {
                    username: username.to_owned(),
                    password: secret.clone(),
                },
                &context(),
            )
            .await;
        assert_eq!(result, Err(AuthError::InvalidCredentials), "{username}");
    }
}

#[tokio::test]
async fn a_navidrome_password_opens_only_its_own_account() {
    let fixture = fixture();
    let secret = generate_app_secret();
    let credential =
        fixture
            .repository
            .insert_app_password(&fixture.key, fixture.navidrome, &secret);

    let (principal, matched) = fixture
        .service
        .authenticate_password(Facade::Navidrome, "flynn-feishin", &secret, &context())
        .await
        .expect("navidrome login");
    assert_eq!(principal.account_id, fixture.navidrome);
    assert_eq!(principal.facade, Facade::Navidrome);
    assert_eq!(matched, credential);

    assert_eq!(
        password_login(&fixture, "flynn", &secret).await,
        Err(AuthError::InvalidCredentials)
    );
}

#[tokio::test]
async fn active_credential_is_scoped_to_its_facade() {
    let fixture = fixture();
    let credential = fixture.repository.insert_app_password(
        &fixture.key,
        fixture.navidrome,
        &generate_app_secret(),
    );

    let found = fixture
        .service
        .active_credential(Facade::Navidrome, credential)
        .await
        .expect("storage succeeds");
    assert_eq!(
        found.map(|principal| principal.account_id),
        Some(fixture.navidrome)
    );

    let other = fixture
        .service
        .active_credential(Facade::Subsonic, credential)
        .await
        .expect("storage succeeds");
    assert_eq!(other, None);
}

#[test]
fn facade_principals_never_act_as_admin() {
    let principal = FacadePrincipal {
        user_id: UserId::from_uuid(Uuid::now_v7()),
        account_id: FacadeAccountId::from_uuid(Uuid::now_v7()),
        facade: Facade::Subsonic,
        username: "root".to_owned(),
    };
    assert_eq!(principal.actor().role, UserRole::Member);
}

#[tokio::test]
async fn unknown_user_and_wrong_password_are_indistinguishable() {
    let fixture = fixture();
    mint(&fixture);

    let unknown_user = fixture
        .service
        .authenticate(
            Facade::Subsonic,
            &PresentedAuth::Token {
                username: "nobody".to_string(),
                token: subsonic_token("whio_x", "salt"),
                salt: "salt".to_string(),
            },
            &context(),
        )
        .await
        .unwrap_err();

    let known_user_bad_secret = fixture
        .service
        .authenticate(
            Facade::Subsonic,
            &PresentedAuth::Token {
                username: "flynn".to_string(),
                token: subsonic_token("whio_not_the_secret", "salt"),
                salt: "salt".to_string(),
            },
            &context(),
        )
        .await
        .unwrap_err();

    assert_eq!(unknown_user, known_user_bad_secret);
}

#[tokio::test]
async fn plaintext_password_authenticates() {
    let fixture = fixture();
    let secret = mint(&fixture);

    let result = fixture
        .service
        .authenticate(
            Facade::Subsonic,
            &PresentedAuth::Password {
                username: "flynn".to_string(),
                password: secret,
            },
            &context(),
        )
        .await;

    assert_eq!(result, Ok(subsonic_principal(&fixture)));
}

#[tokio::test]
async fn wrong_plaintext_password_is_rejected() {
    let fixture = fixture();
    mint(&fixture);

    assert_eq!(
        password_login(&fixture, "flynn", "whio_definitely_not_it").await,
        Err(AuthError::InvalidCredentials)
    );
}

#[tokio::test]
async fn account_is_refused_after_burst_failures_across_ips() {
    let fixture = fixture_with_burst(2);
    let secret = mint(&fixture);
    for ip in ["192.0.2.1", "192.0.2.2"] {
        assert_eq!(
            fixture
                .service
                .authenticate_password(Facade::Subsonic, "flynn", "wrong", &context_with_ip(ip))
                .await,
            Err(AuthError::InvalidCredentials)
        );
    }
    let calls = fixture.repository.calls.load(Ordering::Relaxed);
    assert_eq!(
        fixture
            .service
            .authenticate_password(
                Facade::Subsonic,
                "flynn",
                &secret,
                &context_with_ip("192.0.2.3")
            )
            .await,
        Err(AuthError::InvalidCredentials)
    );
    assert_eq!(fixture.repository.calls.load(Ordering::Relaxed), calls);
}

#[tokio::test]
async fn failures_on_one_facade_do_not_lock_the_other() {
    let fixture = fixture_with_burst(1);
    let secret = generate_app_secret();
    fixture
        .repository
        .insert_app_password(&fixture.key, fixture.navidrome, &secret);

    assert_eq!(
        password_login(&fixture, "flynn-feishin", "wrong").await,
        Err(AuthError::InvalidCredentials)
    );
    assert!(
        fixture
            .service
            .authenticate_password(
                Facade::Navidrome,
                "flynn-feishin",
                &secret,
                &context_with_ip("192.0.2.99")
            )
            .await
            .is_ok()
    );
}

#[tokio::test]
async fn ip_is_refused_after_burst_failures_across_accounts() {
    let fixture = fixture_with_burst(2);
    for username in ["first", "second"] {
        assert_eq!(
            fixture
                .service
                .authenticate_password(
                    Facade::Subsonic,
                    username,
                    "wrong",
                    &context_with_ip("192.0.2.10")
                )
                .await,
            Err(AuthError::InvalidCredentials)
        );
    }
    let calls = fixture.repository.calls.load(Ordering::Relaxed);
    assert_eq!(
        fixture
            .service
            .authenticate_password(
                Facade::Subsonic,
                "flynn",
                "not-checked",
                &context_with_ip("192.0.2.10")
            )
            .await,
        Err(AuthError::InvalidCredentials)
    );
    assert_eq!(fixture.repository.calls.load(Ordering::Relaxed), calls);
}

#[tokio::test]
async fn refused_attempt_with_the_right_password_makes_no_repository_call() {
    let fixture = fixture_with_burst(1);
    let secret = mint(&fixture);
    assert_eq!(
        password_login(&fixture, "flynn", "wrong").await,
        Err(AuthError::InvalidCredentials)
    );
    let calls = fixture.repository.calls.load(Ordering::Relaxed);
    assert_eq!(
        password_login(&fixture, "flynn", &secret).await,
        Err(AuthError::InvalidCredentials)
    );
    assert_eq!(fixture.repository.calls.load(Ordering::Relaxed), calls);
}

#[tokio::test]
async fn allowance_returns_after_the_replenish_interval() {
    let fixture = fixture_with_burst(1);
    let secret = mint(&fixture);
    assert_eq!(
        password_login(&fixture, "flynn", "wrong").await,
        Err(AuthError::InvalidCredentials)
    );
    *fixture.now.lock().expect("clock lock") += chrono::Duration::seconds(60);
    assert!(password_login(&fixture, "flynn", &secret).await.is_ok());
}

#[tokio::test]
async fn success_consumes_no_allowance() {
    let fixture = fixture_with_burst(1);
    let secret = mint(&fixture);
    assert!(password_login(&fixture, "flynn", &secret).await.is_ok());
    let calls = fixture.repository.calls.load(Ordering::Relaxed);
    assert_eq!(
        password_login(&fixture, "flynn", "wrong").await,
        Err(AuthError::InvalidCredentials)
    );
    assert!(fixture.repository.calls.load(Ordering::Relaxed) > calls);
    *fixture.now.lock().expect("clock lock") += chrono::Duration::seconds(60);
    assert!(password_login(&fixture, "flynn", &secret).await.is_ok());
}

#[tokio::test]
async fn storage_error_consumes_no_allowance() {
    let fixture = fixture_with_burst(1);
    fixture
        .repository
        .fail_account_lookup
        .store(true, Ordering::Relaxed);
    assert_eq!(
        password_login(&fixture, "flynn", "wrong").await,
        Err(AuthError::Storage(CredentialStoreError::Unavailable))
    );
    fixture
        .repository
        .fail_account_lookup
        .store(false, Ordering::Relaxed);
    let secret = mint(&fixture);
    assert!(password_login(&fixture, "flynn", &secret).await.is_ok());
}

#[tokio::test]
async fn unknown_username_counts_like_a_wrong_password() {
    let fixture = fixture_with_burst(1);
    let secret = mint(&fixture);
    assert_eq!(
        fixture
            .service
            .authenticate_password(
                Facade::Subsonic,
                "nobody",
                "wrong",
                &context_with_ip("192.0.2.44")
            )
            .await,
        Err(AuthError::InvalidCredentials)
    );
    assert_eq!(
        fixture
            .service
            .authenticate_password(
                Facade::Subsonic,
                "flynn",
                &secret,
                &context_with_ip("192.0.2.44")
            )
            .await,
        Err(AuthError::InvalidCredentials)
    );
}

#[tokio::test]
async fn username_key_is_case_insensitive() {
    let fixture = fixture_with_burst(1);
    let secret = mint(&fixture);
    assert_eq!(
        password_login(&fixture, "FLYNN", "wrong").await,
        Err(AuthError::InvalidCredentials)
    );
    assert_eq!(
        password_login(&fixture, "flynn", &secret).await,
        Err(AuthError::InvalidCredentials)
    );
}

#[tokio::test]
async fn api_key_failures_count_against_ip_only() {
    let fixture = fixture_with_burst(1);
    let invalid = PresentedAuth::ApiKey {
        secret: "invalid".to_owned(),
    };
    assert_eq!(
        fixture
            .service
            .authenticate(Facade::Subsonic, &invalid, &context_with_ip("192.0.2.45"))
            .await,
        Err(AuthError::InvalidCredentials)
    );
    let secret = mint(&fixture);
    assert_eq!(
        fixture
            .service
            .authenticate_password(
                Facade::Subsonic,
                "flynn",
                &secret,
                &context_with_ip("192.0.2.45")
            )
            .await,
        Err(AuthError::InvalidCredentials)
    );
    assert!(
        fixture
            .service
            .authenticate_password(
                Facade::Subsonic,
                "flynn",
                &secret,
                &context_with_ip("192.0.2.46")
            )
            .await
            .is_ok()
    );
}
