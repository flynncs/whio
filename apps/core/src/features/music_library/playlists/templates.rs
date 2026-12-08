//! Personalized managed playlist templates (*Daily Mix 1–N* and *Daylist*)
//! plus Daylist time-of-week slot resolution and copy generation.

use chrono::{DateTime, Utc};
use serde_json::json;
use uuid::Uuid;

use crate::features::{
    managed_playlists::{
        ManagedPlaylistKind, ManagedPlaylistProvision, ManagedPlaylistValidationError,
    },
    music_library::taste::{TasteCluster, TimeBucketKey, UserTasteProfile, classify_local_time},
};

pub const MADE_FOR_YOU_GROUP: &str = "Made for You";
pub const ON_REPEAT_CADENCE_SECONDS: u64 = 24 * 60 * 60;
pub const DISCOVER_WEEKLY_CADENCE_SECONDS: u64 = 7 * 24 * 60 * 60;
pub const RELEASE_RADAR_CADENCE_SECONDS: u64 = 7 * 24 * 60 * 60;
pub const DAILY_MIX_CADENCE_SECONDS: u64 = 24 * 60 * 60;
pub const DAYLIST_CADENCE_SECONDS: u64 = 12 * 60 * 60;
pub const VIBE_MIX_CADENCE_SECONDS: u64 = 7 * 24 * 60 * 60;
pub const MAX_DAILY_MIXES: usize = 6;

const DEFAULT_MAX_TRACKS: usize = 50;
const DEFAULT_ON_REPEAT_DISCOVER_TRACKS: usize = 50;
const DEFAULT_ON_REPEAT_TRACKS: usize = 40;
const DEFAULT_MIN_TRACKS: usize = 5;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DaylistContext {
    pub local_isodow: u32,
    pub local_hour: u32,
    pub bucket: TimeBucketKey,
    pub day_name: &'static str,
    pub period_label: &'static str,
    pub timezone: String,
}

/// Builds a `ManagedPlaylistProvision` for `Daily Mix {index}` (1-based) bound
/// to the given weekly taste cluster.
pub fn daily_mix_provision(
    owner_id: Uuid,
    index: usize,
    cluster: &TasteCluster,
    now: DateTime<Utc>,
) -> Result<ManagedPlaylistProvision, ManagedPlaylistValidationError> {
    let ordinal = index.max(1);
    let template_key = format!("daily_mix_{ordinal}");
    let name = format!("Daily Mix {ordinal}");
    let comment = if cluster.artists.is_empty() {
        cluster.name.clone()
    } else {
        let preview: Vec<&str> = cluster.artists.iter().take(3).map(String::as_str).collect();
        format!("{}: {}", cluster.name, preview.join(", "))
    };
    let mut tags = vec!["daily-mix".to_owned(), "personalized".to_owned()];
    tags.extend(cluster.vibe_tags.iter().take(3).cloned());

    ManagedPlaylistProvision::new(
        owner_id,
        &name,
        Some(&comment),
        false,
        &template_key,
        ManagedPlaylistKind::DailyMix,
        Some(MADE_FOR_YOU_GROUP),
        &tags,
        json!({
            "cluster_index": ordinal.saturating_sub(1),
            "cluster_id": cluster.id,
            "max_tracks": DEFAULT_MAX_TRACKS,
            "min_tracks": DEFAULT_MIN_TRACKS,
            "familiar_ratio_min": 0.35,
            "familiar_ratio_max": 0.50,
        }),
        DAILY_MIX_CADENCE_SECONDS,
        now,
        true,
    )
}

/// Builds the 12h (06:00 & 18:00 local) adaptive `Daylist` provision for a user.
pub fn daylist_provision(
    owner_id: Uuid,
    now: DateTime<Utc>,
) -> Result<ManagedPlaylistProvision, ManagedPlaylistValidationError> {
    ManagedPlaylistProvision::new(
        owner_id,
        "Daylist",
        Some("Adapts throughout your day based on what you listen to."),
        false,
        "daylist",
        ManagedPlaylistKind::Daylist,
        Some(MADE_FOR_YOU_GROUP),
        &["daylist".to_owned(), "personalized".to_owned()],
        json!({
            "max_tracks": DEFAULT_MAX_TRACKS,
            "min_tracks": DEFAULT_MIN_TRACKS,
        }),
        DAYLIST_CADENCE_SECONDS,
        now,
        true,
    )
}

