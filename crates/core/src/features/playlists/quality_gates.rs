//! Deterministic playlist quality gates: deduplication, per-artist cap,
//! consecutive-artist spacing, familiarity/novelty bounds, and minimum-count guard.

use std::collections::{HashMap, HashSet};

use thiserror::Error;
use uuid::Uuid;

use crate::features::{
    music_library::domain::TrackId,
    playlists::managed::studio_match::{normalize_name, normalize_title},
};

#[derive(Debug, Clone)]
pub struct QualityCandidate<T> {
    pub payload: T,
    pub track_id: Option<TrackId>,
    pub external_id: Option<String>,
    pub title: String,
    pub primary_artist: String,
    pub familiar: bool,
    pub pinned: bool,
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct QualityGateConfig {
    pub target_tracks: usize,
    pub min_tracks: usize,
    pub max_per_artist: usize,
    pub no_back_to_back_artist: bool,
    /// Optional `(min_familiar_ratio, max_familiar_ratio)` in `0.0..=1.0`.
    /// `Some((0.0, 0.0))` enforces 100% novel tracks.
    pub familiarity_ratio: Option<(f64, f64)>,
}

impl Default for QualityGateConfig {
    fn default() -> Self {
        Self {
            target_tracks: 35,
            min_tracks: 5,
            max_per_artist: 2,
            no_back_to_back_artist: true,
            familiarity_ratio: None,
        }
    }
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct QualityGateReport {
    pub duplicates_removed: usize,
    pub artist_cap_removed: usize,
    pub novelty_filtered: usize,
    pub reordered_for_artist_spacing: usize,
}

#[derive(Debug, Clone)]
pub struct QualityGateOutput<T> {
    pub items: Vec<QualityCandidate<T>>,
    pub report: QualityGateReport,
}

#[derive(Debug, Clone, PartialEq, Eq, Error)]
#[error("only {found} tracks survived quality gates (minimum {min})")]
pub struct TooFewTracksError {
    pub found: usize,
    pub min: usize,
}

#[derive(Debug, Clone, PartialEq, Eq, Error)]
pub enum QualityGateError {
    #[error(transparent)]
    TooFewTracks(#[from] TooFewTracksError),
}

pub fn apply_quality_gates<T>(
    candidates: Vec<QualityCandidate<T>>,
    config: &QualityGateConfig,
) -> Result<QualityGateOutput<T>, QualityGateError> {
    let mut report = QualityGateReport::default();

    // 1. Deduplicate by TrackId, external_id, and normalized (title, primary_artist).
    let mut seen_track_ids: HashSet<Uuid> = HashSet::new();
    let mut seen_external_ids: HashSet<String> = HashSet::new();
    let mut seen_title_artists: HashSet<(String, String)> = HashSet::new();
    let mut unique = Vec::with_capacity(candidates.len());

    for candidate in candidates {
        let tid = candidate.track_id.as_ref().map(|id| *id.as_uuid());
        let ext = candidate
            .external_id
            .as_deref()
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .map(str::to_owned);
        let ta_key = title_artist_key(&candidate.title, &candidate.primary_artist);

        let is_dup = tid.is_some_and(|id| seen_track_ids.contains(&id))
            || ext
                .as_ref()
                .is_some_and(|id| seen_external_ids.contains(id))
            || ta_key
                .as_ref()
                .is_some_and(|key| seen_title_artists.contains(key));

        if is_dup {
            report.duplicates_removed += 1;
            continue;
        }

        if let Some(id) = tid {
            seen_track_ids.insert(id);
        }
        if let Some(id) = ext {
            seen_external_ids.insert(id);
        }
        if let Some(key) = ta_key {
            seen_title_artists.insert(key);
        }
        unique.push(candidate);
    }

    // 2. Partition pinned anchors first so anchors stay intact, then apply novelty/artist caps.
    let (pinned_items, unpinned_items): (Vec<_>, Vec<_>) =
        unique.into_iter().partition(|item| item.pinned);

    let (max_familiar, max_novel) = match config.familiarity_ratio {
        Some((min_f, max_f)) => {
            let min_f = min_f.clamp(0.0, 1.0);
            let max_f = max_f.clamp(min_f, 1.0);
            let max_fam = if max_f == 0.0 {
                0
            } else {
                (config.target_tracks as f64 * max_f).ceil() as usize
            };
            let max_nov = (config.target_tracks as f64 * (1.0 - min_f)).ceil() as usize;
            (Some(max_fam), Some(max_nov))
        }
        None => (None, None),
    };

    let mut artist_counts: HashMap<String, usize> = HashMap::new();
    let mut familiar_count = 0_usize;
    let mut novel_count = 0_usize;

    let mut pinned_kept = Vec::new();
    for item in pinned_items {
        if pinned_kept.len() >= config.target_tracks {
            break;
        }
        if item.familiar && max_familiar == Some(0) {
            report.novelty_filtered += 1;
            continue;
        }
        let artist_key = normalize_name(&item.primary_artist);
        if !artist_key.is_empty() {
            *artist_counts.entry(artist_key).or_insert(0) += 1;
        }
        if item.familiar {
            familiar_count += 1;
        } else {
            novel_count += 1;
        }
        pinned_kept.push(item);
    }

    let mut tail_kept = Vec::new();
    for item in unpinned_items {
        if pinned_kept.len() + tail_kept.len() >= config.target_tracks {
            break;
        }

        if item.familiar {
            if max_familiar.is_some_and(|cap| familiar_count >= cap) {
                report.novelty_filtered += 1;
                continue;
            }
        } else if max_novel.is_some_and(|cap| novel_count >= cap) {
            report.novelty_filtered += 1;
            continue;
        }

        let artist_key = normalize_name(&item.primary_artist);
        if config.max_per_artist > 0
            && !artist_key.is_empty()
            && artist_counts.get(&artist_key).copied().unwrap_or(0) >= config.max_per_artist
        {
            report.artist_cap_removed += 1;
            continue;
        }

        if !artist_key.is_empty() {
            *artist_counts.entry(artist_key).or_insert(0) += 1;
        }
        if item.familiar {
            familiar_count += 1;
        } else {
            novel_count += 1;
        }
        tail_kept.push(item);
    }

    // 3. Reorder non-pinned tail to avoid back-to-back same primary artist when alternatives exist.
    let mut ordered = pinned_kept;
    if config.no_back_to_back_artist {
        let mut last_artist = ordered
            .last()
            .map(|item| normalize_name(&item.primary_artist))
            .filter(|a| !a.is_empty());

        while !tail_kept.is_empty() {
            let pick_index = match &last_artist {
                Some(prev) => tail_kept
                    .iter()
                    .position(|item| {
                        let key = normalize_name(&item.primary_artist);
                        key.is_empty() || &key != prev
                    })
                    .unwrap_or(0),
                None => 0,
            };
            if pick_index > 0 {
                report.reordered_for_artist_spacing += 1;
            }
            let chosen = tail_kept.remove(pick_index);
            let key = normalize_name(&chosen.primary_artist);
            last_artist = if key.is_empty() { None } else { Some(key) };
            ordered.push(chosen);
        }
    } else {
        ordered.extend(tail_kept);
    }

    // 4. Enforce minimum track count guard.
    if ordered.len() < config.min_tracks {
        return Err(TooFewTracksError {
            found: ordered.len(),
            min: config.min_tracks,
        }
        .into());
    }

    Ok(QualityGateOutput {
        items: ordered,
        report,
    })
}

fn title_artist_key(title: &str, artist: &str) -> Option<(String, String)> {
    let norm_title = normalize_title(title);
    let norm_artist = normalize_name(artist);
    if norm_title.is_empty() || norm_artist.is_empty() {
        None
    } else {
        Some((norm_title, norm_artist))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn cand(
        id: Option<u128>,
        ext: Option<&str>,
        title: &str,
        artist: &str,
        familiar: bool,
        pinned: bool,
    ) -> QualityCandidate<String> {
        QualityCandidate {
            payload: ext
                .map(str::to_owned)
                .unwrap_or_else(|| format!("{artist}:{title}")),
            track_id: id.map(|v| TrackId::from_uuid(Uuid::from_u128(v))),
            external_id: ext.map(str::to_owned),
            title: title.to_owned(),
            primary_artist: artist.to_owned(),
            familiar,
            pinned,
        }
    }

    #[test]
    fn deduplicates_by_track_id_external_id_and_normalized_title_artist() {
        let items = vec![
            cand(Some(1), Some("e1"), "Blue Monday", "New Order", true, false),
            cand(Some(1), Some("e2"), "Other Title", "Other", true, false),
            cand(Some(2), Some("e1"), "Another", "Another", true, false),
            cand(
                Some(3),
                Some("e3"),
                "Blue Monday (Official Video)",
                "New Order",
                false,
                false,
            ),
            cand(Some(4), Some("e4"), "Temptation", "New Order", false, false),
        ];

        let cfg = QualityGateConfig {
            min_tracks: 2,
            ..QualityGateConfig::default()
        };
        let out = apply_quality_gates(items, &cfg).unwrap();
        assert_eq!(out.items.len(), 2);
        assert_eq!(out.report.duplicates_removed, 3);
    }

    #[test]
    fn enforces_max_per_artist_and_avoids_consecutive_same_artist() {
        let items = vec![
            cand(Some(1), None, "Song 1", "Artist A", false, false),
            cand(Some(2), None, "Song 2", "Artist A", false, false),
            cand(Some(3), None, "Song 3", "Artist A", false, false),
            cand(Some(4), None, "Song 4", "Artist B", false, false),
            cand(Some(5), None, "Song 5", "Artist C", false, false),
        ];

        let cfg = QualityGateConfig {
            target_tracks: 10,
            min_tracks: 4,
            max_per_artist: 2,
            no_back_to_back_artist: true,
            familiarity_ratio: None,
        };
        let out = apply_quality_gates(items, &cfg).unwrap();
        assert_eq!(out.items.len(), 4);
        assert_eq!(out.report.artist_cap_removed, 1);

        for pair in out.items.windows(2) {
            assert_ne!(pair[0].primary_artist, pair[1].primary_artist);
        }
    }

    #[test]
    fn strict_novelty_drops_all_familiar_candidates_and_checks_min_tracks() {
        let items = vec![
            cand(Some(1), None, "Old Hit", "Artist A", true, false),
            cand(Some(2), None, "New Gem 1", "Artist B", false, false),
            cand(Some(3), None, "New Gem 2", "Artist C", false, false),
        ];

        let cfg = QualityGateConfig {
            target_tracks: 10,
            min_tracks: 2,
            max_per_artist: 2,
            no_back_to_back_artist: true,
            familiarity_ratio: Some((0.0, 0.0)),
        };
        let out = apply_quality_gates(items.clone(), &cfg).unwrap();
        assert_eq!(out.items.len(), 2);
        assert!(out.items.iter().all(|c| !c.familiar));
        assert_eq!(out.report.novelty_filtered, 1);

        let too_strict = QualityGateConfig {
            min_tracks: 3,
            ..cfg
        };
        assert!(matches!(
            apply_quality_gates(items, &too_strict),
            Err(QualityGateError::TooFewTracks(TooFewTracksError {
                found: 2,
                min: 3
            }))
        ));
    }

    #[test]
    fn familiarity_ratio_bounds_mix_and_keeps_pinned_anchors() {
        let mut items = vec![
            cand(Some(1), None, "Anchor 1", "A1", false, true),
            cand(Some(2), None, "Anchor 2", "A2", false, true),
        ];
        for i in 3..=12 {
            items.push(cand(
                Some(i),
                None,
                &format!("Fam {i}"),
                &format!("FA{i}"),
                true,
                false,
            ));
        }
        for i in 13..=22 {
            items.push(cand(
                Some(i),
                None,
                &format!("Nov {i}"),
                &format!("NA{i}"),
                false,
                false,
            ));
        }

        let cfg = QualityGateConfig {
            target_tracks: 10,
            min_tracks: 8,
            max_per_artist: 2,
            no_back_to_back_artist: true,
            familiarity_ratio: Some((0.6, 0.7)),
        };
        let out = apply_quality_gates(items, &cfg).unwrap();
        assert_eq!(out.items.len(), 10);
        assert!(out.items[0].pinned);
        assert!(out.items[1].pinned);
        let familiar = out.items.iter().filter(|i| i.familiar).count();
        assert!(
            (6..=7).contains(&familiar),
            "expected 60-70% familiar, got {familiar}"
        );
    }
}
