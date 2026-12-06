//! The starter catalog: the editorial playlists every install begins with.
//! Each template becomes one managed playlist owned by the system curator;
//! provisioning again finds the existing one by its template key.

use chrono::{DateTime, Utc};
use serde_json::json;
use uuid::Uuid;

use super::domain::{
    ManagedPlaylistKind, ManagedPlaylistProvision, ManagedPlaylistValidationError,
};

const DAY_SECONDS: u64 = 24 * 60 * 60;
const WEEK_SECONDS: u64 = 7 * DAY_SECONDS;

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
        key: "editorial.top_50_global",
        name: "Top 50 Global",
        comment: "The most played songs in the world right now.",
        kind: ManagedPlaylistKind::EditorialChart,
        group: "Charts",
        tags: &["chart", "global"],
        cadence_seconds: DAY_SECONDS,
        source: || json!({"origin": "chart", "country": "ZZ", "max_tracks": 50}),
    },
    StarterTemplate {
        key: "editorial.hot_hits",
        name: "Hot Hits",
        comment: "The biggest hits of the moment.",
        kind: ManagedPlaylistKind::EditorialChart,
        group: "Charts",
        tags: &["pop", "hits"],
        cadence_seconds: DAY_SECONDS,
        source: || json!({"origin": "search", "query": "Hot Hits", "max_tracks": 50}),
    },
    StarterTemplate {
        key: "editorial.hot_rap",
        name: "Hot Rap",
        comment: "The rap and hip-hop tracks everyone is playing.",
        kind: ManagedPlaylistKind::EditorialChart,
        group: "Charts",
        tags: &["rap", "hip-hop"],
        cadence_seconds: DAY_SECONDS,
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
        source: || json!({"origin": "mood", "category": "Workout", "max_tracks": 40}),
    },
    StarterTemplate {
        key: "editorial.sunday_drive",
        name: "Sunday Drive",
        comment: "Easy songs for the open road.",
        kind: ManagedPlaylistKind::EditorialMood,
        group: "Moods",
        tags: &["chill", "drive"],
        cadence_seconds: WEEK_SECONDS,
        source: || json!({"origin": "search", "query": "Sunday Drive", "max_tracks": 40}),
    },
    StarterTemplate {
        key: "editorial.new_releases",
        name: "New Releases",
        comment: "Fresh new songs dropped this week on YouTube Music.",
        kind: ManagedPlaylistKind::EditorialChart,
        group: "Charts",
        tags: &["new", "releases", "fresh"],
        cadence_seconds: DAY_SECONDS,
        source: || json!({"origin": "search", "query": "RELEASED", "max_tracks": 50}),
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
                "Top 50 Global",
                "Hot Hits",
                "Hot Rap",
                "Gym Music",
                "Sunday Drive",
                "New Releases"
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
