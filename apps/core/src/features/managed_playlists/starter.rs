//! The starter catalog: the editorial playlists every install begins with.
//! Each template becomes one managed playlist owned by the system curator;
//! provisioning again finds the existing one by its template key.

use chrono::{DateTime, Utc};
use serde_json::json;
use uuid::Uuid;

use super::domain::{
    ManagedPlaylistKind, ManagedPlaylistProvision, ManagedPlaylistValidationError,
};

const WEEK_SECONDS: u64 = 7 * 24 * 60 * 60;

pub struct StarterTemplate {
    pub key: &'static str,
    pub name: &'static str,
    pub comment: &'static str,
    pub kind: ManagedPlaylistKind,
    pub group: &'static str,
    pub tags: &'static [&'static str],
    pub cadence_seconds: u64,
    pub source: fn() -> serde_json::Value,
}

pub const STARTER_TEMPLATES: &[StarterTemplate] = &[
    StarterTemplate {
        key: "editorial.top_50_nz",
        name: "Top 50 New Zealand",
        comment: "The top songs playing in New Zealand right now.",
        kind: ManagedPlaylistKind::EditorialChart,
        group: "Charts",
        tags: &["chart", "nz"],
        cadence_seconds: WEEK_SECONDS,
        source: || json!({"origin": "search", "query": "Top 100 Songs New Zealand", "max_tracks": 50}),
    },
    StarterTemplate {
        key: "editorial.top_50_us",
        name: "Top 50 United States",
        comment: "The biggest songs across the United States right now.",
        kind: ManagedPlaylistKind::EditorialChart,
        group: "Charts",
        tags: &["chart", "us"],
        cadence_seconds: WEEK_SECONDS,
        source: || json!({"origin": "search", "query": "Top 100 Songs United States", "max_tracks": 50}),
    },
    StarterTemplate {
        key: "editorial.hot_hits",
        name: "Hot Hits",
        comment: "The biggest hits of the moment.",
        kind: ManagedPlaylistKind::EditorialChart,
        group: "Charts",
        tags: &["pop", "hits"],
        cadence_seconds: WEEK_SECONDS,
        source: || json!({"origin": "search", "query": "Hot Hits", "max_tracks": 50}),
    },
    StarterTemplate {
        key: "editorial.hot_rap",
        name: "Hot Rap",
        comment: "The rap and hip-hop tracks everyone is playing.",
        kind: ManagedPlaylistKind::EditorialChart,
        group: "Charts",
        tags: &["rap", "hip-hop"],
        cadence_seconds: WEEK_SECONDS,
        source: || json!({"origin": "search", "query": "Hip-Hop Hits", "max_tracks": 50}),
    },
    StarterTemplate {
        key: "editorial.gym_music",
        name: "Gym Music",
        comment: "High-energy tracks for a workout.",
        kind: ManagedPlaylistKind::EditorialMood,
        group: "Moods",
        tags: &["workout", "energy"],
        cadence_seconds: WEEK_SECONDS,
        source: || json!({"origin": "mood", "category": "Workout", "max_tracks": 50}),
    },
    StarterTemplate {
        key: "editorial.sunday_drive",
        name: "Sunday Drive",
        comment: "Easy songs for the open road.",
        kind: ManagedPlaylistKind::EditorialMood,
        group: "Moods",
        tags: &["chill", "drive"],
        cadence_seconds: WEEK_SECONDS,
        source: || json!({"origin": "search", "query": "Sunday Drive", "max_tracks": 50}),
    },
    StarterTemplate {
        key: "editorial.new_releases",
        name: "New Releases",
        comment: "Fresh new songs dropped this week on YouTube Music.",
        kind: ManagedPlaylistKind::EditorialChart,
        group: "Charts",
        tags: &["new", "releases", "fresh"],
        cadence_seconds: WEEK_SECONDS,
        source: || json!({"origin": "search", "query": "RELEASED", "max_tracks": 50}),
    },
    StarterTemplate {
        key: "editorial.indie_pop",
        name: "Indie Pop",
        comment: "Bright, dreamy indie pop favorites and fresh finds.",
        kind: ManagedPlaylistKind::EditorialMood,
        group: "Genres",
        tags: &["indie", "pop"],
        cadence_seconds: WEEK_SECONDS,
        source: || json!({"origin": "search", "query": "Blissful Indie", "max_tracks": 50}),
    },
    StarterTemplate {
        key: "editorial.indie_rock",
        name: "Indie Rock",
        comment: "Guitar-driven indie rock anthems and modern staples.",
        kind: ManagedPlaylistKind::EditorialMood,
        group: "Genres",
        tags: &["indie", "rock"],
        cadence_seconds: WEEK_SECONDS,
        source: || json!({"origin": "search", "query": "Indie Rock", "max_tracks": 50}),
    },
    StarterTemplate {
        key: "editorial.indie_alternative",
        name: "Indie & Alternative",
        comment: "Alternative staples and rising indie voices.",
        kind: ManagedPlaylistKind::EditorialMood,
        group: "Genres",
        tags: &["indie", "alternative"],
        cadence_seconds: WEEK_SECONDS,
        source: || json!({"origin": "mood", "category": "Indie & alternative", "max_tracks": 50}),
    },
    StarterTemplate {
        key: "editorial.folk_acoustic",
        name: "Folk & Acoustic",
        comment: "Warm storytelling, acoustic guitars, and indie folk.",
        kind: ManagedPlaylistKind::EditorialMood,
        group: "Genres",
        tags: &["folk", "acoustic"],
        cadence_seconds: WEEK_SECONDS,
        source: || json!({"origin": "mood", "category": "Folk & acoustic", "max_tracks": 50}),
    },
    StarterTemplate {
        key: "editorial.rnb_soul",
        name: "R&B & Soul",
        comment: "Smooth modern R&B, soul, and late-night grooves.",
        kind: ManagedPlaylistKind::EditorialMood,
        group: "Genres",
        tags: &["rnb", "soul"],
        cadence_seconds: WEEK_SECONDS,
        source: || json!({"origin": "mood", "category": "R&B & soul", "max_tracks": 50}),
    },
    StarterTemplate {
        key: "editorial.dance_electronic",
        name: "Dance & Electronic",
        comment: "Club-ready electronic, house, and upbeat synths.",
        kind: ManagedPlaylistKind::EditorialMood,
        group: "Genres",
        tags: &["dance", "electronic"],
        cadence_seconds: WEEK_SECONDS,
        source: || json!({"origin": "mood", "category": "Dance & electronic", "max_tracks": 50}),
    },
    StarterTemplate {
        key: "editorial.chill",
        name: "Chill",
        comment: "Laid-back tracks for unwinding at any hour.",
        kind: ManagedPlaylistKind::EditorialMood,
        group: "Moods",
        tags: &["chill", "relax"],
        cadence_seconds: WEEK_SECONDS,
        source: || json!({"origin": "mood", "category": "Chill", "max_tracks": 50}),
    },
    StarterTemplate {
        key: "editorial.focus",
        name: "Focus",
        comment: "Steady, low-distraction tracks for deep work.",
        kind: ManagedPlaylistKind::EditorialMood,
        group: "Moods",
        tags: &["focus", "study"],
        cadence_seconds: WEEK_SECONDS,
        source: || json!({"origin": "mood", "category": "Focus", "max_tracks": 50}),
    },
    StarterTemplate {
        key: "editorial.throwbacks_2000s",
        name: "2000s Throwbacks",
        comment: "Essential hits and nostalgia from the 2000s.",
        kind: ManagedPlaylistKind::EditorialMood,
        group: "Decades",
        tags: &["2000s", "throwback"],
        cadence_seconds: WEEK_SECONDS,
        source: || json!({"origin": "search", "query": "2000s Hits", "max_tracks": 50}),
    },
    StarterTemplate {
        key: "editorial.throwbacks_2010s",
        name: "2010s Throwbacks",
        comment: "Defining anthems and pop classics from the 2010s.",
        kind: ManagedPlaylistKind::EditorialMood,
        group: "Decades",
        tags: &["2010s", "throwback"],
        cadence_seconds: WEEK_SECONDS,
        source: || json!({"origin": "search", "query": "2010s Hits", "max_tracks": 50}),
    },
];

