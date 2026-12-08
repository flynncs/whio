use std::time::Duration;

use sqlx::PgPool;

use super::{SessionPolicy, service};

#[sqlx::test(migrator = "whio_db::MIGRATOR")]
async fn sessions_and_links_follow_their_user(pool: PgPool) {
    let users = crate::features::auth::users::provision(pool.clone());
    let flynn = crate::features::auth::users::domain::UserId::from_uuid(
        users.create_user("flynn", "Flynn").await.unwrap(),
    );
    users.create_user("guest", "Guest").await.unwrap();
    let auth = service(pool.clone());

    let linked = auth.link("Flynn", "https://idp", "sub").await.unwrap();
    assert_eq!(linked.user_id, flynn);
    assert_eq!(
        auth.identities("flynn").await.unwrap(),
        vec![linked.clone()]
    );
    assert!(auth.identities("guest").await.unwrap().is_empty());

    let signed_in = auth.identity_sign_in("https://idp", "sub").await.unwrap();
    assert_eq!(signed_in, Some(linked.clone()));
    let recorded: (Option<chrono::DateTime<chrono::Utc>>,) =
        sqlx::query_as("SELECT last_login_at FROM oidc_identities WHERE id = $1")
            .bind(linked.id)
            .fetch_one(&pool)
            .await
            .unwrap();
    assert!(recorded.0.is_some());

    let first = auth.start_session(flynn, Some(linked.id)).await.unwrap();
    let second = auth.start_session(flynn, None).await.unwrap();
    assert_eq!(auth.end_user_sessions("flynn").await.unwrap(), 2);
    assert_eq!(auth.resolve(&first).await.unwrap(), None);
    assert_eq!(auth.resolve(&second).await.unwrap(), None);

    // the next sign-in sweeps ended sessions away
    let third = auth.start_session(flynn, Some(linked.id)).await.unwrap();
    let (rows,): (i64,) = sqlx::query_as("SELECT count(*) FROM web_sessions")
        .fetch_one(&pool)
        .await
        .unwrap();
    assert_eq!(rows, 1);

    sqlx::query("DELETE FROM users WHERE id = $1")
        .bind(flynn.as_uuid())
        .execute(&pool)
        .await
        .unwrap();
    assert_eq!(auth.resolve(&third).await.unwrap(), None);
    assert_eq!(
        auth.identity_sign_in("https://idp", "sub").await.unwrap(),
        None
    );
}

#[sqlx::test(migrator = "whio_db::MIGRATOR")]
async fn expiry_is_enforced_by_the_query(pool: PgPool) {
    let users = crate::features::auth::users::provision(pool.clone());
    let flynn = crate::features::auth::users::domain::UserId::from_uuid(
        users.create_user("flynn", "Flynn").await.unwrap(),
    );
    let short = super::NativeAuthService::new(
        std::sync::Arc::new(super::storage::PostgresNativeAuthStore::new(pool.clone())),
        whio_platform::clock::Clock::system(),
        SessionPolicy {
            idle: Duration::from_secs(3600),
            absolute: Duration::from_secs(1),
            touch_after: Duration::from_secs(60),
        },
    );
    let token = short.start_session(flynn, None).await.unwrap();
    assert_eq!(short.resolve(&token).await.unwrap(), Some(flynn));
    tokio::time::sleep(Duration::from_millis(1100)).await;
    assert_eq!(short.resolve(&token).await.unwrap(), None);
}
