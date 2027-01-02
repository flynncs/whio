//! the postgres schema. every crate's `#[sqlx::test]` points here:
//! `#[sqlx::test(migrator = "crate::db::MIGRATOR")]`.

use sqlx::migrate::Migrator;

pub static MIGRATOR: Migrator = sqlx::migrate!();
