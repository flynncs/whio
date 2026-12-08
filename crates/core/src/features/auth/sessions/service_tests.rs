use std::{
    sync::{Arc, Mutex},
    time::Duration,
};

use chrono::{DateTime, TimeZone, Utc};
use uuid::Uuid;

use super::domain::{SessionPolicy, SessionToken};
use super::service::NativeAuthService;
use super::storage::NativeAuthStoreError;
use super::test_support::MemoryNativeAuthStore;
use crate::features::auth::users::domain::UserId;
use crate::platform::clock::Clock;

const POLICY: SessionPolicy = SessionPolicy {
    idle: Duration::from_secs(3600),
    absolute: Duration::from_secs(10 * 3600),
    touch_after: Duration::from_secs(60),
};

struct Harness {
    service: NativeAuthService,
    now: Arc<Mutex<DateTime<Utc>>>,
    user: UserId,
}

impl Harness {
    fn new() -> Self {
        let user = UserId::from_uuid(Uuid::now_v7());
        let now = Arc::new(Mutex::new(
            Utc.with_ymd_and_hms(2026, 1, 1, 0, 0, 0).unwrap(),
        ));
        let clock_now = Arc::clone(&now);
        let store = Arc::new(MemoryNativeAuthStore::with_users(&[("flynn", user)]));
        Self {
            service: NativeAuthService::new(
                store,
                Clock::from_fn(move || *clock_now.lock().unwrap()),
                POLICY,
            ),
            now,
            user,
        }
    }

    fn advance(&self, by: Duration) {
        *self.now.lock().unwrap() += chrono::Duration::from_std(by).unwrap();
    }
}

#[tokio::test]
async fn a_started_session_resolves_to_its_user() {
    let h = Harness::new();
    let token = h.service.start_session(h.user, None).await.unwrap();
    assert_eq!(h.service.resolve(&token).await.unwrap(), Some(h.user));
}

#[tokio::test]
async fn an_unknown_token_resolves_to_nobody() {
    let h = Harness::new();
    h.service.start_session(h.user, None).await.unwrap();
    let forged = SessionToken::from_cookie("whio_forged");
    assert_eq!(h.service.resolve(&forged).await.unwrap(), None);
}

#[tokio::test]
async fn use_keeps_a_session_alive_until_the_absolute_limit() {
    let h = Harness::new();
    let token = h.service.start_session(h.user, None).await.unwrap();
    for _ in 0..11 {
        h.advance(Duration::from_secs(50 * 60));
        assert_eq!(h.service.resolve(&token).await.unwrap(), Some(h.user));
    }
    h.advance(Duration::from_secs(60 * 60));
    assert_eq!(h.service.resolve(&token).await.unwrap(), None);
}

#[tokio::test]
async fn an_idle_session_ends() {
    let h = Harness::new();
    let token = h.service.start_session(h.user, None).await.unwrap();
    h.advance(Duration::from_secs(3601));
    assert_eq!(h.service.resolve(&token).await.unwrap(), None);
}

#[tokio::test]
async fn use_within_the_touch_window_does_not_extend_idle_time() {
    let h = Harness::new();
    let token = h.service.start_session(h.user, None).await.unwrap();
    h.advance(Duration::from_secs(30));
    h.service.resolve(&token).await.unwrap();
    h.advance(Duration::from_secs(3600 - 29));
    assert_eq!(h.service.resolve(&token).await.unwrap(), None);
}

#[tokio::test]
async fn an_ended_session_stops_resolving_and_others_survive() {
    let h = Harness::new();
    let first = h.service.start_session(h.user, None).await.unwrap();
    let second = h.service.start_session(h.user, None).await.unwrap();
    assert!(h.service.end_session(&first).await.unwrap());
    assert!(!h.service.end_session(&first).await.unwrap());
    assert_eq!(h.service.resolve(&first).await.unwrap(), None);
    assert_eq!(h.service.resolve(&second).await.unwrap(), Some(h.user));
}

