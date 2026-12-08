//! who is signed in: native users and their sessions, plus the app logins
//! (facade accounts) that subsonic and navidrome clients use.
//!
//! - `users`: the user directory, provisioning and credential secrets
//! - `sessions`: native sign-in (oidc) and server-side web sessions
//! - `app_logins`: per-app facade accounts, never valid on native routes

mod access;
pub mod app_logins;
pub mod sessions;
pub mod users;

pub use access::Access;
