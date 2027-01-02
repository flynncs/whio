//! Niche music discovery via human-made YouTube Music community playlists.
//!
//! Queries YTM community playlists ("underrated ...", "if you like ...", genre
//! deep cuts), fetches their tracklists, scores tracks by cross-playlist
//! convergence and RRF rank, and adjusts weight using the user's
//! `obscurity_level` so lesser-known artists beat overplayed familiar ones.

use std::collections::{HashMap, HashSet};

use crate::platform::request::RequestContext;
use crate::playlists::{
    managed::{
        editorial::{
            EditorialCatalogue, EditorialPlaylist, EditorialTrack, PlaylistSearch,
            PlaylistSearchScope, PlaylistTrackLimit, VideoType,
        },
        studio_match::{normalize_name, normalize_title},
    },
    radio::RadioExclusions,
};

const RRF_K: f64 = 60.0;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct CommunityDiscoveryConfig {
    pub max_queries: usize,
    pub playlists_per_query: u8,
    pub max_playlists_to_fetch: usize,
    pub tracks_per_playlist: u16,
    pub max_results: usize,
    pub max_per_artist: usize,
    pub min_playlist_tracks: u32,
    pub max_playlist_tracks: u32,
}

impl Default for CommunityDiscoveryConfig {
    fn default() -> Self {
        Self {
            max_queries: 3,
            playlists_per_query: 6,
            max_playlists_to_fetch: 3,
            tracks_per_playlist: 45,
            max_results: 40,
            max_per_artist: 2,
            min_playlist_tracks: 12,
            max_playlist_tracks: 300,
        }
    }
}

#[derive(Debug, Clone, Default)]
pub struct CommunityDiscoveryRequest {
    pub seed_artists: Vec<String>,
    pub vibe_tags: Vec<String>,
    pub era: Option<String>,
    pub obscurity_level: f64,
    /// Normalized via `normalize_name`.
    pub known_artists: HashSet<String>,
    pub exclusions: RadioExclusions,
}

#[derive(Debug, Clone)]
pub struct RankedCommunityCandidate {
    pub track: EditorialTrack,
    pub playlist_hits: usize,
    pub artist_playlist_hits: usize,
    pub known_artist: bool,
    pub score: f64,
}

#[derive(Debug, Clone, Default)]
pub struct CommunityDiscoveryResult {
    pub candidates: Vec<RankedCommunityCandidate>,
    pub queries_run: Vec<String>,
    pub playlists_fetched: usize,
}

fn clean_unique_terms(values: &[String]) -> Vec<String> {
    let mut seen = HashSet::new();
    let mut out = Vec::new();
    for raw in values {
        let trimmed = raw.trim();
        if trimmed.is_empty() {
            continue;
        }
        let key = trimmed.to_ascii_lowercase();
        if seen.insert(key) {
            out.push(trimmed.to_owned());
        }
    }
    out
}

/// Builds search queries targeting human-made YTM community playlists based on
/// seed artists, vibe tags, era, and `obscurity_level`.
pub fn build_community_queries(
    request: &CommunityDiscoveryRequest,
    max_queries: usize,
) -> Vec<String> {
    if max_queries == 0 {
        return Vec::new();
    }

    let seed_artists = clean_unique_terms(&request.seed_artists);
    let vibe_tags = clean_unique_terms(&request.vibe_tags);
    let era = request
        .era
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(str::to_owned);

    let mut candidates = Vec::new();
    if request.obscurity_level >= 0.85 {
        if !seed_artists.is_empty() && !vibe_tags.is_empty() {
            candidates.push(format!("underrated {} {}", vibe_tags[0], seed_artists[0]));
        }
        if seed_artists.len() >= 2 {
            candidates.push(format!(
                "if you like {} {}",
                seed_artists[0], seed_artists[1]
            ));
        } else if seed_artists.len() == 1 {
            candidates.push(format!("underrated artists like {}", seed_artists[0]));
        }
        if !vibe_tags.is_empty() {
            let line = match &era {
                Some(e) => format!("{e} {} indie deep cuts", vibe_tags[0]),
                None => format!("{} indie deep cuts", vibe_tags[0]),
            };
            candidates.push(line);
        } else if let Some(ref e) = era {
            candidates.push(format!("{e} underrated indie"));
        }
    } else {
        if !seed_artists.is_empty() && !vibe_tags.is_empty() {
            candidates.push(format!("{} {} mix", seed_artists[0], vibe_tags[0]));
        }
        if seed_artists.len() >= 2 {
            candidates.push(format!("{} {} playlist", seed_artists[0], seed_artists[1]));
        } else if seed_artists.len() == 1 {
            candidates.push(format!("artists like {}", seed_artists[0]));
        }
        if !vibe_tags.is_empty() {
            let era_prefix = era.as_deref().map(|e| format!("{e} ")).unwrap_or_default();
            candidates.push(format!("{era_prefix}best {} playlist", vibe_tags[0]));
        } else if let Some(ref e) = era {
            candidates.push(format!("{e} essentials playlist"));
        }
    }

    let mut seen = HashSet::new();
    let mut out = Vec::new();
    for query in candidates {
        let key = query.to_ascii_lowercase();
        if seen.insert(key) {
            out.push(query);
            if out.len() >= max_queries {
                break;
            }
        }
    }
    out
}