#[tokio::test]
async fn ending_a_users_sessions_ends_all_of_them() {
    let h = Harness::new();
    let tokens = [
        h.service.start_session(h.user, None).await.unwrap(),
        h.service.start_session(h.user, None).await.unwrap(),
    ];
    assert_eq!(h.service.end_user_sessions("FLYNN").await.unwrap(), 2);
    for token in &tokens {
        assert_eq!(h.service.resolve(token).await.unwrap(), None);
    }
    assert!(matches!(
        h.service.end_user_sessions("nobody").await,
        Err(NativeAuthStoreError::UserNotFound)
    ));
}

#[tokio::test]
async fn an_identity_links_once_and_signs_in_as_its_user() {
    let h = Harness::new();
    let linked = h.service.link("flynn", "https://idp", "sub").await.unwrap();
    assert_eq!(linked.user_id, h.user);
    assert!(matches!(
        h.service.link("flynn", "https://idp", "sub").await,
        Err(NativeAuthStoreError::AlreadyLinked)
    ));
    assert!(matches!(
        h.service.link("nobody", "https://idp", "other").await,
        Err(NativeAuthStoreError::UserNotFound)
    ));
    for (issuer, subject) in [("", "sub"), ("https://idp", &"x".repeat(513))] {
        assert!(matches!(
            h.service.link("flynn", issuer, subject).await,
            Err(NativeAuthStoreError::InvalidIdentity)
        ));
    }
    let signed_in = h
        .service
        .identity_sign_in("https://idp", "sub")
        .await
        .unwrap();
    assert_eq!(signed_in, Some(linked));
    assert_eq!(
        h.service
            .identity_sign_in("https://other-idp", "sub")
            .await
            .unwrap(),
        None,
        "a subject only counts at its own issuer"
    );
}

#[tokio::test]
async fn session_tokens_never_print() {
    let h = Harness::new();
    let token = h.service.start_session(h.user, None).await.unwrap();
    assert!(!format!("{token:?}").contains(token.expose()));
}

#[tokio::test]
async fn listed_sessions_end_at_the_earlier_of_idle_and_absolute() {
    let h = Harness::new();
    let start = *h.now.lock().unwrap();
    let old = h.service.start_session(h.user, None).await.unwrap();
    // keep the first session in use until 30 minutes before its absolute end
    for _ in 0..19 {
        h.advance(Duration::from_secs(1800));
        h.service.resolve(&old).await.unwrap();
    }
    h.service.start_session(h.user, None).await.unwrap();

    let sessions = h.service.sessions_of(h.user).await.unwrap();
    assert_eq!(sessions.len(), 2);
    let now = start + chrono::Duration::hours(9) + chrono::Duration::minutes(30);
    // newest first: idle-bound
    assert_eq!(sessions[0].ends_at, now + chrono::Duration::hours(1));
    // the old one hits its absolute limit first
    assert_eq!(sessions[1].ends_at, start + chrono::Duration::hours(10));
}

#[tokio::test]
async fn ending_other_sessions_keeps_the_named_one() {
    let h = Harness::new();
    let keep = h.service.start_session(h.user, None).await.unwrap();
    let other = h.service.start_session(h.user, None).await.unwrap();
    let kept = h.service.resolve_session(&keep).await.unwrap().unwrap();

    assert_eq!(
        h.service.end_other_sessions(h.user, kept.id).await.unwrap(),
        1
    );
    assert_eq!(h.service.resolve(&keep).await.unwrap(), Some(h.user));
    assert_eq!(h.service.resolve(&other).await.unwrap(), None);

    let stranger = UserId::from_uuid(Uuid::now_v7());
    assert!(!h.service.end_session_of(stranger, kept.id).await.unwrap());
    assert!(h.service.end_session_of(h.user, kept.id).await.unwrap());
    assert_eq!(h.service.resolve(&keep).await.unwrap(), None);
}