/// The provision for every starter template, due now so the first refresh
/// fills them.
pub fn starter_provisions(
    curator: Uuid,
    now: DateTime<Utc>,
) -> Result<Vec<ManagedPlaylistProvision>, ManagedPlaylistValidationError> {
    STARTER_TEMPLATES
        .iter()
        .map(|template| {
            let tags = template
                .tags
                .iter()
                .map(|tag| (*tag).to_owned())
                .collect::<Vec<_>>();
            ManagedPlaylistProvision::new(
                curator,
                template.name,
                Some(template.comment),
                true,
                template.key,
                template.kind,
                Some(template.group),
                &tags,
                (template.source)(),
                template.cadence_seconds,
                now,
                true,
            )
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use std::collections::HashSet;

    use super::*;
    use crate::features::managed_playlists::source_spec::EditorialSourceSpec;

    #[test]
    fn every_template_has_a_unique_key_and_a_valid_editorial_source() {
        let keys = STARTER_TEMPLATES
            .iter()
            .map(|template| template.key)
            .collect::<HashSet<_>>();
        assert_eq!(keys.len(), STARTER_TEMPLATES.len());

        for template in STARTER_TEMPLATES {
            EditorialSourceSpec::parse(&(template.source)())
                .unwrap_or_else(|error| panic!("{}: {error}", template.key));
            assert!(super::super::refresh::is_editorial(template.kind));
        }
    }

    #[test]
    fn starter_provisions_are_due_now_readonly_and_public() {
        let now = DateTime::from_timestamp(1_700_000_000, 0).unwrap();
        let curator = Uuid::now_v7();

        let provisions = starter_provisions(curator, now).unwrap();

        assert_eq!(
            provisions
                .iter()
                .map(|p| p.name.as_str())
                .collect::<Vec<_>>(),
            [
                "Top 50 New Zealand",
                "Top 50 United States",
                "Hot Hits",
                "Hot Rap",
                "Gym Music",
                "Sunday Drive",
                "New Releases",
                "Indie Pop",
                "Indie Rock",
                "Indie & Alternative",
                "Folk & Acoustic",
                "R&B & Soul",
                "Dance & Electronic",
                "Chill",
                "Focus",
                "2000s Throwbacks",
                "2010s Throwbacks",
            ]
        );
        assert!(
            provisions.iter().all(|p| p.owner_id == curator
                && p.next_refresh_at == now
                && p.readonly
                && p.public)
        );
    }
}
