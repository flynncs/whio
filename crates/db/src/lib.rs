//! the postgres schema. every crate's `#[sqlx::test]` points here:
//! `#[sqlx::test(migrator = "whio_db::MIGRATOR")]`.

use sqlx::migrate::Migrator;

pub static MIGRATOR: Migrator = sqlx::migrate!();