fn select_round_robin_playlists(
    per_query: &[Vec<EditorialPlaylist>],
    config: CommunityDiscoveryConfig,
) -> Vec<EditorialPlaylist> {
    if config.max_playlists_to_fetch == 0 || per_query.is_empty() {
        return Vec::new();
    }

    let max_depth = per_query.iter().map(Vec::len).max().unwrap_or(0);
    let mut selected = Vec::with_capacity(config.max_playlists_to_fetch);
    let mut seen_ids = HashSet::new();

    for prefer_bounded in [true, false] {
        for rank in 0..max_depth {
            for list in per_query {
                if selected.len() >= config.max_playlists_to_fetch {
                    return selected;
                }
                let Some(pl) = list.get(rank) else {
                    continue;
                };
                let bounded = pl.item_count.is_none_or(|count| {
                    count >= config.min_playlist_tracks && count <= config.max_playlist_tracks
                });
                if prefer_bounded != bounded {
                    continue;
                }
                let ext_id = pl.source.external_id().to_owned();
                if seen_ids.insert(ext_id) {
                    selected.push(pl.clone());
                }
            }
        }
    }

    selected
}

/// Mines community playlists on YouTube Music and scores discovered tracks by
/// cross-playlist convergence and obscurity preference.
pub async fn discover_from_community_playlists(
    editorial: &dyn EditorialCatalogue,
    request: &CommunityDiscoveryRequest,
    config: CommunityDiscoveryConfig,
    context: &RequestContext,
) -> CommunityDiscoveryResult {
    let queries = build_community_queries(request, config.max_queries);
    if queries.is_empty() || config.max_playlists_to_fetch == 0 || config.max_results == 0 {
        return CommunityDiscoveryResult::default();
    }

    let scope = if request.obscurity_level <= 0.35 {
        PlaylistSearchScope::Featured
    } else {
        PlaylistSearchScope::Community
    };
    let mut queries_run = Vec::new();
    let mut per_query_playlists = Vec::new();
    for query in queries {
        let Ok(search) = PlaylistSearch::new(&query, config.playlists_per_query, scope) else {
            continue;
        };
        queries_run.push(query);
        if let Ok(found) = editorial.search_playlists(&search, context).await
            && !found.is_empty()
        {
            per_query_playlists.push(found);
        }
    }

    let chosen_playlists = select_round_robin_playlists(&per_query_playlists, config);
    if chosen_playlists.is_empty() {
        return CommunityDiscoveryResult {
            candidates: Vec::new(),
            queries_run,
            playlists_fetched: 0,
        };
    }

    let track_limit = PlaylistTrackLimit::new(config.tracks_per_playlist.clamp(1, 500))
        .expect("tracks_per_playlist clamped to 1..=500");

    struct TrackAcc {
        track: EditorialTrack,
        norm_artist: String,
        playlists: HashSet<usize>,
        rrf_score: f64,
    }

    let mut by_track: HashMap<(String, String), TrackAcc> = HashMap::new();
    let mut artist_playlists: HashMap<String, HashSet<usize>> = HashMap::new();
    let mut playlists_fetched = 0_usize;

    for (pl_idx, pl) in chosen_playlists.iter().enumerate() {
        let Ok(fetched) = editorial
            .fetch_playlist(&pl.source, track_limit, context)
            .await
        else {
            continue;
        };
        playlists_fetched += 1;
        let has_atv = fetched
            .tracks
            .iter()
            .any(|t| t.video_type == Some(VideoType::Atv));

        for (rank, track) in fetched.tracks.into_iter().enumerate() {
            if has_atv && track.video_type != Some(VideoType::Atv) {
                continue;
            }
            if request.exclusions.contains_track(&track) {
                continue;
            }
            let norm_title = normalize_title(track.candidate.title());
            let norm_artist = track
                .candidate
                .artists()
                .first()
                .map(|a| normalize_name(a.name()))
                .unwrap_or_default();
            if norm_title.is_empty() || norm_artist.is_empty() {
                continue;
            }

            artist_playlists
                .entry(norm_artist.clone())
                .or_default()
                .insert(pl_idx);

            let key = (norm_title, norm_artist.clone());
            let rrf_delta = 1.0 / (RRF_K + rank as f64);
            match by_track.get_mut(&key) {
                Some(acc) => {
                    if acc.playlists.insert(pl_idx) {
                        acc.rrf_score += rrf_delta;
                    }
                    if acc.track.video_type != Some(VideoType::Atv)
                        && track.video_type == Some(VideoType::Atv)
                    {
                        acc.track = track;
                    }
                }
                None => {
                    let mut playlists = HashSet::new();
                    playlists.insert(pl_idx);
                    by_track.insert(
                        key,
                        TrackAcc {
                            track,
                            norm_artist,
                            playlists,
                            rrf_score: rrf_delta,
                        },
                    );
                }
            }
        }
    }

    let obscurity = request.obscurity_level.clamp(0.0, 1.0);
    let mut ranked: Vec<(String, RankedCommunityCandidate)> = by_track
        .into_values()
        .map(|acc| {
            let playlist_hits = acc.playlists.len();
            let artist_playlist_hits = artist_playlists
                .get(&acc.norm_artist)
                .map_or(1, HashSet::len);
            let atv_bonus = if acc.track.video_type == Some(VideoType::Atv) {
                0.03
            } else {
                0.0
            };
            let base = acc.rrf_score
                + 0.25 * (playlist_hits.saturating_sub(1) as f64)
                + 0.15 * (artist_playlist_hits.saturating_sub(1) as f64)
                + atv_bonus;
            let known_artist = request.known_artists.contains(&acc.norm_artist);
            let multiplier = if known_artist {
                1.0 - 0.30 * obscurity
            } else {
                1.0 + 0.25 * obscurity
            };
            let score = base * multiplier;
            (
                acc.norm_artist,
                RankedCommunityCandidate {
                    track: acc.track,
                    playlist_hits,
                    artist_playlist_hits,
                    known_artist,
                    score,
                },
            )
        })
        .collect();

    ranked.sort_by(|a, b| {
        b.1.score
            .total_cmp(&a.1.score)
            .then_with(|| b.1.playlist_hits.cmp(&a.1.playlist_hits))
            .then_with(|| a.1.track.candidate.title().cmp(b.1.track.candidate.title()))
    });

    let mut artist_counts: HashMap<String, usize> = HashMap::new();
    let mut candidates = Vec::with_capacity(config.max_results.min(ranked.len()));
    for (norm_artist, item) in ranked {
        if candidates.len() >= config.max_results {
            break;
        }
        if config.max_per_artist > 0 {
            let count = artist_counts.entry(norm_artist).or_insert(0);
            if *count >= config.max_per_artist {
                continue;
            }
            *count += 1;
        }
        candidates.push(item);
    }

    CommunityDiscoveryResult {
        candidates,
        queries_run,
        playlists_fetched,
    }
}

