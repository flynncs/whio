//! Multi-seed YouTube Music Watch Radio expansion and intersection scoring.
//!
//! Seeds are restricted to clean studio recordings (`VideoType::Atv`) so
//! `get_watch_playlist` returns studio tracks with album metadata rather than
//! music videos or UGC uploads. Tracks returned by 2+ independent personal
//! seeds are ranked ahead of single-seed tracks via reciprocal rank fusion.

use std::collections::{HashMap, HashSet};

use crate::{
    features::{
        music_library::{
            catalogue::{
                CatalogueProvider, CatalogueSearch, ProviderError, SearchLimit, SearchQuery,
            },
            domain::{SourceIdentity, YOUTUBE_MUSIC_PROVIDER_ID},
        },
        playlists::managed::{
            editorial::{EditorialCatalogue, EditorialTrack, VideoType, WatchRadioLimit},
            studio_match::{SongKey, normalize_name, normalize_title},
        },
    },
    platform::request::RequestContext,
};

const RRF_K: f64 = 60.0;
const STUDIO_SEED_SEARCH_LIMIT: u32 = 5;

/// Candidate seed for Watch Radio expansion.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RadioSeed {
    pub source: SourceIdentity,
    pub title: String,
    pub artist: String,
    pub duration_ms: Option<u64>,
    pub video_type: Option<VideoType>,
}

/// Bounds for multi-seed Watch Radio fan-out.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct RadioConfig {
    pub max_seeds: usize,
    pub per_seed_limit: WatchRadioLimit,
    pub max_results: usize,
}

impl Default for RadioConfig {
    fn default() -> Self {
        Self {
            max_seeds: 5,
            per_seed_limit: WatchRadioLimit::new(25).expect("25 is within 1..=50"),
            max_results: 50,
        }
    }
}

/// Exclusions applied to scored Watch Radio results.
#[derive(Debug, Clone, Default)]
pub struct RadioExclusions {
    pub external_ids: HashSet<String>,
    pub normalized_title_artists: HashSet<(String, String)>,
}

impl RadioExclusions {
    pub fn insert_title_artist(&mut self, title: &str, artist: &str) {
        let norm_title = normalize_title(title);
        let norm_artist = normalize_name(artist);
        if !norm_title.is_empty() && !norm_artist.is_empty() {
            self.normalized_title_artists
                .insert((norm_title, norm_artist));
        }
    }

    fn contains_track(&self, track: &EditorialTrack) -> bool {
        if self
            .external_ids
            .contains(track.candidate.source().external_id())
        {
            return true;
        }
        let norm_title = normalize_title(track.candidate.title());
        let Some(primary_artist) = track.candidate.artists().first() else {
            return false;
        };
        let norm_artist = normalize_name(primary_artist.name());
        self.normalized_title_artists
            .contains(&(norm_title, norm_artist))
    }
}

/// Scored radio candidate with multi-seed convergence count.
#[derive(Debug, Clone)]
pub struct RankedRadioCandidate {
    pub track: EditorialTrack,
    pub seed_hits: usize,
    pub score: f64,
}

/// Result of expanding multiple personal seeds through Watch Radio.
#[derive(Debug, Clone)]
pub struct RadioExpansion {
    pub candidates: Vec<RankedRadioCandidate>,
    pub seeds_attempted: usize,
    pub seeds_succeeded: usize,
    pub seeds_failed: usize,
}

