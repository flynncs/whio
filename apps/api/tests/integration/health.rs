use axum::{
    body::{Body, to_bytes},
    http::{Request, StatusCode},
};
use sqlx::PgPool;
use tower::ServiceExt;
use uuid::Uuid;

use crate::support;

use support::app;

#[sqlx::test(migrator = "whio::db::MIGRATOR")]
async fn health_routes_return_their_status(pool: PgPool) {
    for (uri, expected_body) in [
        ("/health/live", r#"{"status":"ok"}"#),
        ("/health/ready", r#"{"status":"ready"}"#),
    ] {
        let response = app(pool.clone(), vec![])
            .oneshot(
                Request::builder()
                    .uri(uri)
                    .header("x-request-id", support::TEST_REQUEST_ID)
                    .body(Body::empty())
                    .unwrap(),
            )
            .await
            .unwrap();

        assert_eq!(response.status(), StatusCode::OK, "{uri}");
        assert_eq!(
            response.headers().get("x-request-id").unwrap(),
            support::TEST_REQUEST_ID,
            "{uri}"
        );

        let body = to_bytes(response.into_body(), 1024).await.unwrap();
        assert_eq!(body.as_ref(), expected_body.as_bytes(), "{uri}");
    }
}

#[sqlx::test(migrator = "whio::db::MIGRATOR")]
async fn missing_request_id_is_created(pool: PgPool) {
    let response = app(pool.clone(), vec![])
        .oneshot(
            Request::builder()
                .uri("/health/live")
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();

    let request_id = response
        .headers()
        .get("x-request-id")
        .unwrap()
        .to_str()
        .unwrap();

    assert!(Uuid::parse_str(request_id).is_ok());
}

#[sqlx::test(migrator = "whio::db::MIGRATOR")]
async fn invalid_request_id_is_replaced(pool: PgPool) {
    let response = app(pool.clone(), vec![])
        .oneshot(
            Request::builder()
                .uri("/health/live")
                .header("x-request-id", "x".repeat(129))
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();

    let request_id = response
        .headers()
        .get("x-request-id")
        .unwrap()
        .to_str()
        .unwrap();

    assert!(Uuid::parse_str(request_id).is_ok());
}

#[sqlx::test(migrator = "whio::db::MIGRATOR")]
async fn not_found_returns_a_safe_error(pool: PgPool) {
    let response = app(pool.clone(), vec![])
        .oneshot(
            Request::builder()
                .uri("/missing")
                .header("x-request-id", support::TEST_REQUEST_ID)
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();

    assert_eq!(response.status(), StatusCode::NOT_FOUND);
    assert_eq!(
        response.headers().get("x-request-id").unwrap(),
        support::TEST_REQUEST_ID
    );

    let body = to_bytes(response.into_body(), 1024).await.unwrap();
    let expected = format!(
        r#"{{"code":"not_found","message":"Not found","request_id":"{}"}}"#,
        support::TEST_REQUEST_ID
    );
    assert_eq!(body.as_ref(), expected.as_bytes());
}