/// Builds the daily `On Repeat` personalized provision for a user.
pub fn on_repeat_provision(
    owner_id: Uuid,
    now: DateTime<Utc>,
) -> Result<ManagedPlaylistProvision, ManagedPlaylistValidationError> {
    ManagedPlaylistProvision::new(
        owner_id,
        "On Repeat",
        Some("Tracks you keep coming back to."),
        false,
        "on_repeat",
        ManagedPlaylistKind::OnRepeat,
        Some(MADE_FOR_YOU_GROUP),
        &["on-repeat".to_owned(), "personalized".to_owned()],
        json!({
            "max_tracks": DEFAULT_ON_REPEAT_TRACKS,
            "min_tracks": DEFAULT_MIN_TRACKS,
        }),
        ON_REPEAT_CADENCE_SECONDS,
        now,
        true,
    )
}

/// Builds the weekly `Discover Weekly` personalized provision for a user.
pub fn discover_weekly_provision(
    owner_id: Uuid,
    now: DateTime<Utc>,
) -> Result<ManagedPlaylistProvision, ManagedPlaylistValidationError> {
    ManagedPlaylistProvision::new(
        owner_id,
        "Discover Weekly",
        Some("Fresh tracks matched to your listening taste."),
        false,
        "discover_weekly",
        ManagedPlaylistKind::DiscoverWeekly,
        Some(MADE_FOR_YOU_GROUP),
        &["discover-weekly".to_owned(), "personalized".to_owned()],
        json!({
            "max_tracks": DEFAULT_ON_REPEAT_TRACKS,
            "min_tracks": DEFAULT_MIN_TRACKS,
        }),
        DISCOVER_WEEKLY_CADENCE_SECONDS,
        now,
        true,
    )
}

/// Builds the weekly `Release Radar` personalized provision for a user.
pub fn release_radar_provision(
    owner_id: Uuid,
    now: DateTime<Utc>,
) -> Result<ManagedPlaylistProvision, ManagedPlaylistValidationError> {
    ManagedPlaylistProvision::new(
        owner_id,
        "Release Radar",
        Some("New releases and fresh drops from artists you listen to."),
        false,
        "release_radar",
        ManagedPlaylistKind::Algotorial,
        Some(MADE_FOR_YOU_GROUP),
        &[
            "release-radar".to_owned(),
            "new-releases".to_owned(),
            "personalized".to_owned(),
        ],
        json!({
            "origin": "search",
            "query": "RELEASED",
            "max_tracks": DEFAULT_ON_REPEAT_DISCOVER_TRACKS,
            "min_tracks": DEFAULT_MIN_TRACKS,
            "anchor_count": 4,
            "prompt": "Curate a personalized Release Radar of recent releases and fresh drops from the user's favorite and closely adjacent artists. Prioritize new tracks from the RELEASED editorial crate and search YouTube Music for recent singles or album tracks from the user's top artists. Avoid older catalogue tracks the user already plays constantly.",
        }),
        RELEASE_RADAR_CADENCE_SECONDS,
        now,
        true,
    )
}

/// Parses `user_taste_profiles.clusters_json` into typed `TasteCluster` records
/// and yields `daylist` + `daily_mix_1..N` provisions (up to `MAX_DAILY_MIXES`).
pub fn personalized_provisions_for_user(
    owner_id: Uuid,
    profile: Option<&UserTasteProfile>,
    now: DateTime<Utc>,
) -> Result<Vec<ManagedPlaylistProvision>, ManagedPlaylistValidationError> {
    let mut out = vec![daylist_provision(owner_id, now)?];
    if let Some(p) = profile
        && let Ok(clusters) = serde_json::from_value::<Vec<TasteCluster>>(p.clusters_json.clone())
    {
        for (idx, cluster) in clusters.into_iter().take(MAX_DAILY_MIXES).enumerate() {
            out.push(daily_mix_provision(owner_id, idx + 1, &cluster, now)?);
        }
    }
    Ok(out)
}

