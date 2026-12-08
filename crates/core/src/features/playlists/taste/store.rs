use std::collections::{BTreeMap, HashMap, HashSet};

use chrono::{DateTime, Utc};
use sqlx::PgPool;
use uuid::Uuid;

use crate::features::music_library::domain::TrackId;
use crate::features::playlists::managed::SYSTEM_CURATOR_USERNAME;

use super::domain::{
    TasteError, TasteSourceStats, TasteWindowSummary, TimeBucketKey, TimeBucketSummary,
    UserTasteProfile, classify_local_time,
};
use super::scoring::{
    FavoriteSignal, ListenSignal, PlayStatSignal, RatingSignal, TasteSignals, TrackMeta,
};

const MAX_LISTENS: i64 = 20_000;
const MAX_PLAYLIST_TRACKS: i64 = 5_000;
const MAX_COLD_START_LIBRARY_TRACKS: i64 = 200;

pub struct PostgresTasteStore {
    pool: PgPool,
}

impl PostgresTasteStore {
    pub fn new(pool: PgPool) -> Self {
        Self { pool }
    }

    pub fn pool(&self) -> &PgPool {
        &self.pool
    }

    pub async fn resolve_user_id(&self, user: &str) -> Result<Uuid, TasteError> {
        if let Ok(id) = user.parse::<Uuid>() {
            let exists: bool =
                sqlx::query_scalar("SELECT EXISTS (SELECT 1 FROM users WHERE id = $1)")
                    .bind(id)
                    .fetch_one(&self.pool)
                    .await
                    .map_err(store_err)?;
            return if exists {
                Ok(id)
            } else {
                Err(TasteError::UserNotFound(user.to_owned()))
            };
        }

        let found: Option<Uuid> =
            sqlx::query_scalar("SELECT id FROM users WHERE lower(username) = lower($1)")
                .bind(user)
                .fetch_optional(&self.pool)
                .await
                .map_err(store_err)?;

        found.ok_or_else(|| TasteError::UserNotFound(user.to_owned()))
    }

    pub async fn list_user_ids(&self) -> Result<Vec<Uuid>, TasteError> {
        sqlx::query_scalar(
            "SELECT id FROM users WHERE lower(username) <> lower($1) ORDER BY created_at ASC, id ASC",
        )
        .bind(SYSTEM_CURATOR_USERNAME)
        .fetch_all(&self.pool)
        .await
        .map_err(store_err)
    }

    pub async fn set_user_timezone(&self, user_id: Uuid, timezone: &str) -> Result<(), TasteError> {
        let valid: bool =
            sqlx::query_scalar("SELECT EXISTS (SELECT 1 FROM pg_timezone_names WHERE name = $1)")
                .bind(timezone)
                .fetch_one(&self.pool)
                .await
                .map_err(store_err)?;

        if !valid {
            return Err(TasteError::Store(format!(
                "unknown Postgres timezone `{timezone}`"
            )));
        }

        let updated = sqlx::query("UPDATE users SET timezone = $2 WHERE id = $1")
            .bind(user_id)
            .bind(timezone)
            .execute(&self.pool)
            .await
            .map_err(store_err)?;

        if updated.rows_affected() == 0 {
            return Err(TasteError::UserNotFound(user_id.to_string()));
        }

        Ok(())
    }