/// Resolves candidate seeds into verified `ATV` `SourceIdentity` values.
///
/// Seeds already marked `VideoType::Atv` are kept directly. Non-`Atv` seeds
/// (such as `Omv` or unknown) are resolved to studio audio via `song_search`
/// + strict `SongKey` matching when available, or dropped otherwise.
pub async fn resolve_atv_seeds(
    seeds: &[RadioSeed],
    song_search: Option<&dyn CatalogueProvider>,
    max_seeds: usize,
    context: &RequestContext,
) -> Vec<SourceIdentity> {
    let mut resolved = Vec::new();
    let mut seen_ids = HashSet::new();

    for seed in seeds {
        if resolved.len() >= max_seeds {
            break;
        }
        if seed.source.provider_id().as_str() != YOUTUBE_MUSIC_PROVIDER_ID {
            continue;
        }
        if seed.video_type == Some(VideoType::Atv) {
            if seen_ids.insert(seed.source.external_id().to_owned()) {
                resolved.push(seed.source.clone());
            }
            continue;
        }

        let Some(provider) = song_search else {
            continue;
        };

        let key = SongKey {
            title: normalize_title(&seed.title),
            artist: normalize_name(&seed.artist),
            duration_ms: seed.duration_ms,
        };
        if key.title.is_empty() || key.artist.is_empty() {
            continue;
        }

        let query_str = format!("{} {}", seed.artist, normalize_title(&seed.title));
        let Ok(query) = SearchQuery::new(query_str) else {
            continue;
        };
        let Ok(limit) = SearchLimit::new(STUDIO_SEED_SEARCH_LIMIT) else {
            continue;
        };
        let search = CatalogueSearch::new(query, limit);
        let Ok(results) = provider.search_tracks(&search, context).await else {
            continue;
        };

        let studio = results.into_iter().find(|candidate| {
            candidate.source().provider_id().as_str() == YOUTUBE_MUSIC_PROVIDER_ID
                && candidate.source() != &seed.source
                && key.matches_candidate(candidate)
        });
        if let Some(candidate) = studio
            && seen_ids.insert(candidate.source().external_id().to_owned())
        {
            resolved.push(candidate.source().clone());
        }
    }

    resolved
}

/// Runs Watch Radio across resolved `ATV` seeds and scores candidates by
/// multi-seed convergence. Partial seed failures (`SourceNotFound`, transient
/// errors) degrade gracefully without failing the batch.
pub async fn expand_watch_radio(
    editorial: &dyn EditorialCatalogue,
    song_search: Option<&dyn CatalogueProvider>,
    seeds: &[RadioSeed],
    exclusions: &RadioExclusions,
    config: RadioConfig,
    context: &RequestContext,
) -> RadioExpansion {
    let atv_seeds = resolve_atv_seeds(seeds, song_search, config.max_seeds, context).await;
    let mut merged_exclusions = exclusions.clone();
    for seed in seeds {
        merged_exclusions
            .external_ids
            .insert(seed.source.external_id().to_owned());
        merged_exclusions.insert_title_artist(&seed.title, &seed.artist);
    }
    for atv in &atv_seeds {
        merged_exclusions
            .external_ids
            .insert(atv.external_id().to_owned());
    }

    let mut per_seed_lists = Vec::with_capacity(atv_seeds.len());
    let mut seeds_succeeded = 0_usize;
    let mut seeds_failed = 0_usize;

    for seed in &atv_seeds {
        match editorial
            .watch_radio(seed, config.per_seed_limit, context)
            .await
        {
            Ok(tracks) => {
                seeds_succeeded += 1;
                per_seed_lists.push(tracks);
            }
            Err(error @ ProviderError::SourceNotFound) => {
                tracing::debug!(
                    seed = seed.external_id(),
                    %error,
                    "watch-radio seed unavailable, skipping"
                );
                seeds_failed += 1;
            }
            Err(error) => {
                tracing::warn!(
                    seed = seed.external_id(),
                    %error,
                    "watch-radio seed failed, continuing batch"
                );
                seeds_failed += 1;
            }
        }
    }

    let candidates = score_radio_results(&per_seed_lists, &merged_exclusions, config.max_results);

    RadioExpansion {
        candidates,
        seeds_attempted: atv_seeds.len(),
        seeds_succeeded,
        seeds_failed,
    }
}