#[cfg(test)]
mod tests {
    use std::sync::Mutex;

    use async_trait::async_trait;

    use super::*;
    use crate::library::{
        catalogue::{CatalogueCandidate, ProviderError},
        domain::{
            ArtistCredit, ProviderId, SourceIdentity, SourceScope, TrackMetadata,
            YOUTUBE_MUSIC_PROVIDER_ID,
        },
    };
    use crate::platform::request::RequestId;
    use crate::playlists::managed::editorial::{
        ChartCountry, Charts, EditorialPlaylist, EditorialPlaylistTracks, MoodParams, MoodSection,
        WatchRadioLimit,
    };

    fn ytm_source(id: &str) -> SourceIdentity {
        SourceIdentity::new(
            ProviderId::new(YOUTUBE_MUSIC_PROVIDER_ID.to_owned()).unwrap(),
            SourceScope::Global,
            id.to_owned(),
        )
        .unwrap()
    }

    fn editorial_playlist(id: &str, title: &str, count: Option<u32>) -> EditorialPlaylist {
        EditorialPlaylist {
            source: ytm_source(id),
            title: title.to_owned(),
            author: Some("Listener".to_owned()),
            item_count: count,
            artwork: None,
        }
    }

    fn editorial_track(
        id: &str,
        title: &str,
        artist: &str,
        video_type: Option<VideoType>,
    ) -> EditorialTrack {
        let candidate = CatalogueCandidate::new(
            ytm_source(id),
            TrackMetadata::new(
                title.to_owned(),
                vec![ArtistCredit::new(artist.to_owned(), None).unwrap()],
                Some(200_000),
            )
            .unwrap(),
        );
        EditorialTrack {
            candidate,
            video_type,
        }
    }