/// Builds the 4 personalized weekly genre/mood discovery mixes for a user
/// (`Alt & Indie Mix`, `Pop Rock Mix`, `Soft & Chill Mix`, `Late Night Mix`).
pub fn personalized_vibe_mix_provisions(
    owner_id: Uuid,
    now: DateTime<Utc>,
) -> Result<Vec<ManagedPlaylistProvision>, ManagedPlaylistValidationError> {
    let specs: &[(&str, &str, &str, &[&str], &str)] = &[
        (
            "mix_alt_indie",
            "Alt & Indie Mix",
            "Alt-rock, art-rock, and guitar indie tailored to your taste.",
            &["alt-rock", "indie", "personalized"],
            "Curate a 50-track Alt & Indie Mix anchored on alt-rock, art-rock, and guitar-driven indie artists that fit the user's taste (e.g. Radiohead, The Strokes, Jeff Buckley, Arctic Monkeys, or matching artists from their profile). Aim for ~30% familiar tracks and ~70% fresh discovery (`N`) from adjacent 90s–present artists they haven't played yet. Use ytm_search_tracks and ytm_watch_radio heavily.",
        ),
        (
            "mix_pop_rock",
            "Pop Rock Mix",
            "Pop-rock, alt-pop, and upbeat indie tailored to your taste.",
            &["pop-rock", "alt-pop", "personalized"],
            "Curate a 50-track Pop Rock Mix anchored on pop-rock, alt-pop, and confessional upbeat indie artists that fit the user's taste (e.g. Olivia Rodrigo, Hayley Williams, Paramore, beabadoobee, or matching artists from their profile). Aim for ~30% familiar tracks and ~70% fresh discovery (`N`) from similar artists they haven't played yet. Use ytm_search_tracks and ytm_watch_radio heavily.",
        ),
        (
            "mix_soft_chill",
            "Soft & Chill Mix",
            "Soft acoustic, indie folk, and relaxing tracks for winding down.",
            &["chill", "acoustic", "personalized"],
            "Curate a 50-track Soft & Chill Mix of relaxing acoustic, mellow indie-folk, and gentle chill tracks anchored on soft artists from the user's taste (e.g. Jack Johnson, Phoebe Bridgers, Men I Trust, or similar mellow artists from their profile). Aim for ~30% familiar tracks and ~70% fresh discovery (`N`) from undiscovered relaxing artists. Use ytm_search_tracks and ytm_watch_radio heavily.",
        ),
        (
            "mix_late_night",
            "Late Night Mix",
            "Moody indie, dreamy R&B, and slow-burn late-night tracks.",
            &["late-night", "moody", "personalized"],
            "Curate a 50-track Late Night Mix of atmospheric indie, dreamy R&B, and slow-burn tracks tailored to the user's taste. Aim for ~25% familiar anchors and ~75% fresh discovery (`N`) from adjacent artists they haven't played yet. Use ytm_search_tracks and ytm_watch_radio heavily.",
        ),
    ];

    specs
        .iter()
        .map(|(key, name, comment, raw_tags, prompt)| {
            let tags: Vec<String> = raw_tags.iter().map(|t| (*t).to_owned()).collect();
            ManagedPlaylistProvision::new(
                owner_id,
                name,
                Some(comment),
                false,
                key,
                ManagedPlaylistKind::Prompt,
                Some(MADE_FOR_YOU_GROUP),
                &tags,
                json!({
                    "prompt": prompt,
                    "max_tracks": DEFAULT_MAX_TRACKS,
                    "min_tracks": DEFAULT_MIN_TRACKS,
                }),
                VIBE_MIX_CADENCE_SECONDS,
                now,
                true,
            )
        })
        .collect()
}

/// Yields the full set of per-user personalized provisions:
/// `on_repeat`, `discover_weekly`, `release_radar`, `daylist`, `daily_mix_1..N`,
/// and personalized vibe mixes (`mix_*`).
pub fn all_personalized_provisions_for_user(
    owner_id: Uuid,
    profile: Option<&UserTasteProfile>,
    now: DateTime<Utc>,
) -> Result<Vec<ManagedPlaylistProvision>, ManagedPlaylistValidationError> {
    let mut out = vec![
        on_repeat_provision(owner_id, now)?,
        discover_weekly_provision(owner_id, now)?,
        release_radar_provision(owner_id, now)?,
    ];
    out.extend(personalized_provisions_for_user(owner_id, profile, now)?);
    out.extend(personalized_vibe_mix_provisions(owner_id, now)?);
    Ok(out)
}

