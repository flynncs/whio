use std::{cmp::Reverse, collections::HashSet};

use unicode_normalization::UnicodeNormalization;

use crate::library::domain::{
    AlbumEntry, MatchRecord, normalize_for_matching, strict_recording_match,
};

use super::ports::{
    CandidateFile, ExpectedTrack, MbRecording, MbRelease, ReleaseCandidate, SearchText,
};

const AUDIO_EXTENSIONS: &[&str] = &[
    "flac", "mp3", "m4a", "aac", "ogg", "opus", "wav", "aiff", "alac",
];
const LOSSLESS_EXTENSIONS: &[&str] = &["flac", "wav", "aiff", "alac"];
const EXCLUDED_VERSIONS: &[&str] = &[
    "live",
    "remix",
    "instrumental",
    "karaoke",
    "cover",
    "acoustic",
];
const PIN_LENGTH_TOLERANCE_MS: i64 = 3_000;
const FOLDER_LENGTH_TOLERANCE_MS: i64 = 5_000;
const RECORDING_LENGTH_TOLERANCE_MS: i64 = 3_000;

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Pinned<T> {
    Unique(T),
    NotFound,
    Ambiguous,
}

pub(super) fn collapse_album_entries(entries: &[AlbumEntry]) -> Vec<&AlbumEntry> {
    let mut kept: Vec<&AlbumEntry> = Vec::new();
    for (pos, entry) in entries.iter().enumerate() {
        let remote = album_record(entry);
        let candidates = entries
            .iter()
            .enumerate()
            .filter(|(p, c)| *p != pos && same_primary_artist(c, entry))
            .map(|(_, c)| album_record(c))
            .collect();
        let unidentified = entry
            .track()
            .metadata()
            .musicbrainz_recording_id()
            .is_none()
            && entry.track().metadata().isrc().is_none();
        let duplicate = strict_recording_match(&remote, candidates)
            .is_some_and(|t| kept.iter().any(|c| c.track().id().to_string() == t));
        if !unidentified || !duplicate {
            kept.push(entry);
        }
    }
    kept
}

fn same_primary_artist(left: &AlbumEntry, right: &AlbumEntry) -> bool {
    matches!(
        (left.track().artists().first(), right.track().artists().first()),
        (Some(l), Some(r))
            if l.musicbrainz_artist_id() == r.musicbrainz_artist_id()
                && normalize_for_matching(l.name()) == normalize_for_matching(r.name())
    )
}

fn album_record(entry: &AlbumEntry) -> MatchRecord {
    let t = entry.track();
    MatchRecord::new(
        t.id().to_string(),
        t.title(),
        t.artists().iter().map(|a| a.name().to_owned()).collect(),
        t.duration_ms(),
        "",
        t.metadata().musicbrainz_recording_id().map(str::to_owned),
        t.metadata().isrc().map(str::to_owned),
        None,
        true,
    )
}

pub fn pin_release(candidates: Vec<MbRelease>, expected: &[ExpectedTrack]) -> Pinned<MbRelease> {
    let expected_lens: Vec<Option<i64>> = expected
        .iter()
        .map(|t| t.length_ms.map(i64::from))
        .collect();
    let survivors: Vec<MbRelease> = candidates
        .into_iter()
        .filter(|r| {
            r.tracks.len() == expected.len()
                && lengths_agree(
                    r.tracks
                        .iter()
                        .map(|t| t.length_ms.map(i64::from))
                        .collect(),
                    expected_lens.clone(),
                    PIN_LENGTH_TOLERANCE_MS,
                )
        })
        .collect();
    if survivors.is_empty() {
        return Pinned::NotFound;
    }
    let mut signatures: Vec<Vec<(String, Option<u32>)>> = Vec::new();
    for r in &survivors {
        let sig: Vec<_> = r
            .tracks
            .iter()
            .map(|t| (normalise(&t.title), t.length_ms))
            .collect();
        if !signatures.contains(&sig) {
            signatures.push(sig);
        }
    }
    if signatures.len() > 1 {
        Pinned::Ambiguous
    } else {
        Pinned::Unique(survivors.into_iter().next().expect("survivor exists"))
    }
}