    fn ctx() -> RequestContext {
        RequestContext::new(RequestId::new("community-test".to_owned()).unwrap())
    }

    #[derive(Default)]
    struct MockCommunityEditorial {
        search_results: HashMap<String, Vec<EditorialPlaylist>>,
        playlists: HashMap<String, EditorialPlaylistTracks>,
        searched_scopes: Mutex<Vec<PlaylistSearchScope>>,
    }

    #[async_trait]
    impl EditorialCatalogue for MockCommunityEditorial {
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
            search: &PlaylistSearch,
            _context: &RequestContext,
        ) -> Result<Vec<EditorialPlaylist>, ProviderError> {
            self.searched_scopes.lock().unwrap().push(search.scope());
            Ok(self
                .search_results
                .get(search.query())
                .cloned()
                .unwrap_or_default())
        }

        async fn fetch_playlist(
            &self,
            source: &SourceIdentity,
            _limit: PlaylistTrackLimit,
            _context: &RequestContext,
        ) -> Result<EditorialPlaylistTracks, ProviderError> {
            self.playlists
                .get(source.external_id())
                .cloned()
                .ok_or(ProviderError::SourceNotFound)
        }

        async fn watch_radio(
            &self,
            _seed: &SourceIdentity,
            _limit: WatchRadioLimit,
            _context: &RequestContext,
        ) -> Result<Vec<EditorialTrack>, ProviderError> {
            unreachable!()
        }
    }

    #[test]
    fn build_community_queries_adapts_to_obscurity_level() {
        let underground = build_community_queries(
            &CommunityDiscoveryRequest {
                seed_artists: vec!["Radiohead".to_owned(), "Jeff Buckley".to_owned()],
                vibe_tags: vec!["bedroom indie".to_owned()],
                era: Some("90s".to_owned()),
                obscurity_level: 0.85,
                ..Default::default()
            },
            3,
        );
        assert_eq!(
            underground,
            vec![
                "underrated bedroom indie Radiohead",
                "if you like Radiohead Jeff Buckley",
                "90s bedroom indie indie deep cuts",
            ]
        );

        let balanced = build_community_queries(
            &CommunityDiscoveryRequest {
                seed_artists: vec!["Radiohead".to_owned(), "Jeff Buckley".to_owned()],
                vibe_tags: vec!["indie rock".to_owned()],
                era: Some("90s".to_owned()),
                obscurity_level: 0.65,
                ..Default::default()
            },
            3,
        );
        assert_eq!(
            balanced,
            vec![
                "Radiohead indie rock mix",
                "Radiohead Jeff Buckley playlist",
                "90s best indie rock playlist",
            ]
        );

        let low = build_community_queries(
            &CommunityDiscoveryRequest {
                seed_artists: vec!["Radiohead".to_owned()],
                vibe_tags: vec!["alt rock".to_owned()],
                era: Some("90s".to_owned()),
                obscurity_level: 0.30,
                ..Default::default()
            },
            3,
        );
        assert_eq!(
            low,
            vec![
                "Radiohead alt rock mix",
                "artists like Radiohead",
                "90s best alt rock playlist",
            ]
        );
    }

    #[tokio::test]
    async fn discovers_niche_tracks_via_convergence_obscurity_exclusions_and_artist_cap() {
        let mut editorial = MockCommunityEditorial::default();
        editorial.search_results.insert(
            "Radiohead indie rock mix".to_owned(),
            vec![
                editorial_playlist("pl_tiny", "Spam", Some(4)),
                editorial_playlist("pl_1", "Indie Rock Essentials", Some(42)),
            ],
        );
        editorial.search_results.insert(
            "Radiohead Jeff Buckley playlist".to_owned(),
            vec![editorial_playlist("pl_2", "90s Alt Favorites", Some(38))],
        );

        editorial.playlists.insert(
            "pl_1".to_owned(),
            EditorialPlaylistTracks {
                playlist: editorial_playlist("pl_1", "Indie Rock Essentials", Some(42)),
                tracks: vec![
                    editorial_track("v_known", "Creep", "Radiohead", Some(VideoType::Atv)),
                    editorial_track(
                        "v_omv",
                        "Amateur Upload",
                        "Random Bedroom Act",
                        Some(VideoType::Omv),
                    ),
                    editorial_track("v_none", "Podcast Rip", "Nobody", None),
                    editorial_track(
                        "v_excluded",
                        "Already Heard",
                        "Unknown Gem",
                        Some(VideoType::Atv),
                    ),
                    editorial_track("v_niche_1", "Deep Cut A", "Duster", Some(VideoType::Atv)),
                    editorial_track("v_niche_2", "Deep Cut B", "Duster", Some(VideoType::Atv)),
                    editorial_track("v_niche_3", "Deep Cut C", "Duster", Some(VideoType::Atv)),
                ],
            },
        );
        editorial.playlists.insert(
            "pl_2".to_owned(),
            EditorialPlaylistTracks {
                playlist: editorial_playlist("pl_2", "90s Alt Favorites", Some(38)),
                tracks: vec![
                    editorial_track("v_conv", "Deep Cut A", "Duster", Some(VideoType::Atv)),
                    editorial_track("v_single", "Soft Echo", "Low", Some(VideoType::Atv)),
                ],
            },
        );
        editorial.playlists.insert(
            "pl_tiny".to_owned(),
            EditorialPlaylistTracks {
                playlist: editorial_playlist("pl_tiny", "Spam", Some(4)),
                tracks: vec![editorial_track("v_spam", "Spam Track", "Spam", None)],
            },
        );

        let mut exclusions = RadioExclusions::default();
        exclusions.external_ids.insert("v_excluded".to_owned());

        let mut known_artists = HashSet::new();
        known_artists.insert(normalize_name("Radiohead"));

        let res = discover_from_community_playlists(
            &editorial,
            &CommunityDiscoveryRequest {
                seed_artists: vec!["Radiohead".to_owned(), "Jeff Buckley".to_owned()],
                vibe_tags: vec!["indie rock".to_owned()],
                era: None,
                obscurity_level: 0.65,
                known_artists: known_artists.clone(),
                exclusions: exclusions.clone(),
            },
            CommunityDiscoveryConfig {
                max_playlists_to_fetch: 2,
                max_per_artist: 2,
                ..Default::default()
            },
            &ctx(),
        )
        .await;

        assert_eq!(res.playlists_fetched, 2);
        assert!(
            editorial
                .searched_scopes
                .lock()
                .unwrap()
                .iter()
                .all(|s| *s == PlaylistSearchScope::Community)
        );
        assert!(
            !res.candidates
                .iter()
                .any(|c| c.track.candidate.source().external_id() == "v_excluded")
        );
        assert!(
            !res.candidates
                .iter()
                .any(|c| c.track.candidate.source().external_id() == "v_omv")
        );
        assert!(
            !res.candidates
                .iter()
                .any(|c| c.track.candidate.source().external_id() == "v_none")
        );
        assert!(
            !res.candidates
                .iter()
                .any(|c| c.track.candidate.source().external_id() == "v_spam")
        );

        // Converged track from Duster (2 playlists) should rank #1 ahead of known artist Radiohead.
        assert_eq!(res.candidates[0].track.candidate.title(), "Deep Cut A");
        assert_eq!(res.candidates[0].playlist_hits, 2);
        assert!(!res.candidates[0].known_artist);

        let radiohead_idx = res
            .candidates
            .iter()
            .position(|c| c.track.candidate.title() == "Creep")
            .unwrap();
        let low_idx = res
            .candidates
            .iter()
            .position(|c| c.track.candidate.title() == "Soft Echo")
            .unwrap();
        assert!(
            low_idx < radiohead_idx,
            "novel artist should outrank known artist when obscurity is elevated"
        );

        // Duster has 3 distinct titles across pl_1/pl_2, capped to max_per_artist = 2.
        let duster_count = res
            .candidates
            .iter()
            .filter(|c| c.track.candidate.artists()[0].name() == "Duster")
            .count();
        assert_eq!(duster_count, 2);

        // Low obscurity (<= 0.35) should search Featured playlists instead of Community.
        let featured_editorial = MockCommunityEditorial::default();
        let _ = discover_from_community_playlists(
            &featured_editorial,
            &CommunityDiscoveryRequest {
                seed_artists: vec!["Radiohead".to_owned()],
                vibe_tags: vec!["indie rock".to_owned()],
                era: None,
                obscurity_level: 0.30,
                known_artists,
                exclusions,
            },
            CommunityDiscoveryConfig::default(),
            &ctx(),
        )
        .await;
        let scopes = featured_editorial.searched_scopes.lock().unwrap();
        assert!(!scopes.is_empty());
        assert!(scopes.iter().all(|s| *s == PlaylistSearchScope::Featured));
    }
}