/// Converts local ISO day-of-week (`1` = Monday .. `7` = Sunday) and local hour
/// (`0..=23`) into a `DaylistContext`.
pub fn daylist_slot_from_local(isodow: u32, hour: u32, timezone: String) -> DaylistContext {
    let clamped_dow = isodow.clamp(1, 7);
    let clamped_hour = hour.min(23);
    let day_name = match clamped_dow {
        1 => "Monday",
        2 => "Tuesday",
        3 => "Wednesday",
        4 => "Thursday",
        5 => "Friday",
        6 => "Saturday",
        _ => "Sunday",
    };
    let period_label = match clamped_hour {
        5..=11 => "morning",
        12..=16 => "afternoon",
        17..=21 => "evening",
        _ => "late night",
    };
    let bucket = classify_local_time(clamped_dow, clamped_hour);

    DaylistContext {
        local_isodow: clamped_dow,
        local_hour: clamped_hour,
        bucket,
        day_name,
        period_label,
        timezone,
    }
}

/// Builds a time-of-day title and description when no LLM copy is supplied.
pub fn deterministic_daylist_copy(
    ctx: &DaylistContext,
    vibe_tags: &[String],
    top_artists: &[String],
) -> (String, String) {
    let mood = vibe_tags
        .iter()
        .map(|s| s.trim())
        .find(|s| !s.is_empty() && !s.contains('_'))
        .map(capitalize_words);

    let title = match mood {
        Some(ref tag) => format!("{tag} {} {}", ctx.day_name, ctx.period_label),
        None => match ctx.period_label {
            "morning" => format!("Sunlit {} morning", ctx.day_name),
            "afternoon" => format!("Warm {} afternoon", ctx.day_name),
            "evening" => format!("Golden {} evening", ctx.day_name),
            _ => format!("After-hours {} late night", ctx.day_name),
        },
    };

    let artists_preview: Vec<&str> = top_artists
        .iter()
        .map(String::as_str)
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .take(3)
        .collect();

    let comment = if artists_preview.is_empty() {
        format!(
            "Curated for your {} {} ({}).",
            ctx.day_name,
            ctx.period_label,
            ctx.bucket.as_str()
        )
    } else {
        format!(
            "Your {} {} mix featuring {}.",
            ctx.day_name,
            ctx.period_label,
            artists_preview.join(", ")
        )
    };

    (title, comment)
}

fn capitalize_words(raw: &str) -> String {
    raw.split_whitespace()
        .map(|word| {
            let mut chars = word.chars();
            match chars.next() {
                None => String::new(),
                Some(first) => {
                    let mut s = first.to_uppercase().to_string();
                    s.push_str(&chars.as_str().to_lowercase());
                    s
                }
            }
        })
        .collect::<Vec<_>>()
        .join(" ")
}

#[cfg(test)]
mod tests {
    use std::collections::BTreeMap;

    use super::*;
    use crate::features::music_library::taste::{TasteSourceStats, TasteWindowSummary};

    #[test]
    fn daily_mix_and_daylist_provisions_use_expected_keys_groups_and_cadences() {
        let now = "2026-12-01T00:00:00Z".parse::<DateTime<Utc>>().unwrap();
        let owner = Uuid::from_u128(42);
        let profile = UserTasteProfile {
            user_id: owner,
            computed_at: now,
            short_term: TasteWindowSummary::default(),
            long_term: TasteWindowSummary::default(),
            time_buckets: BTreeMap::new(),
            clusters_json: serde_json::to_value(vec![
                TasteCluster {
                    id: "cluster_1".to_owned(),
                    name: "Indie Pop Mix".to_owned(),
                    vibe_tags: vec!["indie".to_owned()],
                    artists: vec!["Artist A".to_owned()],
                    seed_track_ids: vec![Uuid::from_u128(1)],
                },
                TasteCluster {
                    id: "cluster_2".to_owned(),
                    name: "Jazz Club Mix".to_owned(),
                    vibe_tags: vec!["jazz".to_owned()],
                    artists: vec!["Artist B".to_owned()],
                    seed_track_ids: vec![Uuid::from_u128(2)],
                },
            ])
            .unwrap(),
            cooldown_track_ids: Vec::new(),
            suppressed_track_ids: Vec::new(),
            source_stats: TasteSourceStats::default(),
        };

        let provisions = personalized_provisions_for_user(owner, Some(&profile), now).unwrap();
        assert_eq!(provisions.len(), 3);

        assert_eq!(provisions[0].template_key.as_str(), "daylist");
        assert_eq!(provisions[0].kind, ManagedPlaylistKind::Daylist);
        assert_eq!(provisions[0].cadence.seconds(), DAYLIST_CADENCE_SECONDS);
        assert_eq!(
            provisions[0].naming_group.as_ref().map(|g| g.as_str()),
            Some(MADE_FOR_YOU_GROUP)
        );

        assert_eq!(provisions[1].template_key.as_str(), "daily_mix_1");
        assert_eq!(provisions[1].kind, ManagedPlaylistKind::DailyMix);
        assert_eq!(provisions[1].source_spec["cluster_id"], "cluster_1");
        assert_eq!(provisions[2].template_key.as_str(), "daily_mix_2");
        assert_eq!(provisions[2].source_spec["cluster_id"], "cluster_2");
    }