    pub async fn load_signals(
        &self,
        user_id: Uuid,
        now: DateTime<Utc>,
    ) -> Result<TasteSignals, TasteError> {
        let raw_tz: Option<String> = sqlx::query_scalar("SELECT timezone FROM users WHERE id = $1")
            .bind(user_id)
            .fetch_optional(&self.pool)
            .await
            .map_err(store_err)?;

        let Some(raw_tz) = raw_tz else {
            return Err(TasteError::UserNotFound(user_id.to_string()));
        };

        let tz_valid: bool =
            sqlx::query_scalar("SELECT EXISTS (SELECT 1 FROM pg_timezone_names WHERE name = $1)")
                .bind(&raw_tz)
                .fetch_one(&self.pool)
                .await
                .map_err(store_err)?;
        let timezone = if tz_valid { raw_tz } else { "UTC".to_owned() };

        #[derive(sqlx::FromRow)]
        struct ListenRow {
            track_id: Uuid,
            listen_at: DateTime<Utc>,
            is_qualified: bool,
            local_isodow: i32,
            local_hour: i32,
        }

        let listen_rows = sqlx::query_as::<_, ListenRow>(
            "SELECT track_id,
                    listen_at,
                    COALESCE(qualified, TRUE) AS is_qualified,
                    EXTRACT(ISODOW FROM listen_at AT TIME ZONE $2)::INT AS local_isodow,
                    EXTRACT(HOUR FROM listen_at AT TIME ZONE $2)::INT AS local_hour
             FROM listens
             WHERE user_id = $1
             ORDER BY listen_at DESC
             LIMIT $3",
        )
        .bind(user_id)
        .bind(&timezone)
        .bind(MAX_LISTENS)
        .fetch_all(&self.pool)
        .await
        .map_err(store_err)?;

        let listens: Vec<ListenSignal> = listen_rows
            .into_iter()
            .map(|row| ListenSignal {
                track_id: row.track_id,
                listen_at: row.listen_at,
                qualified: row.is_qualified,
                bucket: classify_local_time(
                    u32::try_from(row.local_isodow).unwrap_or(1),
                    u32::try_from(row.local_hour).unwrap_or(0),
                ),
            })
            .collect();

        #[derive(sqlx::FromRow)]
        struct PlayStatRow {
            track_id: Uuid,
            play_count: i32,
            last_played_at: Option<DateTime<Utc>>,
        }

        let play_stats: Vec<PlayStatSignal> = sqlx::query_as::<_, PlayStatRow>(
            "SELECT track_id, play_count, last_played_at
             FROM track_play_stats
             WHERE user_id = $1",
        )
        .bind(user_id)
        .fetch_all(&self.pool)
        .await
        .map_err(store_err)?
        .into_iter()
        .map(|row| PlayStatSignal {
            track_id: row.track_id,
            play_count: u32::try_from(row.play_count).unwrap_or(0),
            last_played_at: row.last_played_at,
        })
        .collect();

        #[derive(sqlx::FromRow)]
        struct FavoriteRow {
            track_id: Uuid,
            starred_at: DateTime<Utc>,
        }

        let favorites: Vec<FavoriteSignal> = sqlx::query_as::<_, FavoriteRow>(
            "SELECT track_id, starred_at FROM track_favorites WHERE user_id = $1",
        )
        .bind(user_id)
        .fetch_all(&self.pool)
        .await
        .map_err(store_err)?
        .into_iter()
        .map(|row| FavoriteSignal {
            track_id: row.track_id,
            starred_at: row.starred_at,
        })
        .collect();

        #[derive(sqlx::FromRow)]
        struct RatingRow {
            track_id: Uuid,
            rating: i16,
            updated_at: DateTime<Utc>,
        }

        let ratings: Vec<RatingSignal> = sqlx::query_as::<_, RatingRow>(
            "SELECT track_id, rating, updated_at FROM track_ratings WHERE user_id = $1",
        )
        .bind(user_id)
        .fetch_all(&self.pool)
        .await
        .map_err(store_err)?
        .into_iter()
        .map(|row| RatingSignal {
            track_id: row.track_id,
            rating: row.rating,
            updated_at: row.updated_at,
        })
        .collect();

        let manual_playlist_tracks: Vec<Uuid> = sqlx::query_scalar(
            "SELECT pe.track_id
             FROM playlist_entries pe
             JOIN playlists p ON p.id = pe.playlist_id
             LEFT JOIN managed_playlists mp ON mp.playlist_id = p.id
             WHERE p.user_id = $1 AND mp.playlist_id IS NULL
             ORDER BY p.updated_at DESC, pe.position ASC
             LIMIT $2",
        )
        .bind(user_id)
        .bind(MAX_PLAYLIST_TRACKS)
        .fetch_all(&self.pool)
        .await
        .map_err(store_err)?;

        let library_tracks: Vec<Uuid> = if listens.is_empty()
            && play_stats.is_empty()
            && favorites.is_empty()
            && ratings.is_empty()
            && manual_playlist_tracks.is_empty()
        {
            sqlx::query_scalar("SELECT id FROM tracks ORDER BY created_at DESC, id ASC LIMIT $1")
                .bind(MAX_COLD_START_LIBRARY_TRACKS)
                .fetch_all(&self.pool)
                .await
                .map_err(store_err)?
        } else {
            Vec::new()
        };

        let mut referenced: HashSet<Uuid> = HashSet::new();
        referenced.extend(listens.iter().map(|l| l.track_id));
        referenced.extend(play_stats.iter().map(|p| p.track_id));
        referenced.extend(favorites.iter().map(|f| f.track_id));
        referenced.extend(ratings.iter().map(|r| r.track_id));
        referenced.extend(manual_playlist_tracks.iter().copied());
        referenced.extend(library_tracks.iter().copied());

        let tracks = if referenced.is_empty() {
            HashMap::new()
        } else {
            let ids: Vec<Uuid> = referenced.into_iter().collect();
            #[derive(sqlx::FromRow)]
            struct TrackMetaRow {
                id: Uuid,
                title: String,
                primary_artist: String,
                genres: Vec<String>,
            }

            sqlx::query_as::<_, TrackMetaRow>(
                "SELECT t.id,
                        t.title,
                        COALESCE(
                            (SELECT c.name FROM track_artist_credits c
                             WHERE c.track_id = t.id
                             ORDER BY c.position ASC LIMIT 1),
                            ''
                        ) AS primary_artist,
                        ARRAY(SELECT g.name FROM track_genres g
                              WHERE g.track_id = t.id
                              ORDER BY g.position ASC) AS genres
                 FROM tracks t
                 WHERE t.id = ANY($1)",
            )
            .bind(&ids)
            .fetch_all(&self.pool)
            .await
            .map_err(store_err)?
            .into_iter()
            .map(|row| {
                (
                    row.id,
                    TrackMeta {
                        track_id: row.id,
                        title: row.title,
                        primary_artist: row.primary_artist,
                        genres: row.genres,
                    },
                )
            })
            .collect()
        };

        let existing_clusters_json: serde_json::Value =
            sqlx::query_scalar("SELECT clusters_json FROM user_taste_profiles WHERE user_id = $1")
                .bind(user_id)
                .fetch_optional(&self.pool)
                .await
                .map_err(store_err)?
                .unwrap_or_else(|| serde_json::json!([]));

        Ok(TasteSignals {
            user_id,
            now,
            timezone,
            existing_clusters_json,
            tracks,
            listens,
            play_stats,
            favorites,
            ratings,
            manual_playlist_tracks,
            library_tracks,
        })
    }

