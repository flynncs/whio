//! Deciding whether a studio recording is the song an official music video
//! shows. Pure: no I/O.
//!
//! Matching is strict on purpose. Keeping the music video is always safe, so
//! a doubtful match is no match.

use crate::features::music_library::catalogue::CatalogueCandidate;

/// A studio recording may be this much longer than its video...
const LONGER_TOLERANCE_MS: u64 = 5_000;
/// ...and this much shorter, since videos add intros, skits and outros.
const SHORTER_TOLERANCE_MS: u64 = 30_000;

/// Bracketed parts of a video title that describe the upload, not the song.
const UPLOAD_MARKERS: &[&str] = &[
    "official",
    "video",
    "audio",
    "lyric",
    "lyrics",
    "visualizer",
    "visualiser",
    "mv",
    "m/v",
    "hd",
    "4k",
    "explicit",
    "clean",
    "feat",
    "ft",
];

/// The song a music video shows, as the matcher compares it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SongKey {
    pub title: String,
    pub artist: String,
    pub duration_ms: Option<u64>,
}

impl SongKey {
    /// The key of a candidate, from its title, first credited artist and
    /// duration. `None` when it has no artist.
    pub fn of(candidate: &CatalogueCandidate) -> Option<Self> {
        let artist = candidate.artists().first()?;
        Some(Self {
            title: normalize_title(candidate.title()),
            artist: normalize_name(artist.name()),
            duration_ms: candidate.duration_ms(),
        })
    }

    /// Whether a recording with this title, these credited artists and
    /// this duration is the same song.
    pub fn matches<'a>(
        &self,
        title: &str,
        artists: impl IntoIterator<Item = &'a str>,
        duration_ms: Option<u64>,
    ) -> bool {
        !self.title.is_empty()
            && normalize_title(title) == self.title
            && artists
                .into_iter()
                .any(|artist| normalize_name(artist) == self.artist)
            && durations_agree(self.duration_ms, duration_ms)
    }

    pub fn matches_candidate(&self, candidate: &CatalogueCandidate) -> bool {
        self.matches(
            candidate.title(),
            candidate.artists().iter().map(|artist| artist.name()),
            candidate.duration_ms(),
        )
    }
}

/// The first search result that is the same song as the video, other than
/// the video itself.
pub fn pick_studio<'a>(
    video: &CatalogueCandidate,
    results: &'a [CatalogueCandidate],
) -> Option<&'a CatalogueCandidate> {
    let key = SongKey::of(video)?;
    results
        .iter()
        .find(|result| result.source() != video.source() && key.matches_candidate(result))
}

/// Both durations known and the studio one within tolerance of the video's,
/// or either unknown.
fn durations_agree(video_ms: Option<u64>, studio_ms: Option<u64>) -> bool {
    match (video_ms, studio_ms) {
        (Some(video), Some(studio)) => {
            studio <= video.saturating_add(LONGER_TOLERANCE_MS)
                && studio.saturating_add(SHORTER_TOLERANCE_MS) >= video
        }
        _ => true,
    }
}

/// A title with upload descriptions and featured-artist credits removed,
/// lowercased, with punctuation folded to single spaces. Version markers such
/// as "Remix" or "Live" stay, because they name a different recording.
pub fn normalize_title(title: &str) -> String {
    let mut kept = String::with_capacity(title.len());
    let mut rest = title;
    while let Some(open) = rest.find(['(', '[']) {
        let close = if rest[open..].starts_with('(') {
            ')'
        } else {
            ']'
        };
        let Some(length) = rest[open + 1..].find(close) else {
            break;
        };
        let inner = &rest[open + 1..open + 1 + length];
        kept.push_str(&rest[..open]);
        if !describes_upload(inner) {
            kept.push(' ');
            kept.push_str(inner);
        }
        rest = &rest[open + 1 + length + 1..];
    }
    kept.push_str(rest);

    let folded = normalize_name(&kept);
    strip_featuring(&folded).to_owned()
}

/// A name lowercased, with every run of non-alphanumeric characters folded
/// to one space.
pub fn normalize_name(name: &str) -> String {
    name.chars()
        .map(|character| {
            if character.is_alphanumeric() {
                character.to_lowercase().next().unwrap_or(character)
            } else {
                ' '
            }
        })
        .collect::<String>()
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ")
}