/// Scores Watch Radio lists across multiple seeds.
///
/// Tracks appearing in 2+ seed radios rank strictly ahead of single-seed
/// tracks; ties break by `Atv` preference, reciprocal rank fusion score,
/// and deterministic external ID order.
pub fn score_radio_results(
    seed_lists: &[Vec<EditorialTrack>],
    exclusions: &RadioExclusions,
    max_results: usize,
) -> Vec<RankedRadioCandidate> {
    struct Acc {
        track: EditorialTrack,
        seed_hits: usize,
        rrf_score: f64,
    }

    let mut by_key: HashMap<(String, String), Acc> = HashMap::new();

    for list in seed_lists {
        let mut seen_in_seed: HashSet<(String, String)> = HashSet::new();
        for (rank, track) in list.iter().enumerate() {
            if exclusions.contains_track(track) {
                continue;
            }
            let key = dedup_key(track);
            if !seen_in_seed.insert(key.clone()) {
                continue;
            }
            let rrf = 1.0 / (RRF_K + (rank as f64) + 1.0);
            match by_key.get_mut(&key) {
                Some(acc) => {
                    acc.seed_hits += 1;
                    acc.rrf_score += rrf;
                    if acc.track.video_type != Some(VideoType::Atv)
                        && track.video_type == Some(VideoType::Atv)
                    {
                        acc.track = track.clone();
                    }
                }
                None => {
                    by_key.insert(
                        key,
                        Acc {
                            track: track.clone(),
                            seed_hits: 1,
                            rrf_score: rrf,
                        },
                    );
                }
            }
        }
    }

    let mut ranked: Vec<RankedRadioCandidate> = by_key
        .into_values()
        .map(|acc| RankedRadioCandidate {
            track: acc.track,
            seed_hits: acc.seed_hits,
            score: (acc.seed_hits as f64) * 10.0 + acc.rrf_score,
        })
        .collect();

    ranked.sort_by(|a, b| {
        b.seed_hits
            .cmp(&a.seed_hits)
            .then_with(|| {
                (b.track.video_type == Some(VideoType::Atv))
                    .cmp(&(a.track.video_type == Some(VideoType::Atv)))
            })
            .then_with(|| b.score.total_cmp(&a.score))
            .then_with(|| {
                a.track
                    .candidate
                    .source()
                    .external_id()
                    .cmp(b.track.candidate.source().external_id())
            })
    });
    ranked.truncate(max_results);
    ranked
}

fn dedup_key(track: &EditorialTrack) -> (String, String) {
    let title = normalize_title(track.candidate.title());
    let artist = track
        .candidate
        .artists()
        .first()
        .map(|a| normalize_name(a.name()))
        .unwrap_or_default();
    if title.is_empty() || artist.is_empty() {
        (
            track.candidate.source().external_id().to_owned(),
            String::new(),
        )
    } else {
        (title, artist)
    }
}

#[cfg(test)]
mod tests {
    use std::sync::{Arc, Mutex};

    use async_trait::async_trait;

    use super::*;
    use crate::{
        features::{
            music_library::{
                catalogue::CatalogueCandidate,
                domain::{ArtistCredit, ProviderId, SourceScope, TrackMetadata},
            },
            playlists::managed::editorial::{
                ChartCountry, Charts, EditorialPlaylist, EditorialPlaylistTracks, MoodParams,
                MoodSection, PlaylistSearch, PlaylistTrackLimit,
            },
        },
        platform::request::RequestId,
    };

    fn ytm_source(id: &str) -> SourceIdentity {
        SourceIdentity::new(
            ProviderId::new(YOUTUBE_MUSIC_PROVIDER_ID.to_owned()).unwrap(),
            SourceScope::Global,
            id.to_owned(),
        )
        .unwrap()
    }

    fn editorial_track(
        id: &str,
        title: &str,
        artist: &str,
        duration_ms: Option<u64>,
        video_type: Option<VideoType>,
    ) -> EditorialTrack {
        let candidate = CatalogueCandidate::new(
            ytm_source(id),
            TrackMetadata::new(
                title.to_owned(),
                vec![ArtistCredit::new(artist.to_owned(), None).unwrap()],
                duration_ms,
            )
            .unwrap(),
        );
        EditorialTrack {
            candidate,
            video_type,
        }
    }