    pub async fn save_profile(&self, profile: &UserTasteProfile) -> Result<(), TasteError> {
        let short_term_json = serde_json::to_value(&profile.short_term).map_err(serialize_err)?;
        let long_term_json = serde_json::to_value(&profile.long_term).map_err(serialize_err)?;
        let time_buckets_json =
            serde_json::to_value(&profile.time_buckets).map_err(serialize_err)?;
        let source_stats_json =
            serde_json::to_value(&profile.source_stats).map_err(serialize_err)?;

        sqlx::query(
            "INSERT INTO user_taste_profiles (
                 user_id,
                 computed_at,
                 short_term_json,
                 long_term_json,
                 time_buckets_json,
                 clusters_json,
                 cooldown_track_ids,
                 suppressed_track_ids,
                 source_stats_json
             ) VALUES ($1, $2, $3, $4, $5, $6, $7, $8, $9)
             ON CONFLICT (user_id) DO UPDATE SET
                 computed_at = EXCLUDED.computed_at,
                 short_term_json = EXCLUDED.short_term_json,
                 long_term_json = EXCLUDED.long_term_json,
                 time_buckets_json = EXCLUDED.time_buckets_json,
                 clusters_json = EXCLUDED.clusters_json,
                 cooldown_track_ids = EXCLUDED.cooldown_track_ids,
                 suppressed_track_ids = EXCLUDED.suppressed_track_ids,
                 source_stats_json = EXCLUDED.source_stats_json",
        )
        .bind(profile.user_id)
        .bind(profile.computed_at)
        .bind(short_term_json)
        .bind(long_term_json)
        .bind(time_buckets_json)
        .bind(&profile.clusters_json)
        .bind(&profile.cooldown_track_ids)
        .bind(&profile.suppressed_track_ids)
        .bind(source_stats_json)
        .execute(&self.pool)
        .await
        .map_err(store_err)?;