    #[test]
    fn daylist_slot_and_copy_differ_between_tuesday_morning_and_sunday_afternoon() {
        let tue = daylist_slot_from_local(2, 8, "Pacific/Auckland".to_owned());
        assert_eq!(tue.bucket, TimeBucketKey::WeekdayMorning);
        let (tue_title, tue_comment) = deterministic_daylist_copy(
            &tue,
            &["indie folk".to_owned()],
            &["Phoebe Bridgers".to_owned()],
        );
        assert_eq!(tue_title, "Indie Folk Tuesday morning");
        assert!(tue_comment.contains("Phoebe Bridgers"));

        let sun = daylist_slot_from_local(7, 14, "Pacific/Auckland".to_owned());
        assert_eq!(sun.bucket, TimeBucketKey::WeekendAfternoon);
        let (sun_title, sun_comment) =
            deterministic_daylist_copy(&sun, &["jazz".to_owned()], &["Kamasi".to_owned()]);
        assert_eq!(sun_title, "Jazz Sunday afternoon");
        assert_ne!(tue_title, sun_title);
        assert!(sun_comment.contains("Kamasi"));
    }

    #[test]
    fn all_personalized_provisions_include_on_repeat_discover_weekly_daylist_and_daily_mixes() {
        let now = "2026-12-01T00:00:00Z".parse::<DateTime<Utc>>().unwrap();
        let owner = Uuid::from_u128(42);
        let profile = UserTasteProfile {
            user_id: owner,
            computed_at: now,
            short_term: TasteWindowSummary::default(),
            long_term: TasteWindowSummary::default(),
            time_buckets: BTreeMap::new(),
            clusters_json: serde_json::to_value(vec![TasteCluster {
                id: "cluster_1".to_owned(),
                name: "Indie Pop Mix".to_owned(),
                vibe_tags: vec!["indie".to_owned()],
                artists: vec!["Artist A".to_owned()],
                seed_track_ids: vec![Uuid::from_u128(1)],
            }])
            .unwrap(),
            cooldown_track_ids: Vec::new(),
            suppressed_track_ids: Vec::new(),
            source_stats: TasteSourceStats::default(),
        };

        let provisions = all_personalized_provisions_for_user(owner, Some(&profile), now).unwrap();
        let keys: Vec<&str> = provisions.iter().map(|p| p.template_key.as_str()).collect();
        assert_eq!(
            keys,
            vec![
                "on_repeat",
                "discover_weekly",
                "release_radar",
                "daylist",
                "daily_mix_1",
                "mix_alt_indie",
                "mix_pop_rock",
                "mix_soft_chill",
                "mix_late_night",
            ]
        );
        assert_eq!(provisions[0].kind, ManagedPlaylistKind::OnRepeat);
        assert_eq!(provisions[1].kind, ManagedPlaylistKind::DiscoverWeekly);
        assert_eq!(provisions[2].kind, ManagedPlaylistKind::Algotorial);

        let mut cleaned = provisions[2].source_spec.clone();
        if let Some(obj) = cleaned.as_object_mut() {
            obj.remove("anchor_count");
            obj.remove("min_tracks");
            obj.remove("prompt");
        }
        crate::features::managed_playlists::source_spec::EditorialSourceSpec::parse(&cleaned)
            .expect("release_radar source_spec parses after stripping algotorial/prompt fields");
    }
}