pub fn pin_recording(
    candidates: Vec<MbRecording>,
    title: &str,
    length_ms: Option<u32>,
) -> Pinned<MbRecording> {
    let wanted = normalise(title);
    let matches: Vec<MbRecording> = candidates
        .into_iter()
        .filter(|r| {
            normalise(&r.title) == wanted
                && match (r.length_ms, length_ms) {
                    (Some(a), Some(b)) => {
                        (i64::from(a) - i64::from(b)).abs() <= PIN_LENGTH_TOLERANCE_MS
                    }
                    _ => true,
                }
        })
        .collect();
    match matches.len() {
        0 => Pinned::NotFound,
        1 => Pinned::Unique(matches.into_iter().next().expect("one match")),
        _ => Pinned::Ambiguous,
    }
}

pub fn query_texts(artist: &str, title: &str) -> Vec<SearchText> {
    let full = format!("{artist} {title}");
    let stripped = clean(&full, true);
    let mut texts = SearchText::new(&stripped).into_iter().collect::<Vec<_>>();
    let kept = clean(&full, false);
    if kept != stripped
        && let Some(text) = SearchText::new(&kept)
    {
        texts.push(text);
    }
    texts
}

pub fn normalise(text: &str) -> String {
    clean(text, true)
}

fn clean(text: &str, strip: bool) -> String {
    let text = if strip {
        let mut out = String::new();
        let mut depth = 0u32;
        for ch in text.chars() {
            match ch {
                '(' | '[' => depth += 1,
                ')' | ']' => depth = depth.saturating_sub(1),
                c if depth == 0 => out.push(c),
                _ => {}
            }
        }
        out
    } else {
        text.to_owned()
    };
    text.nfkc()
        .collect::<String>()
        .to_lowercase()
        .chars()
        .filter(|c| c.is_alphanumeric() || c.is_whitespace())
        .collect::<String>()
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ")
}

fn extension(name: &str) -> Option<String> {
    name.rsplit_once('.')
        .map(|(_, ext)| ext)
        .filter(|ext| !ext.is_empty())
        .map(str::to_ascii_lowercase)
}

fn is_audio(file: &CandidateFile) -> bool {
    extension(&file.name).is_some_and(|ext| AUDIO_EXTENSIONS.contains(&ext.as_str()))
}

fn is_lossless(file: &CandidateFile) -> bool {
    extension(&file.name).is_some_and(|ext| LOSSLESS_EXTENSIONS.contains(&ext.as_str()))
}

pub fn accepted_for_release(
    candidates: Vec<ReleaseCandidate>,
    expected_count: usize,
    expected_lengths: &[Option<u32>],
    budget: usize,
) -> Vec<ReleaseCandidate> {
    let expected: Vec<Option<i64>> = expected_lengths.iter().map(|l| l.map(i64::from)).collect();
    let accepted = candidates
        .into_iter()
        .filter_map(|c| {
            let audio: Vec<CandidateFile> =
                c.files.iter().filter(|f| is_audio(f)).cloned().collect();
            if audio.is_empty() || audio.len() != expected_count {
                return None;
            }
            let actual = audio
                .iter()
                .map(|f| f.facts.duration_seconds.map(|s| s as i64 * 1_000))
                .collect();
            lengths_agree(actual, expected.clone(), FOLDER_LENGTH_TOLERANCE_MS)
                .then_some(ReleaseCandidate { files: audio, ..c })
        })
        .collect();
    truncate(rank(accepted), budget)
}

pub fn accepted_for_recording(
    candidates: Vec<ReleaseCandidate>,
    title: &str,
    length_ms: Option<u32>,
    budget: usize,
) -> Vec<ReleaseCandidate> {
    let wanted = normalise(title);
    let requested_excluded = has_excluded_version(&clean(title, false));
    let mut accepted = Vec::new();
    for c in candidates {
        for f in c.files {
            if !is_audio(&f) {
                continue;
            }
            let stem = f.name.rsplit_once('.').map_or(f.name.as_str(), |(s, _)| s);
            if !clean(stem, true).contains(&wanted) {
                continue;
            }
            if !requested_excluded && has_excluded_version(&clean(stem, false)) {
                continue;
            }
            if let (Some(s), Some(l)) = (f.facts.duration_seconds, length_ms)
                && (s as i64 * 1_000 - i64::from(l)).abs() > RECORDING_LENGTH_TOLERANCE_MS
            {
                continue;
            }
            accepted.push(ReleaseCandidate {
                source: c.source.clone(),
                peer: c.peer.clone(),
                files: vec![f],
            });
        }
    }
    truncate(rank(accepted), budget)
}

fn has_excluded_version(stem: &str) -> bool {
    stem.split_whitespace()
        .any(|w| EXCLUDED_VERSIONS.contains(&w))
}

