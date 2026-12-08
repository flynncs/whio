use chrono::{DateTime, TimeDelta, Timelike, Utc};
use uuid::Uuid;

use crate::features::music_library::domain::{PlaylistId, TrackId, ValidationError};
use crate::features::playlists::{CommentPatch, Playlist};

pub const SYSTEM_CURATOR_USERNAME: &str = "whio";
pub const SYSTEM_CURATOR_DISPLAY_NAME: &str = "Whio";

const MAX_TEMPLATE_KEY: usize = 200;
const MAX_NAMING_GROUP: usize = 100;
const MAX_ARTWORK_URL: usize = 2048;
const MAX_ERROR_MESSAGE: usize = 2000;

#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum ManagedPlaylistValidationError {
    #[error("{field} must not be empty")]
    Empty { field: &'static str },

    #[error("{field} must not be too long")]
    TooLong { field: &'static str },

    #[error("refresh cadence must be a positive number of seconds fitting in i64")]
    InvalidCadence,

    #[error(transparent)]
    Playlist(#[from] ValidationError),
}

fn required_bounded(
    field: &'static str,
    raw: &str,
    max: usize,
) -> Result<String, ManagedPlaylistValidationError> {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return Err(ManagedPlaylistValidationError::Empty { field });
    }
    if trimmed.chars().count() > max {
        return Err(ManagedPlaylistValidationError::TooLong { field });
    }
    Ok(trimmed.to_owned())
}

fn optional_bounded(
    field: &'static str,
    raw: Option<&str>,
    max: usize,
) -> Result<Option<String>, ManagedPlaylistValidationError> {
    let Some(raw) = raw else {
        return Ok(None);
    };
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return Ok(None);
    }
    if trimmed.chars().count() > max {
        return Err(ManagedPlaylistValidationError::TooLong { field });
    }
    Ok(Some(trimmed.to_owned()))
}

#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct TemplateKey(String);

impl TemplateKey {
    pub fn new(raw: &str) -> Result<Self, ManagedPlaylistValidationError> {
        Ok(Self(required_bounded(
            "template_key",
            raw,
            MAX_TEMPLATE_KEY,
        )?))
    }

