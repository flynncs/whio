use std::collections::BTreeMap;

use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};
use thiserror::Error;
use uuid::Uuid;

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum TimeBucketKey {
    WeekdayMorning,
    WeekdayAfternoon,
    WeekdayEvening,
    WeekdayLateNight,
    WeekendMorning,
    WeekendAfternoon,
    WeekendEvening,
    WeekendLateNight,
}

impl TimeBucketKey {
    pub const ALL: [Self; 8] = [
        Self::WeekdayMorning,
        Self::WeekdayAfternoon,
        Self::WeekdayEvening,
        Self::WeekdayLateNight,
        Self::WeekendMorning,
        Self::WeekendAfternoon,
        Self::WeekendEvening,
        Self::WeekendLateNight,
    ];

    pub const fn as_str(self) -> &'static str {
        match self {
            Self::WeekdayMorning => "weekday_morning",
            Self::WeekdayAfternoon => "weekday_afternoon",
            Self::WeekdayEvening => "weekday_evening",
            Self::WeekdayLateNight => "weekday_late_night",
            Self::WeekendMorning => "weekend_morning",
            Self::WeekendAfternoon => "weekend_afternoon",
            Self::WeekendEvening => "weekend_evening",
            Self::WeekendLateNight => "weekend_late_night",
        }
    }
}

/// Maps ISO day-of-week (`1` = Monday .. `7` = Sunday) and local hour (`0..=23`)
/// into one of the 8 `(weekday|weekend) x (morning|afternoon|evening|late_night)` buckets.
pub fn classify_local_time(isodow: u32, hour: u32) -> TimeBucketKey {
    let is_weekend = isodow >= 6;
    match (is_weekend, hour) {
        (false, 5..=11) => TimeBucketKey::WeekdayMorning,
        (false, 12..=16) => TimeBucketKey::WeekdayAfternoon,
        (false, 17..=21) => TimeBucketKey::WeekdayEvening,
        (false, _) => TimeBucketKey::WeekdayLateNight,
        (true, 5..=11) => TimeBucketKey::WeekendMorning,
        (true, 12..=16) => TimeBucketKey::WeekendAfternoon,
        (true, 17..=21) => TimeBucketKey::WeekendEvening,
        (true, _) => TimeBucketKey::WeekendLateNight,
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct TrackAffinity {
    pub track_id: Uuid,
    pub title: String,
    pub primary_artist: String,
    pub score: f64,
    pub qualified_plays: u32,
    pub skips: u32,
    pub starred: bool,
    pub rating: Option<i16>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ArtistAffinity {
    pub artist_name: String,
    pub score: f64,
    pub track_count: u32,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct GenreAffinity {
    pub genre: String,
    pub score: f64,
    pub track_count: u32,
}

#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize)]
pub struct TasteWindowSummary {
    pub top_tracks: Vec<TrackAffinity>,
    pub top_artists: Vec<ArtistAffinity>,
    pub top_genres: Vec<GenreAffinity>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct TimeBucketSummary {
    pub bucket: TimeBucketKey,
    pub listen_count: u32,
    pub top_tracks: Vec<TrackAffinity>,
    pub top_artists: Vec<ArtistAffinity>,
}

#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
pub struct TasteSourceStats {
    pub qualified_listens: u32,
    pub unqualified_skips: u32,
    pub favorites_count: u32,
    pub ratings_count: u32,
    pub manual_playlist_tracks: u32,
    pub cold_start: bool,
    pub timezone: String,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct UserTasteProfile {
    pub user_id: Uuid,
    pub computed_at: DateTime<Utc>,
    pub short_term: TasteWindowSummary,
    pub long_term: TasteWindowSummary,
    pub time_buckets: BTreeMap<TimeBucketKey, TimeBucketSummary>,
    pub clusters_json: serde_json::Value,
    pub cooldown_track_ids: Vec<Uuid>,
    pub suppressed_track_ids: Vec<Uuid>,
    pub source_stats: TasteSourceStats,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct HistoryImportSummary {
    pub imported: u32,
    pub duplicates: u32,
    pub unmatched: u32,
}

#[derive(Debug, Error)]
pub enum TasteError {
    #[error("user `{0}` was not found")]
    UserNotFound(String),

    #[error("invalid history import payload: {0}")]
    InvalidImportPayload(String),

    #[error("taste store failed: {0}")]
    Store(String),
}