        Ok(())
    }

    pub async fn get_profile(&self, user_id: Uuid) -> Result<Option<UserTasteProfile>, TasteError> {
        #[derive(sqlx::FromRow)]
        struct ProfileRow {
            user_id: Uuid,
            computed_at: DateTime<Utc>,
            short_term_json: serde_json::Value,
            long_term_json: serde_json::Value,
            time_buckets_json: serde_json::Value,
            clusters_json: serde_json::Value,
            cooldown_track_ids: Vec<Uuid>,
            suppressed_track_ids: Vec<Uuid>,
            source_stats_json: serde_json::Value,
        }

        let Some(row) = sqlx::query_as::<_, ProfileRow>(
            "SELECT user_id,
                    computed_at,
                    short_term_json,
                    long_term_json,
                    time_buckets_json,
                    clusters_json,
                    cooldown_track_ids,
                    suppressed_track_ids,
                    source_stats_json
             FROM user_taste_profiles
             WHERE user_id = $1",
        )
        .bind(user_id)
        .fetch_optional(&self.pool)
        .await
        .map_err(store_err)?
        else {
            return Ok(None);
        };

        let short_term: TasteWindowSummary =
            serde_json::from_value(row.short_term_json).map_err(serialize_err)?;
        let long_term: TasteWindowSummary =
            serde_json::from_value(row.long_term_json).map_err(serialize_err)?;
        let time_buckets: BTreeMap<TimeBucketKey, TimeBucketSummary> =
            serde_json::from_value(row.time_buckets_json).map_err(serialize_err)?;
        let source_stats: TasteSourceStats =
            serde_json::from_value(row.source_stats_json).map_err(serialize_err)?;

        Ok(Some(UserTasteProfile {
            user_id: row.user_id,
            computed_at: row.computed_at,
            short_term,
            long_term,
            time_buckets,
            clusters_json: row.clusters_json,
            cooldown_track_ids: row.cooldown_track_ids,
            suppressed_track_ids: row.suppressed_track_ids,
            source_stats,
        }))
    }

    pub async fn track_exists(&self, track_id: Uuid) -> Result<bool, TasteError> {
        sqlx::query_scalar("SELECT EXISTS (SELECT 1 FROM tracks WHERE id = $1)")
            .bind(track_id)
            .fetch_one(&self.pool)
            .await
            .map_err(store_err)
    }

    pub async fn find_track_by_title_artist(
        &self,
        title: &str,
        artist: &str,
    ) -> Result<Option<TrackId>, TasteError> {
        let found: Option<Uuid> = sqlx::query_scalar(
            "SELECT t.id
             FROM tracks t
             JOIN track_artist_credits c ON c.track_id = t.id AND c.position = 0
             WHERE lower(regexp_replace(trim(t.title), '\\s+', ' ', 'g')) = lower(regexp_replace(trim($1), '\\s+', ' ', 'g'))
               AND lower(regexp_replace(trim(c.name), '\\s+', ' ', 'g')) = lower(regexp_replace(trim($2), '\\s+', ' ', 'g'))
             ORDER BY t.created_at ASC, t.id ASC
             LIMIT 1",
        )
        .bind(title)
        .bind(artist)
        .fetch_optional(&self.pool)
        .await
        .map_err(store_err)?;

        Ok(found.map(TrackId::from_uuid))
    }
}

fn store_err(error: sqlx::Error) -> TasteError {
    TasteError::Store(error.to_string())
}

fn serialize_err(error: serde_json::Error) -> TasteError {
    TasteError::Store(error.to_string())
}