    fn ctx() -> RequestContext {
        RequestContext::new(RequestId::new("radio-test".to_owned()).unwrap())
    }

    #[derive(Default)]
    struct MockEditorial {
        radios: HashMap<String, Result<Vec<EditorialTrack>, ProviderError>>,
        called_seeds: Mutex<Vec<String>>,
    }

    #[async_trait]
    impl EditorialCatalogue for MockEditorial {
        async fn charts(
            &self,
            _country: &ChartCountry,
            _context: &RequestContext,
        ) -> Result<Charts, ProviderError> {
            unreachable!()
        }

        async fn mood_categories(
            &self,
            _context: &RequestContext,
        ) -> Result<Vec<MoodSection>, ProviderError> {
            unreachable!()
        }

        async fn mood_playlists(
            &self,
            _params: &MoodParams,
            _context: &RequestContext,
        ) -> Result<Vec<EditorialPlaylist>, ProviderError> {
            unreachable!()
        }

        async fn search_playlists(
            &self,
            _search: &PlaylistSearch,
            _context: &RequestContext,
        ) -> Result<Vec<EditorialPlaylist>, ProviderError> {
            unreachable!()
        }

        async fn fetch_playlist(
            &self,
            _source: &SourceIdentity,
            _limit: PlaylistTrackLimit,
            _context: &RequestContext,
        ) -> Result<EditorialPlaylistTracks, ProviderError> {
            unreachable!()
        }

        async fn watch_radio(
            &self,
            seed: &SourceIdentity,
            _limit: WatchRadioLimit,
            _context: &RequestContext,
        ) -> Result<Vec<EditorialTrack>, ProviderError> {
            self.called_seeds
                .lock()
                .unwrap()
                .push(seed.external_id().to_owned());
            match self.radios.get(seed.external_id()) {
                Some(Ok(tracks)) => Ok(tracks.clone()),
                Some(Err(ProviderError::SourceNotFound)) => Err(ProviderError::SourceNotFound),
                Some(Err(_)) => Err(ProviderError::ProviderUnavailable),
                None => Err(ProviderError::SourceNotFound),
            }
        }
    }

    struct MockSearch {
        results: Vec<CatalogueCandidate>,
    }

    #[async_trait]
    impl CatalogueProvider for MockSearch {
        async fn search_tracks(
            &self,
            _search: &CatalogueSearch,
            _context: &RequestContext,
        ) -> Result<Vec<CatalogueCandidate>, ProviderError> {
            Ok(self.results.clone())
        }
    }

    #[test]
    fn multi_seed_scorer_ranks_intersections_above_single_seed_tracks_and_filters_exclusions() {
        let seed_a = vec![
            editorial_track(
                "SEED_1",
                "Seed Song",
                "Artist S",
                Some(200_000),
                Some(VideoType::Atv),
            ),
            editorial_track(
                "SINGLE_TOP",
                "Single Top",
                "Artist A",
                Some(200_000),
                Some(VideoType::Atv),
            ),
            editorial_track(
                "COOL_1",
                "Cooldown Song",
                "Artist C",
                Some(200_000),
                Some(VideoType::Atv),
            ),
            editorial_track(
                "SHARED_1",
                "Shared Gem",
                "Artist B",
                Some(210_000),
                Some(VideoType::Omv),
            ),
        ];
        let seed_b = vec![
            editorial_track(
                "SHARED_1_ATV",
                "Shared Gem",
                "Artist B",
                Some(210_000),
                Some(VideoType::Atv),
            ),
            editorial_track(
                "SINGLE_B",
                "Single B",
                "Artist D",
                Some(190_000),
                Some(VideoType::Atv),
            ),
        ];

        let mut exclusions = RadioExclusions::default();
        exclusions.external_ids.insert("SEED_1".to_owned());
        exclusions.insert_title_artist("Cooldown Song", "Artist C");

        let ranked = score_radio_results(&[seed_a, seed_b], &exclusions, 20);

        assert_eq!(ranked.len(), 3);
        assert_eq!(
            ranked[0].track.candidate.source().external_id(),
            "SHARED_1_ATV"
        );
        assert_eq!(ranked[0].seed_hits, 2);
        assert_eq!(ranked[0].track.video_type, Some(VideoType::Atv));
        assert!(
            ranked
                .iter()
                .all(|c| c.track.candidate.source().external_id() != "SEED_1")
        );
        assert!(
            ranked
                .iter()
                .all(|c| c.track.candidate.source().external_id() != "COOL_1")
        );
    }

