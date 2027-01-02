#[cfg(feature = "postgres-integration")]
mod support;

#[path = "support/dedup.rs"]
mod dedup_fixture;

mod app_wiring;
#[cfg(feature = "postgres-integration")]
mod artwork_http;
mod dedup_eval;
mod dedup_parity;
mod editorial_resolver;
#[cfg(feature = "postgres-integration")]
mod health;
mod llm_client;
#[cfg(feature = "postgres-integration")]
mod playback_http;
mod resolver;
#[cfg(feature = "postgres-integration")]
mod web_app_http;