fn describes_upload(inner: &str) -> bool {
    let words = normalize_name(inner);
    words.split(' ').any(|word| UPLOAD_MARKERS.contains(&word))
}

/// A trailing "feat. X" or "ft. X" credit, which video titles carry and
/// studio titles often move to the artist list.
fn strip_featuring(title: &str) -> &str {
    for marker in [" feat ", " ft ", " featuring "] {
        if let Some(at) = title.find(marker) {
            return title[..at].trim_end();
        }
    }
    title
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::features::music_library::domain::{
        ArtistCredit, ProviderId, SourceIdentity, SourceScope, TrackMetadata,
    };

    fn candidate(
        id: &str,
        title: &str,
        artists: &[&str],
        duration: Option<u64>,
    ) -> CatalogueCandidate {
        CatalogueCandidate::new(
            SourceIdentity::new(
                ProviderId::new("youtube_music".to_owned()).unwrap(),
                SourceScope::Global,
                id.to_owned(),
            )
            .unwrap(),
            TrackMetadata::new(
                title.to_owned(),
                artists
                    .iter()
                    .map(|name| ArtistCredit::new((*name).to_owned(), None).unwrap())
                    .collect(),
                duration,
            )
            .unwrap(),
        )
    }

    #[test]
    fn upload_descriptions_and_featuring_credits_are_removed() {
        assert_eq!(normalize_title("Espresso (Official Video)"), "espresso");
        assert_eq!(
            normalize_title("Not Like Us [Official Music Video]"),
            "not like us"
        );
        assert_eq!(
            normalize_title("luther (feat. SZA) (Official Audio)"),
            "luther"
        );
        assert_eq!(
            normalize_title("Die With A Smile ft. Bruno Mars"),
            "die with a smile"
        );
        assert_eq!(normalize_title("APT. (Lyric Video)"), "apt");
        assert_eq!(normalize_title("Unclosed (Official"), "unclosed official");
    }

    #[test]
    fn version_markers_stay_because_they_are_different_recordings() {
        assert_eq!(normalize_title("Espresso (Remix)"), "espresso remix");
        assert_eq!(
            normalize_title("Espresso [Live at Coachella]"),
            "espresso live at coachella"
        );
        assert_ne!(
            normalize_title("Espresso (Remix)"),
            normalize_title("Espresso")
        );
    }

    #[test]
    fn the_studio_recording_of_the_same_song_is_picked() {
        let video = candidate(
            "OMV1",
            "Espresso (Official Video)",
            &["Sabrina Carpenter"],
            Some(185_000),
        );
        let results = [
            candidate("OMV1", "Espresso", &["Sabrina Carpenter"], Some(175_000)),
            candidate(
                "ATVremix",
                "Espresso (Remix)",
                &["Sabrina Carpenter"],
                Some(176_000),
            ),
            candidate("ATVcover", "Espresso", &["Someone Else"], Some(175_000)),
            candidate("ATV1", "Espresso", &["Sabrina Carpenter"], Some(175_000)),
        ];

        assert_eq!(
            pick_studio(&video, &results).map(|pick| pick.source().external_id()),
            Some("ATV1")
        );
    }

    #[test]
    fn durations_must_agree_when_both_are_known() {
        let video = candidate("OMV1", "Song (Official Video)", &["Artist"], Some(240_000));
        for (studio, expected) in [
            (Some(244_000), true),
            (Some(246_000), false),
            (Some(211_000), true),
            (Some(209_000), false),
            (None, true),
        ] {
            let results = [candidate("ATV1", "Song", &["Artist"], studio)];
            assert_eq!(
                pick_studio(&video, &results).is_some(),
                expected,
                "{studio:?}"
            );
        }
    }

    #[test]
    fn any_credited_artist_may_carry_the_primary_name() {
        let key = SongKey::of(&candidate(
            "OMV1",
            "Luther (Official Video)",
            &["Kendrick Lamar"],
            None,
        ))
        .unwrap();

        assert!(key.matches("luther", ["Kendrick Lamar", "SZA"], Some(180_000)));
        assert!(!key.matches("luther", ["SZA"], Some(180_000)));
    }
}
