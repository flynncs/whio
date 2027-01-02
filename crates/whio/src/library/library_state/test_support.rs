//! seed plays straight into the listens tables, so library tests can see
//! play counts without going through the listens feature.

use chrono::{DateTime, Utc};
use sqlx::PgPool;
use uuid::Uuid;

use crate::library::domain::TrackId;

/// records one counted play of `track` for `principal`, as a scrobble would.
pub async fn seed_play(pool: &PgPool, principal: Uuid, track: &TrackId, listen_at: DateTime<Utc>) {
    let mut transaction = pool.begin().await.expect("a transaction");
    sqlx::query(
        "INSERT INTO listen_marks (user_id, started_at) \
         VALUES ($1, LEAST($2, CURRENT_TIMESTAMP)) \
         ON CONFLICT (user_id) DO NOTHING",
    )
    .bind(principal)
    .bind(listen_at)
    .execute(&mut *transaction)
    .await
    .expect("the listen mark");
    let inserted = sqlx::query(
        "INSERT INTO listens (user_id, origin, track_id, listen_at) \
         VALUES ($1, 'subsonic_scrobble', $2, $3) \
         ON CONFLICT DO NOTHING",
    )
    .bind(principal)
    .bind(track.as_uuid())
    .bind(listen_at)
    .execute(&mut *transaction)
    .await
    .expect("the seeded play");
    if inserted.rows_affected() > 0 {
        sqlx::query(
            "INSERT INTO track_play_stats (user_id, track_id, play_count, last_played_at) \
             VALUES ($1, $2, 1, $3) \
             ON CONFLICT (user_id, track_id) DO UPDATE \
             SET play_count = track_play_stats.play_count + 1, \
                 last_played_at = EXCLUDED.last_played_at",
        )
        .bind(principal)
        .bind(track.as_uuid())
        .bind(listen_at)
        .execute(&mut *transaction)
        .await
        .expect("the play stats");
    }
    transaction.commit().await.expect("the seeded play commits");
}