    pub fn as_str(&self) -> &str {
        &self.0
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct NamingGroup(String);

impl NamingGroup {
    pub fn new(raw: &str) -> Result<Self, ManagedPlaylistValidationError> {
        Ok(Self(required_bounded(
            "naming_group",
            raw,
            MAX_NAMING_GROUP,
        )?))
    }

    pub fn optional(raw: Option<&str>) -> Result<Option<Self>, ManagedPlaylistValidationError> {
        Ok(optional_bounded("naming_group", raw, MAX_NAMING_GROUP)?.map(Self))
    }

    pub fn as_str(&self) -> &str {
        &self.0
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct RefreshCadence(u64);

impl RefreshCadence {
    pub fn from_seconds(seconds: u64) -> Result<Self, ManagedPlaylistValidationError> {
        if seconds == 0 || i64::try_from(seconds).is_err() {
            return Err(ManagedPlaylistValidationError::InvalidCadence);
        }
        Ok(Self(seconds))
    }

    pub fn seconds(self) -> u64 {
        self.0
    }

    pub fn as_i64(self) -> i64 {
        i64::try_from(self.0).expect("validated cadence fits in i64")
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ArtworkSourceUrl(String);

impl ArtworkSourceUrl {
    pub fn new(raw: &str) -> Result<Self, ManagedPlaylistValidationError> {
        Ok(Self(required_bounded(
            "artwork_source_url",
            raw,
            MAX_ARTWORK_URL,
        )?))
    }

    pub fn optional(raw: Option<&str>) -> Result<Option<Self>, ManagedPlaylistValidationError> {
        Ok(optional_bounded("artwork_source_url", raw, MAX_ARTWORK_URL)?.map(Self))
    }

    pub fn as_str(&self) -> &str {
        &self.0
    }
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct ManagedTags(Vec<String>);

impl ManagedTags {
    pub fn from_raw(tags: &[String]) -> Self {
        let mut normalized = Vec::with_capacity(tags.len());
        for tag in tags {
            let candidate = tag.trim().to_lowercase();
            if !candidate.is_empty() && !normalized.contains(&candidate) {
                normalized.push(candidate);
            }
        }
        Self(normalized)
    }

    pub fn as_slice(&self) -> &[String] {
        &self.0
    }
}

pub fn bounded_error_message(value: Option<&str>) -> Option<String> {
    let trimmed = value?.trim();
    if trimmed.is_empty() {
        return None;
    }
    Some(trimmed.chars().take(MAX_ERROR_MESSAGE).collect())
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ManagedPlaylistKind {
    EditorialChart,
    EditorialMood,
    Algotorial,
    DailyMix,
    Daylist,
    DiscoverWeekly,
    OnRepeat,
    Prompt,
}

impl ManagedPlaylistKind {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::EditorialChart => "editorial_chart",
            Self::EditorialMood => "editorial_mood",
            Self::Algotorial => "algotorial",
            Self::DailyMix => "daily_mix",
            Self::Daylist => "daylist",
            Self::DiscoverWeekly => "discover_weekly",
            Self::OnRepeat => "on_repeat",
            Self::Prompt => "prompt",
        }
    }

    pub fn parse(value: &str) -> Option<Self> {
        match value {
            "editorial_chart" => Some(Self::EditorialChart),
            "editorial_mood" => Some(Self::EditorialMood),
            "algotorial" => Some(Self::Algotorial),
            "daily_mix" => Some(Self::DailyMix),
            "daylist" => Some(Self::Daylist),
            "discover_weekly" => Some(Self::DiscoverWeekly),
            "on_repeat" => Some(Self::OnRepeat),
            "prompt" => Some(Self::Prompt),
            _ => None,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RefreshRunStatus {
    Running,
    Succeeded,
    DegradedFallback,
    Failed,
}

impl RefreshRunStatus {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Running => "running",
            Self::Succeeded => "succeeded",
            Self::DegradedFallback => "degraded_fallback",
            Self::Failed => "failed",
        }
    }

    pub fn parse(value: &str) -> Option<Self> {
        match value {
            "running" => Some(Self::Running),
            "succeeded" => Some(Self::Succeeded),
            "degraded_fallback" => Some(Self::DegradedFallback),
            "failed" => Some(Self::Failed),
            _ => None,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RefreshStrategy {
    YtmEditorial,
    AlgotorialDeterministic,
    LlmCurated,
    SqlStats,
}

impl RefreshStrategy {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::YtmEditorial => "ytm_editorial",
            Self::AlgotorialDeterministic => "algotorial_deterministic",
            Self::LlmCurated => "llm_curated",
            Self::SqlStats => "sql_stats",
        }
    }

    pub fn parse(value: &str) -> Option<Self> {
        match value {
            "ytm_editorial" => Some(Self::YtmEditorial),
            "algotorial_deterministic" => Some(Self::AlgotorialDeterministic),
            "llm_curated" => Some(Self::LlmCurated),
            "sql_stats" => Some(Self::SqlStats),
            _ => None,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ManagedPlaylist {
    pub playlist_id: PlaylistId,
    pub owner_id: Uuid,
    pub name: String,
    pub comment: Option<String>,
    pub public: bool,
    pub revision: i64,
    pub track_count: u32,
    pub duration_ms: u64,
    pub template_key: TemplateKey,
    pub kind: ManagedPlaylistKind,
    pub naming_group: Option<NamingGroup>,
    pub tags: ManagedTags,
    pub source_spec: serde_json::Value,
    pub cadence: RefreshCadence,
    pub next_refresh_at: DateTime<Utc>,
    pub last_refreshed_at: Option<DateTime<Utc>>,
    pub readonly: bool,
    pub artwork_source_url: Option<ArtworkSourceUrl>,
    pub artwork_revision: i64,
    pub enabled: bool,
    pub last_error: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ManagedPlaylistProvision {
    pub owner_id: Uuid,
    pub name: String,
    pub comment: Option<String>,
    pub public: bool,
    pub template_key: TemplateKey,
    pub kind: ManagedPlaylistKind,
    pub naming_group: Option<NamingGroup>,
    pub tags: ManagedTags,
    pub source_spec: serde_json::Value,
    pub cadence: RefreshCadence,
    pub next_refresh_at: DateTime<Utc>,
    pub readonly: bool,
}

impl ManagedPlaylistProvision {
    #[allow(clippy::too_many_arguments)]
    pub fn new(
        owner_id: Uuid,
        name: &str,
        comment: Option<&str>,
        public: bool,
        template_key: &str,
        kind: ManagedPlaylistKind,
        naming_group: Option<&str>,
        tags: &[String],
        source_spec: serde_json::Value,
        cadence_seconds: u64,
        next_refresh_at: DateTime<Utc>,
        readonly: bool,
    ) -> Result<Self, ManagedPlaylistValidationError> {
        Ok(Self {
            owner_id,
            name: Playlist::validated_name(name)?,
            comment: Playlist::validated_comment(comment)?,
            public,
            template_key: TemplateKey::new(template_key)?,
            kind,
            naming_group: NamingGroup::optional(naming_group)?,
            tags: ManagedTags::from_raw(tags),
            source_spec,
            cadence: RefreshCadence::from_seconds(cadence_seconds)?,
            next_refresh_at,
            readonly,
        })
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ManagedPlaylistRefresh {
    pub name: Option<String>,
    pub comment: CommentPatch,
    pub tracks: Vec<TrackId>,
    pub refreshed_at: DateTime<Utc>,
    pub next_refresh_at: DateTime<Utc>,
    pub artwork_source_url: Option<Option<ArtworkSourceUrl>>,
    pub bump_artwork_revision: bool,
}

impl ManagedPlaylistRefresh {
    pub fn new(
        name: Option<&str>,
        comment: CommentPatch,
        tracks: Vec<TrackId>,
        refreshed_at: DateTime<Utc>,
        next_refresh_at: DateTime<Utc>,
        artwork_source_url: Option<Option<&str>>,
        bump_artwork_revision: bool,
    ) -> Result<Self, ManagedPlaylistValidationError> {
        let name = name.map(Playlist::validated_name).transpose()?;
        let comment = match comment {
            CommentPatch::Keep => CommentPatch::Keep,
            CommentPatch::Set(value) => {
                CommentPatch::Set(Playlist::validated_comment(value.as_deref())?)
            }
        };
        let artwork_source_url = match artwork_source_url {
            None => None,
            Some(url) => Some(ArtworkSourceUrl::optional(url)?),
        };

        Ok(Self {
            name,
            comment,
            tracks,
            refreshed_at,
            next_refresh_at,
            artwork_source_url,
            bump_artwork_revision,
        })
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RefreshRunFinish {
    pub finished_at: DateTime<Utc>,
    pub status: RefreshRunStatus,
    pub strategy: RefreshStrategy,
    pub tracks_written: Option<u32>,
    pub tracks_retained: Option<u32>,
    pub llm_model: Option<String>,
    pub llm_tokens_in: Option<u32>,
    pub llm_tokens_out: Option<u32>,
    pub tool_calls_count: Option<u32>,
    pub summary_json: Option<serde_json::Value>,
    pub error_message: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RefreshRunRecord {
    pub id: Uuid,
    pub playlist_id: PlaylistId,
    pub started_at: DateTime<Utc>,
    pub finished_at: Option<DateTime<Utc>>,
    pub status: RefreshRunStatus,
    pub strategy: RefreshStrategy,
    pub tracks_written: Option<u32>,
    pub tracks_retained: Option<u32>,
    pub llm_model: Option<String>,
    pub llm_tokens_in: Option<u32>,
    pub llm_tokens_out: Option<u32>,
    pub tool_calls_count: Option<u32>,
    pub summary_json: Option<serde_json::Value>,
    pub error_message: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ManagedRefreshOutcome {
    Applied(Box<ManagedPlaylist>),
    Missing,
    UnknownTrack { track_id: TrackId },
}

/// Computes the next refresh timestamp in UTC when no owner timezone is
/// available (fallback for in-memory stores or sub-day rolling cadences).
///
/// Day-multiple cadences align to `00:00:00Z` `days` ahead; 12h `Daylist`
/// aligns to the next `06:00:00Z` or `18:00:00Z` boundary; other cadences
/// use `now + cadence_seconds`.
pub fn next_refresh_at_utc(
    kind: ManagedPlaylistKind,
    now: DateTime<Utc>,
    cadence_seconds: u64,
) -> DateTime<Utc> {
    const DAY_SECONDS: u64 = 24 * 60 * 60;
    const DAYLIST_SLOT_CADENCE_SECONDS: u64 = 12 * 60 * 60;

    if kind == ManagedPlaylistKind::Daylist && cadence_seconds == DAYLIST_SLOT_CADENCE_SECONDS {
        let today = now.date_naive();
        let naive = if now.hour() < 6 {
            today.and_hms_opt(6, 0, 0)
        } else if now.hour() < 18 {
            today.and_hms_opt(18, 0, 0)
        } else {
            (today + TimeDelta::days(1)).and_hms_opt(6, 0, 0)
        };
        return naive
            .map(|dt| DateTime::<Utc>::from_naive_utc_and_offset(dt, Utc))
            .unwrap_or(DateTime::<Utc>::MAX_UTC);
    }

    if cadence_seconds >= DAY_SECONDS && cadence_seconds.is_multiple_of(DAY_SECONDS) {
        return i64::try_from(cadence_seconds / DAY_SECONDS)
            .ok()
            .and_then(|days| now.date_naive().checked_add_signed(TimeDelta::days(days)))
            .and_then(|date| date.and_hms_opt(0, 0, 0))
            .map(|dt| DateTime::<Utc>::from_naive_utc_and_offset(dt, Utc))
            .unwrap_or(DateTime::<Utc>::MAX_UTC);
    }

    i64::try_from(cadence_seconds)
        .ok()
        .and_then(TimeDelta::try_seconds)
        .and_then(|cadence| now.checked_add_signed(cadence))
        .unwrap_or(DateTime::<Utc>::MAX_UTC)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn value_objects_validate_and_normalize_inputs() {
        assert_eq!(
            TemplateKey::new("  mood.gym  ").unwrap().as_str(),
            "mood.gym"
        );
        assert!(matches!(
            TemplateKey::new("   "),
            Err(ManagedPlaylistValidationError::Empty {
                field: "template_key"
            })
        ));
        assert!(matches!(
            TemplateKey::new(&"a".repeat(201)),
            Err(ManagedPlaylistValidationError::TooLong {
                field: "template_key"
            })
        ));

        assert_eq!(NamingGroup::optional(Some("  ")).unwrap(), None);
        assert_eq!(
            NamingGroup::optional(Some(" Moods "))
                .unwrap()
                .unwrap()
                .as_str(),
            "Moods"
        );
        assert!(matches!(
            NamingGroup::optional(Some(&"g".repeat(101))),
            Err(ManagedPlaylistValidationError::TooLong {
                field: "naming_group"
            })
        ));

        assert!(matches!(
            RefreshCadence::from_seconds(0),
            Err(ManagedPlaylistValidationError::InvalidCadence)
        ));
        assert!(matches!(
            RefreshCadence::from_seconds(u64::MAX),
            Err(ManagedPlaylistValidationError::InvalidCadence)
        ));
        assert_eq!(RefreshCadence::from_seconds(3600).unwrap().as_i64(), 3600);

        assert_eq!(
            ArtworkSourceUrl::optional(Some(" https://example.invalid/art.jpg "))
                .unwrap()
                .unwrap()
                .as_str(),
            "https://example.invalid/art.jpg"
        );
        assert!(matches!(
            ArtworkSourceUrl::optional(Some(&"x".repeat(2049))),
            Err(ManagedPlaylistValidationError::TooLong {
                field: "artwork_source_url"
            })
        ));

        let tags = ManagedTags::from_raw(&[
            " Gym ".to_owned(),
            "WORKOUT".to_owned(),
            "gym".to_owned(),
            "   ".to_owned(),
        ]);
        assert_eq!(tags.as_slice(), &["gym".to_owned(), "workout".to_owned()]);

        assert_eq!(bounded_error_message(Some("   ")), None);
        assert_eq!(
            bounded_error_message(Some(&"e".repeat(2500)))
                .unwrap()
                .chars()
                .count(),
            2000
        );
    }

    #[test]
    fn managed_playlist_enums_round_trip_through_stored_strings() {
        for kind in [
            ManagedPlaylistKind::EditorialChart,
            ManagedPlaylistKind::EditorialMood,
            ManagedPlaylistKind::Algotorial,
            ManagedPlaylistKind::DailyMix,
            ManagedPlaylistKind::Daylist,
            ManagedPlaylistKind::DiscoverWeekly,
            ManagedPlaylistKind::OnRepeat,
            ManagedPlaylistKind::Prompt,
        ] {
            assert_eq!(ManagedPlaylistKind::parse(kind.as_str()), Some(kind));
        }
        assert_eq!(ManagedPlaylistKind::parse("unknown"), None);

        for status in [
            RefreshRunStatus::Running,
            RefreshRunStatus::Succeeded,
            RefreshRunStatus::DegradedFallback,
            RefreshRunStatus::Failed,
        ] {
            assert_eq!(RefreshRunStatus::parse(status.as_str()), Some(status));
        }
        assert_eq!(RefreshRunStatus::parse("unknown"), None);

        for strategy in [
            RefreshStrategy::YtmEditorial,
            RefreshStrategy::AlgotorialDeterministic,
            RefreshStrategy::LlmCurated,
            RefreshStrategy::SqlStats,
        ] {
            assert_eq!(RefreshStrategy::parse(strategy.as_str()), Some(strategy));
        }
        assert_eq!(RefreshStrategy::parse("unknown"), None);
    }

    #[test]
    fn provision_and_refresh_constructors_validate_fields() {
        let now = DateTime::from_timestamp(1_700_000_000, 0).unwrap();
        let provision = ManagedPlaylistProvision::new(
            Uuid::now_v7(),
            " Gym Music ",
            Some("  High energy  "),
            true,
            " mood.gym ",
            ManagedPlaylistKind::Algotorial,
            Some(" Moods "),
            &["Gym".to_owned(), "gym".to_owned()],
            serde_json::json!({ "query": "gym" }),
            86_400,
            now,
            true,
        )
        .unwrap();
        assert_eq!(provision.name, "Gym Music");
        assert_eq!(provision.comment.as_deref(), Some("High energy"));
        assert_eq!(provision.template_key.as_str(), "mood.gym");
        assert_eq!(
            provision.naming_group.as_ref().map(NamingGroup::as_str),
            Some("Moods")
        );
        assert_eq!(provision.tags.as_slice(), &["gym".to_owned()]);

        assert!(matches!(
            ManagedPlaylistProvision::new(
                Uuid::now_v7(),
                "   ",
                None,
                true,
                "mood.gym",
                ManagedPlaylistKind::Algotorial,
                None,
                &[],
                serde_json::json!({}),
                86_400,
                now,
                true,
            ),
            Err(ManagedPlaylistValidationError::Playlist(
                ValidationError::Empty { field: "name" }
            ))
        ));

        let refresh = ManagedPlaylistRefresh::new(
            Some("  Updated  "),
            CommentPatch::Set(Some("   ".to_owned())),
            Vec::new(),
            now,
            now,
            Some(Some(" https://example.invalid/a.jpg ")),
            true,
        )
        .unwrap();
        assert_eq!(refresh.name.as_deref(), Some("Updated"));
        assert_eq!(refresh.comment, CommentPatch::Set(None));
        assert_eq!(
            refresh
                .artwork_source_url
                .as_ref()
                .and_then(|url| url.as_ref())
                .map(ArtworkSourceUrl::as_str),
            Some("https://example.invalid/a.jpg")
        );
    }

    #[test]
    fn next_refresh_at_utc_aligns_wall_clock_boundaries() {
        let ts = |s: &str| s.parse::<DateTime<Utc>>().unwrap();

        // Daily: mid-day and exact midnight both advance to next 00:00Z.
        assert_eq!(
            next_refresh_at_utc(
                ManagedPlaylistKind::DailyMix,
                ts("2026-12-06T14:23:10Z"),
                86_400
            ),
            ts("2026-12-07T00:00:00Z")
        );
        assert_eq!(
            next_refresh_at_utc(
                ManagedPlaylistKind::DailyMix,
                ts("2026-12-06T00:00:00Z"),
                86_400
            ),
            ts("2026-12-07T00:00:00Z")
        );

        // Weekly: 7 calendar days ahead at 00:00Z.
        assert_eq!(
            next_refresh_at_utc(
                ManagedPlaylistKind::DiscoverWeekly,
                ts("2026-12-06T14:23:10Z"),
                604_800
            ),
            ts("2026-12-13T00:00:00Z")
        );

        // Daylist 12h: snaps to 06:00Z or 18:00Z boundaries.
        assert_eq!(
            next_refresh_at_utc(
                ManagedPlaylistKind::Daylist,
                ts("2026-12-06T03:30:00Z"),
                43_200
            ),
            ts("2026-12-06T06:00:00Z")
        );
        assert_eq!(
            next_refresh_at_utc(
                ManagedPlaylistKind::Daylist,
                ts("2026-12-06T06:00:00Z"),
                43_200
            ),
            ts("2026-12-06T18:00:00Z")
        );
        assert_eq!(
            next_refresh_at_utc(
                ManagedPlaylistKind::Daylist,
                ts("2026-12-06T15:00:00Z"),
                43_200
            ),
            ts("2026-12-06T18:00:00Z")
        );
        assert_eq!(
            next_refresh_at_utc(
                ManagedPlaylistKind::Daylist,
                ts("2026-12-06T18:00:00Z"),
                43_200
            ),
            ts("2026-12-07T06:00:00Z")
        );
        assert_eq!(
            next_refresh_at_utc(
                ManagedPlaylistKind::Daylist,
                ts("2026-12-06T21:00:00Z"),
                43_200
            ),
            ts("2026-12-07T06:00:00Z")
        );

        // Sub-day rolling cadence (e.g. 1h prompt playlist) uses exact offset.
        assert_eq!(
            next_refresh_at_utc(
                ManagedPlaylistKind::Prompt,
                ts("2026-12-06T14:23:10Z"),
                3_600
            ),
            ts("2026-12-06T15:23:10Z")
        );
    }
}