fn lengths_agree(actual: Vec<Option<i64>>, expected: Vec<Option<i64>>, tolerance: i64) -> bool {
    if actual.iter().any(Option::is_none) || expected.iter().any(Option::is_none) {
        return true;
    }
    let mut a: Vec<i64> = actual.into_iter().flatten().collect();
    let mut b: Vec<i64> = expected.into_iter().flatten().collect();
    a.sort_unstable();
    b.sort_unstable();
    a.iter().zip(&b).all(|(x, y)| (x - y).abs() <= tolerance)
}

pub fn rank(mut candidates: Vec<ReleaseCandidate>) -> Vec<ReleaseCandidate> {
    candidates.sort_by_key(|c| {
        let lossless = c.files.iter().any(is_audio) && c.files.iter().all(is_lossless);
        (
            u8::from(!lossless),
            u8::from(c.peer.has_free_slot != Some(true)),
            c.peer.queue_length.map_or((1u8, 0u32), |q| (0, q)),
            c.peer
                .upload_speed
                .map_or((1u8, Reverse(0u64)), |s| (0, Reverse(s))),
        )
    });
    candidates
}

fn truncate(candidates: Vec<ReleaseCandidate>, budget: usize) -> Vec<ReleaseCandidate> {
    let mut users = HashSet::new();
    candidates
        .into_iter()
        .filter(|c| c.user().is_some_and(|u| users.insert(u.to_owned())))
        .take(budget)
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::acquisition::ports::{FileFacts, MbId, PeerFacts, TransferInput};
    use uuid::Uuid;

    fn file(name: &str, seconds: Option<u32>) -> CandidateFile {
        CandidateFile {
            input: TransferInput::SoulseekFile {
                peer: "peer-a".to_owned(),
                path: name.to_owned(),
                size_bytes: 1,
            },
            name: name.to_owned(),
            facts: FileFacts {
                duration_seconds: seconds,
                ..FileFacts::default()
            },
        }
    }

    fn cand(source: &str, mut files: Vec<CandidateFile>) -> ReleaseCandidate {
        for f in &mut files {
            let TransferInput::SoulseekFile { peer, .. } = &mut f.input;
            *peer = source.split(':').next().unwrap().to_owned();
        }
        ReleaseCandidate {
            source: source.to_owned(),
            peer: PeerFacts::default(),
            files,
        }
    }

    #[test]
    fn query_selection_and_ranking_rules() {
        let q: Vec<_> = query_texts("Beyoncé [Deluxe]", "Crazy in Love (Remix)")
            .into_iter()
            .map(|t| t.as_str().to_owned())
            .collect();
        assert_eq!(
            q,
            vec![
                "beyoncé crazy in love",
                "beyoncé deluxe crazy in love remix"
            ]
        );
        assert_eq!(query_texts("Artist", "Title").len(), 1);

        let mut lossy = cand("lossy", vec![file("One.mp3", Some(200))]);
        lossy.peer.has_free_slot = Some(true);
        let lossless = cand("lossless", vec![file("One.flac", Some(200))]);
        assert_eq!(rank(vec![lossy, lossless])[0].source, "lossless");

        let live = cand("a", vec![file("Title (Live).flac", Some(200))]);
        assert!(accepted_for_recording(vec![live.clone()], "Title", Some(200_000), 10).is_empty());
        assert_eq!(
            accepted_for_recording(vec![live], "Title (Live)", Some(200_000), 10).len(),
            1
        );
    }

    #[test]
    fn release_and_recording_pinning() {
        let mk = |n: u8, lens: &[Option<u32>]| MbRelease {
            id: MbId::new(Uuid::from_u128(u128::from(n))),
            artist: "An Artist".to_owned(),
            title: "An Album".to_owned(),
            tracks: lens
                .iter()
                .enumerate()
                .map(|(i, l)| ExpectedTrack {
                    disc: 1,
                    position: (i + 1) as u16,
                    title: format!("Track {}", i + 1),
                    length_ms: *l,
                })
                .collect(),
        };
        let exp = mk(0, &[Some(201_000), Some(181_000)]).tracks;
        assert!(matches!(
            pin_release(vec![mk(1, &[Some(200_000), Some(180_000)])], &exp),
            Pinned::Unique(r) if r.id == MbId::new(Uuid::from_u128(1))
        ));
        assert_eq!(
            pin_release(vec![mk(1, &[Some(200_000)])], &exp),
            Pinned::NotFound
        );
    }
}