    #[tokio::test]
    async fn resolve_atv_seeds_upgrades_omv_and_drops_unresolvable_seeds() {
        let studio_candidate = CatalogueCandidate::new(
            ytm_source("ATV_RESOLVED"),
            TrackMetadata::new(
                "Temptation".to_owned(),
                vec![ArtistCredit::new("New Order".to_owned(), None).unwrap()],
                Some(320_000),
            )
            .unwrap(),
        );
        let search = MockSearch {
            results: vec![studio_candidate],
        };

        let seeds = vec![
            RadioSeed {
                source: ytm_source("ATV_DIRECT"),
                title: "Blue Monday".to_owned(),
                artist: "New Order".to_owned(),
                duration_ms: Some(449_000),
                video_type: Some(VideoType::Atv),
            },
            RadioSeed {
                source: ytm_source("OMV_UPGRADEABLE"),
                title: "Temptation (Official Music Video)".to_owned(),
                artist: "New Order".to_owned(),
                duration_ms: Some(322_000),
                video_type: Some(VideoType::Omv),
            },
            RadioSeed {
                source: ytm_source("OMV_UNRESOLVABLE"),
                title: "Rare Live Clip".to_owned(),
                artist: "Unknown".to_owned(),
                duration_ms: Some(200_000),
                video_type: Some(VideoType::Omv),
            },
        ];

        let resolved = resolve_atv_seeds(&seeds, Some(&search), 5, &ctx()).await;
        assert_eq!(
            resolved.iter().map(|s| s.external_id()).collect::<Vec<_>>(),
            vec!["ATV_DIRECT", "ATV_RESOLVED"]
        );
    }

    #[tokio::test]
    async fn expand_watch_radio_survives_partial_seed_failure() {
        let mut radios = HashMap::new();
        radios.insert(
            "ATV_1".to_owned(),
            Ok(vec![editorial_track(
                "REC_1",
                "Recovered Track",
                "Artist R",
                Some(200_000),
                Some(VideoType::Atv),
            )]),
        );
        radios.insert("ATV_2".to_owned(), Err(ProviderError::SourceNotFound));

        let editorial = Arc::new(MockEditorial {
            radios,
            called_seeds: Mutex::new(Vec::new()),
        });

        let seeds = vec![
            RadioSeed {
                source: ytm_source("ATV_1"),
                title: "Seed One".to_owned(),
                artist: "Artist 1".to_owned(),
                duration_ms: Some(200_000),
                video_type: Some(VideoType::Atv),
            },
            RadioSeed {
                source: ytm_source("ATV_2"),
                title: "Removed Seed".to_owned(),
                artist: "Artist 2".to_owned(),
                duration_ms: Some(200_000),
                video_type: Some(VideoType::Atv),
            },
        ];

        let expansion = expand_watch_radio(
            editorial.as_ref(),
            None,
            &seeds,
            &RadioExclusions::default(),
            RadioConfig::default(),
            &ctx(),
        )
        .await;

        assert_eq!(expansion.seeds_attempted, 2);
        assert_eq!(expansion.seeds_succeeded, 1);
        assert_eq!(expansion.seeds_failed, 1);
        assert_eq!(expansion.candidates.len(), 1);
        assert_eq!(
            expansion.candidates[0]
                .track
                .candidate
                .source()
                .external_id(),
            "REC_1"
        );
    }
}
