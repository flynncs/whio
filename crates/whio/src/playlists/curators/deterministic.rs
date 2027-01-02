//! Deterministic & LLM-assisted personalized playlist curators.

use std::{
    collections::{HashMap, HashSet},
    sync::Arc,
};

use chrono::{DateTime, TimeDelta, Utc};
use serde_json::json;
use sqlx::PgPool;
use uuid::Uuid;

use crate::library::{
    catalogue::{
        CatalogueCandidate, CatalogueMaterializer, CatalogueProvider, CatalogueSearch, SearchLimit,
        SearchQuery,
    },
    domain::{
        LOCAL_PROVIDER_ID, PlaylistId, ProviderId, SourceIdentity, SourceScope, TrackId,
        YOUTUBE_MUSIC_PROVIDER_ID,
    },
};
use crate::llm::client::LlmChatClient;
use crate::platform::{
    clock::Clock,
    request::{RequestContext, RequestId},
};
use crate::playlists::{
    CommentPatch,
    community_discovery::{
        CommunityDiscoveryConfig, CommunityDiscoveryRequest, discover_from_community_playlists,
    },
    curator::{CuratedCandidateRef, CurationMetrics, CurationRequest},
    curators::llm::LlmPlaylistCurator,
    managed::{
        ManagedPlaylist, ManagedPlaylistKind, ManagedPlaylistService, RefreshError, RefreshOutcome,
        RefreshRunFinish, RefreshRunStatus, RefreshStrategy, SkipReason,
        control::{InPlaceRefreshUpdate, ManagedPlaylistControlService, apply_in_place_refresh},
        editorial::{EditorialCatalogue, VideoType},
        mix_spec::MixSpec,
        preferences::UserCurationPreferences,
        refresh::fetch_editorial_tracks,
        source_spec::EditorialSourceSpec,
        studio_match::{normalize_name, normalize_title},
    },
    quality_gates::{QualityCandidate, QualityGateConfig, QualityGateError, apply_quality_gates},
    radio::{RadioConfig, RadioExclusions, RadioSeed, expand_watch_radio},
    taste::{TasteCluster, TasteProfileService, UserTasteProfile},
    templates::{DaylistContext, daylist_slot_from_local, deterministic_daylist_copy},
    tools::{PlaylistToolBackend, PostgresPlaylistToolBackend},
};

const DEFAULT_PLAYLIST_TRACKS: usize = 35;
const MIN_PLAYLIST_TRACKS: usize = 5;
const DEFAULT_ON_REPEAT_WINDOW_DAYS: i64 = 30;
const DEFAULT_ANCHOR_COUNT: usize = 4;

pub fn is_personalized(kind: ManagedPlaylistKind) -> bool {
    matches!(
        kind,
        ManagedPlaylistKind::OnRepeat
            | ManagedPlaylistKind::DiscoverWeekly
            | ManagedPlaylistKind::Algotorial
            | ManagedPlaylistKind::DailyMix
            | ManagedPlaylistKind::Daylist
            | ManagedPlaylistKind::Prompt
    )
}

#[derive(Debug, Clone)]
pub enum CuratedSlot {
    Library(TrackId),
    Provider(Box<CatalogueCandidate>),
}

#[derive(Debug, Clone)]
pub struct OnRepeatCandidate {
    pub track_id: TrackId,
    pub title: String,
    pub primary_artist: String,
    pub score: f64,
    pub qualified_plays: u32,
    pub last_played_at: DateTime<Utc>,
    pub suppressed: bool,
    pub cooldown: bool,
}

#[derive(Debug, Clone)]
pub struct DiscoverCandidate {
    pub slot: CuratedSlot,
    pub track_id: Option<TrackId>,
    pub external_id: Option<String>,
    pub title: String,
    pub primary_artist: String,
    pub play_count: u32,
    pub starred: bool,
    pub score: f64,
}

#[derive(Debug, Clone)]
pub struct AlgotorialCandidate {
    pub slot: CuratedSlot,
    pub track_id: Option<TrackId>,
    pub external_id: Option<String>,
    pub title: String,
    pub primary_artist: String,
    pub genres: Vec<String>,
    pub owned: bool,
    pub familiar: bool,
    pub editorial_rank: Option<usize>,
}

#[derive(Debug, Clone)]
pub struct DailyMixCandidate {
    pub slot: CuratedSlot,
    pub track_id: Option<TrackId>,
    pub external_id: Option<String>,
    pub title: String,
    pub primary_artist: String,
    pub familiar: bool,
    pub score: f64,
}

impl DailyMixCandidate {
    fn from_library(
        id: Uuid,
        title: String,
        primary_artist: String,
        familiar: bool,
        score: f64,
    ) -> Self {
        let tid = TrackId::from_uuid(id);
        Self {
            slot: CuratedSlot::Library(tid.clone()),
            track_id: Some(tid),
            external_id: None,
            title,
            primary_artist,
            familiar,
            score,
        }
    }

    fn from_provider(cand: CatalogueCandidate, score: f64) -> Self {
        let (ext, title, artist) = candidate_meta(&cand);
        Self {
            slot: CuratedSlot::Provider(Box::new(cand)),
            track_id: None,
            external_id: Some(ext),
            title,
            primary_artist: artist,
            familiar: false,
            score,
        }
    }

    fn into_quality(self) -> QualityCandidate<Self> {
        QualityCandidate {
            track_id: self.track_id.clone(),
            external_id: self.external_id.clone(),
            title: self.title.clone(),
            primary_artist: self.primary_artist.clone(),
            familiar: self.familiar,
            pinned: false,
            payload: self,
        }
    }
}

fn candidate_meta(cand: &CatalogueCandidate) -> (String, String, String) {
    (
        cand.source().external_id().to_owned(),
        cand.title().to_owned(),
        cand.artists()
            .first()
            .map(|a| a.name().to_owned())
            .unwrap_or_default(),
    )
}

pub fn curate_on_repeat(
    candidates: Vec<OnRepeatCandidate>,
    config: &QualityGateConfig,
) -> Result<Vec<TrackId>, QualityGateError> {
    let mut eligible: Vec<_> = candidates
        .into_iter()
        .filter(|c| !c.suppressed && !c.cooldown && c.qualified_plays > 0)
        .collect();
    eligible.sort_by(|a, b| {
        b.score
            .total_cmp(&a.score)
            .then_with(|| b.qualified_plays.cmp(&a.qualified_plays))
            .then_with(|| b.last_played_at.cmp(&a.last_played_at))
            .then_with(|| a.track_id.as_uuid().cmp(b.track_id.as_uuid()))
    });
    let qc = eligible
        .into_iter()
        .map(|c| QualityCandidate {
            track_id: Some(c.track_id.clone()),
            payload: c.track_id,
            external_id: None,
            title: c.title,
            primary_artist: c.primary_artist,
            familiar: true,
            pinned: false,
        })
        .collect();
    Ok(apply_quality_gates(qc, config)?
        .items
        .into_iter()
        .map(|i| i.payload)
        .collect())
}

pub fn curate_discover_weekly(
    candidates: Vec<DiscoverCandidate>,
    excluded_track_ids: &HashSet<Uuid>,
    excluded_title_artists: &HashSet<(String, String)>,
    config: &QualityGateConfig,
) -> Result<Vec<DiscoverCandidate>, QualityGateError> {
    let mut eligible: Vec<_> = candidates
        .into_iter()
        .filter(|c| {
            if c.play_count > 0
                || c.starred
                || c.track_id
                    .as_ref()
                    .is_some_and(|id| excluded_track_ids.contains(id.as_uuid()))
            {
                return false;
            }
            let key = (normalize_title(&c.title), normalize_name(&c.primary_artist));
            key.0.is_empty() || key.1.is_empty() || !excluded_title_artists.contains(&key)
        })
        .collect();
    eligible.sort_by(|a, b| {
        b.score
            .total_cmp(&a.score)
            .then_with(|| a.external_id.cmp(&b.external_id))
            .then_with(|| {
                a.track_id
                    .as_ref()
                    .map(TrackId::as_uuid)
                    .cmp(&b.track_id.as_ref().map(TrackId::as_uuid))
            })
    });
    let mut strict_cfg = *config;
    strict_cfg.familiarity_ratio = Some((0.0, 0.0));
    let qc = eligible
        .into_iter()
        .map(|c| QualityCandidate {
            track_id: c.track_id.clone(),
            external_id: c.external_id.clone(),
            title: c.title.clone(),
            primary_artist: c.primary_artist.clone(),
            familiar: false,
            pinned: false,
            payload: c,
        })
        .collect();
    Ok(apply_quality_gates(qc, &strict_cfg)?
        .items
        .into_iter()
        .map(|i| i.payload)
        .collect())
}

pub fn curate_algotorial(
    editorial_pool: Vec<AlgotorialCandidate>,
    personal_pool: Vec<AlgotorialCandidate>,
    taste: Option<&UserTasteProfile>,
    anchor_count: usize,
    config: &QualityGateConfig,
) -> Result<Vec<AlgotorialCandidate>, QualityGateError> {
    let (mut excluded, mut track_scores, mut artist_scores, mut genre_scores) = (
        HashSet::<Uuid>::new(),
        HashMap::new(),
        HashMap::new(),
        HashMap::new(),
    );
    if let Some(p) = taste {
        excluded.extend(&p.cooldown_track_ids);
        excluded.extend(&p.suppressed_track_ids);
        for (w, win) in [(1.0, &p.short_term), (0.5, &p.long_term)] {
            for t in &win.top_tracks {
                *track_scores.entry(t.track_id).or_insert(0.0) += w * t.score;
            }
            for a in &win.top_artists {
                *artist_scores
                    .entry(normalize_name(&a.artist_name))
                    .or_insert(0.0) += w * a.score;
            }
            for g in &win.top_genres {
                *genre_scores.entry(normalize_name(&g.genre)).or_insert(0.0) += w * g.score;
            }
        }
    }
    let keep = |c: &AlgotorialCandidate| {
        !c.track_id
            .as_ref()
            .is_some_and(|id| excluded.contains(id.as_uuid()))
    };
    let to_qc = |c: AlgotorialCandidate, pinned: bool| QualityCandidate {
        track_id: c.track_id.clone(),
        external_id: c.external_id.clone(),
        title: c.title.clone(),
        primary_artist: c.primary_artist.clone(),
        familiar: c.familiar,
        pinned,
        payload: c,
    };
    let anchors_n = anchor_count.clamp(3, 5).min(editorial_pool.len());
    let mut ed = editorial_pool.into_iter().filter(keep);
    let mut all_qc: Vec<_> = (&mut ed).take(anchors_n).map(|c| to_qc(c, true)).collect();

    let mut remainder: Vec<(f64, AlgotorialCandidate)> = ed
        .chain(personal_pool.into_iter().filter(keep))
        .map(|c| {
            let score = c
                .track_id
                .as_ref()
                .and_then(|id| track_scores.get(id.as_uuid()).copied())
                .unwrap_or(0.0)
                + artist_scores
                    .get(&normalize_name(&c.primary_artist))
                    .copied()
                    .unwrap_or(0.0)
                + c.genres
                    .iter()
                    .filter_map(|g| genre_scores.get(&normalize_name(g)).copied())
                    .sum::<f64>()
                + if c.owned { 2.0 } else { 0.0 }
                + c.editorial_rank
                    .map(|r| 1.5 / (1.0 + (r as f64) * 0.15))
                    .unwrap_or(0.0);
            (score, c)
        })
        .collect();
    remainder.sort_by(|(sa, ca), (sb, cb)| {
        sb.total_cmp(sa)
            .then_with(|| cb.owned.cmp(&ca.owned))
            .then_with(|| ca.external_id.cmp(&cb.external_id))
            .then_with(|| {
                ca.track_id
                    .as_ref()
                    .map(TrackId::as_uuid)
                    .cmp(&cb.track_id.as_ref().map(TrackId::as_uuid))
            })
    });
    all_qc.extend(remainder.into_iter().map(|(_, c)| to_qc(c, false)));
    Ok(apply_quality_gates(all_qc, config)?
        .items
        .into_iter()
        .map(|i| i.payload)
        .collect())
}

pub fn curate_daily_mix(
    mut familiar_pool: Vec<DailyMixCandidate>,
    mut fresh_pool: Vec<DailyMixCandidate>,
    config: &QualityGateConfig,
) -> Result<Vec<DailyMixCandidate>, QualityGateError> {
    let sort_pool = |pool: &mut Vec<DailyMixCandidate>| {
        pool.sort_by(|a, b| {
            b.score
                .total_cmp(&a.score)
                .then_with(|| a.external_id.cmp(&b.external_id))
                .then_with(|| {
                    a.track_id
                        .as_ref()
                        .map(TrackId::as_uuid)
                        .cmp(&b.track_id.as_ref().map(TrackId::as_uuid))
                })
        });
    };
    sort_pool(&mut familiar_pool);
    sort_pool(&mut fresh_pool);

    let has_both = !familiar_pool.is_empty() && !fresh_pool.is_empty();
    let (mut fam, mut fresh, mut interleaved) = (
        familiar_pool.into_iter().peekable(),
        fresh_pool.into_iter().peekable(),
        Vec::new(),
    );
    while fam.peek().is_some() || fresh.peek().is_some() {
        interleaved.extend((&mut fam).take(7));
        interleaved.extend((&mut fresh).take(3));
    }
    let mut cfg = *config;
    cfg.familiarity_ratio = has_both.then(|| config.familiarity_ratio.unwrap_or((0.60, 0.80)));
    let qc = interleaved
        .into_iter()
        .map(DailyMixCandidate::into_quality)
        .collect();
    Ok(apply_quality_gates(qc, &cfg)?
        .items
        .into_iter()
        .map(|i| i.payload)
        .collect())
}

pub struct PersonalizedRefresher {
    pool: PgPool,
    playlists: Arc<ManagedPlaylistService>,
    taste: Arc<TasteProfileService>,
    editorial: Option<Arc<dyn EditorialCatalogue>>,
    songs: Option<Arc<dyn CatalogueProvider>>,
    materializer: Option<Arc<CatalogueMaterializer>>,
    llm: Option<Arc<dyn LlmChatClient>>,
    clock: Clock,
}

struct BuiltPlaylist {
    name: Option<String>,
    comment: CommentPatch,
    tracks: Vec<TrackId>,
    artwork_url: Option<String>,
    summary: serde_json::Value,
    status: RefreshRunStatus,
    strategy: RefreshStrategy,
    metrics: Option<CurationMetrics>,
}

impl BuiltPlaylist {
    fn deterministic(
        tracks: Vec<TrackId>,
        artwork_url: Option<String>,
        summary: serde_json::Value,
    ) -> Self {
        Self {
            name: None,
            comment: CommentPatch::Keep,
            tracks,
            artwork_url,
            summary,
            status: RefreshRunStatus::Succeeded,
            strategy: RefreshStrategy::AlgotorialDeterministic,
            metrics: None,
        }
    }
}

impl PersonalizedRefresher {
    pub fn new(
        pool: PgPool,
        playlists: Arc<ManagedPlaylistService>,
        taste: Arc<TasteProfileService>,
        clock: Clock,
    ) -> Self {
        Self {
            pool,
            playlists,
            taste,
            editorial: None,
            songs: None,
            materializer: None,
            llm: None,
            clock,
        }
    }

    pub fn with_editorial(
        mut self,
        editorial: Arc<dyn EditorialCatalogue>,
        materializer: Arc<CatalogueMaterializer>,
    ) -> Self {
        self.editorial = Some(editorial);
        self.materializer = Some(materializer);
        self
    }

    pub fn with_song_search(mut self, songs: Arc<dyn CatalogueProvider>) -> Self {
        self.songs = Some(songs);
        self
    }

    pub fn with_llm(mut self, llm: Arc<dyn LlmChatClient>) -> Self {
        self.llm = Some(llm);
        self
    }

    pub fn playlists(&self) -> &Arc<ManagedPlaylistService> {
        &self.playlists
    }

    async fn profile_required(&self, user_id: Uuid) -> Result<UserTasteProfile, RefreshError> {
        match self
            .taste
            .get_profile(user_id)
            .await
            .map_err(|e| RefreshError::Unavailable(e.to_string()))?
        {
            Some(p) => Ok(p),
            None => self
                .taste
                .recompute_for_user(user_id)
                .await
                .map_err(|e| RefreshError::Unavailable(e.to_string())),
        }
    }

    async fn profile_optional(&self, user_id: Uuid) -> Option<UserTasteProfile> {
        self.profile_required(user_id).await.ok()
    }

    async fn user_prefs(&self, user_id: Uuid) -> UserCurationPreferences {
        ManagedPlaylistControlService::new(self.pool.clone(), self.clock.clone())
            .get_curation_preferences(user_id)
            .await
            .unwrap_or_default()
    }

    pub async fn refresh(&self, playlist_id: &PlaylistId) -> Result<RefreshOutcome, RefreshError> {
        let playlist = self
            .playlists
            .find(playlist_id)
            .await?
            .ok_or(RefreshError::NotFound)?;
        if !playlist.enabled {
            return Ok(RefreshOutcome::Skipped(SkipReason::Disabled));
        }
        if !is_personalized(playlist.kind) {
            return Ok(RefreshOutcome::Skipped(SkipReason::NotPersonalized));
        }

        let initial_strategy = if playlist.kind == ManagedPlaylistKind::OnRepeat {
            RefreshStrategy::SqlStats
        } else if self.llm.is_some() {
            RefreshStrategy::LlmCurated
        } else {
            RefreshStrategy::AlgotorialDeterministic
        };

        let run_id = self
            .playlists
            .start_run_at(playlist_id, initial_strategy, self.clock.now())
            .await?;
        let context = RequestContext::new(RequestId::generate());

        let result = if playlist.kind == ManagedPlaylistKind::OnRepeat {
            self.build_on_repeat(&playlist)
                .await
                .map(|(tracks, art, summary)| BuiltPlaylist {
                    strategy: RefreshStrategy::SqlStats,
                    ..BuiltPlaylist::deterministic(tracks, art, summary)
                })
        } else if let Some(llm) = &self.llm {
            self.build_with_llm_and_fallback(&playlist, Arc::clone(llm), &context)
                .await
        } else {
            self.build_deterministic_for_kind(&playlist, &context).await
        };

        let applied = match result {
            Ok(built) => apply_in_place_refresh(
                &self.playlists,
                &playlist,
                InPlaceRefreshUpdate {
                    name: built.name,
                    comment: built.comment,
                    tracks: built.tracks,
                    artwork_url: built.artwork_url,
                },
                self.clock.now(),
            )
            .await
            .map(|n| {
                (
                    n,
                    built.summary,
                    built.status,
                    built.strategy,
                    built.metrics,
                )
            }),
            Err(err) => Err(err),
        };

        match applied {
            Ok((tracks_written, summary, status, strategy, metrics)) => {
                let (llm_model, llm_tokens_in, llm_tokens_out, tool_calls_count) = metrics
                    .map(|m| {
                        (
                            m.llm_model,
                            Some(m.llm_tokens_in),
                            Some(m.llm_tokens_out),
                            Some(m.tool_calls_count),
                        )
                    })
                    .unwrap_or((None, None, None, None));
                self.playlists
                    .finish_run(
                        run_id,
                        &RefreshRunFinish {
                            finished_at: self.clock.now(),
                            status,
                            strategy,
                            tracks_written: Some(tracks_written),
                            tracks_retained: None,
                            llm_model,
                            llm_tokens_in,
                            llm_tokens_out,
                            tool_calls_count,
                            summary_json: Some(summary),
                            error_message: None,
                        },
                    )
                    .await?;
                Ok(RefreshOutcome::Refreshed {
                    tracks: tracks_written,
                    status,
                })
            }
            Err(error) => {
                let message = error.to_string();
                self.playlists
                    .finish_run(
                        run_id,
                        &RefreshRunFinish {
                            finished_at: self.clock.now(),
                            status: RefreshRunStatus::Failed,
                            strategy: initial_strategy,
                            tracks_written: None,
                            tracks_retained: None,
                            llm_model: None,
                            llm_tokens_in: None,
                            llm_tokens_out: None,
                            tool_calls_count: None,
                            summary_json: None,
                            error_message: Some(message.clone()),
                        },
                    )
                    .await?;
                self.playlists
                    .record_refresh_error(playlist_id, Some(&message))
                    .await?;
                Err(error)
            }
        }
    }

    async fn build_deterministic_for_kind(
        &self,
        playlist: &ManagedPlaylist,
        context: &RequestContext,
    ) -> Result<BuiltPlaylist, RefreshError> {
        match playlist.kind {
            ManagedPlaylistKind::DiscoverWeekly => {
                let (t, a, s) = self.build_discover_weekly(playlist, context).await?;
                Ok(BuiltPlaylist::deterministic(t, a, s))
            }
            ManagedPlaylistKind::Algotorial => {
                let (t, a, s) = self.build_algotorial(playlist, context).await?;
                Ok(BuiltPlaylist::deterministic(t, a, s))
            }
            ManagedPlaylistKind::DailyMix => self.build_daily_mix(playlist, context).await,
            ManagedPlaylistKind::Daylist => self.build_daylist(playlist, context).await,
            ManagedPlaylistKind::Prompt => self.build_prompt(playlist, context).await,
            _ => Err(RefreshError::Failed(format!(
                "unsupported deterministic kind {}",
                playlist.kind.as_str()
            ))),
        }
    }

    async fn build_with_llm_and_fallback(
        &self,
        playlist: &ManagedPlaylist,
        llm: Arc<dyn LlmChatClient>,
        context: &RequestContext,
    ) -> Result<BuiltPlaylist, RefreshError> {
        let user_id = playlist.owner_id;
        let prefs = self.user_prefs(user_id).await;
        let target_tracks = spec_max_tracks_with_default(
            &playlist.source_spec,
            prefs.default_playlist_size as usize,
        );
        let min_tracks = spec_min_tracks(&playlist.source_spec, target_tracks);
        let profile = self.profile_optional(user_id).await;
        let parsed_mix = (playlist.kind == ManagedPlaylistKind::Prompt)
            .then(|| MixSpec::parse(&playlist.source_spec).ok())
            .flatten();
        let effective_obscurity = parsed_mix
            .as_ref()
            .and_then(|m| m.obscurity_level)
            .or_else(|| {
                playlist
                    .source_spec
                    .get("obscurity_level")
                    .and_then(|v| v.as_f64())
            })
            .unwrap_or(prefs.obscurity_level);
        let known_artists = known_artists_from_profile(profile.as_ref());
        let mut prompt = parsed_mix
            .as_ref()
            .and_then(|m| m.prompt.clone())
            .or_else(|| {
                playlist
                    .source_spec
                    .get("prompt")
                    .and_then(|v| v.as_str())
                    .map(str::to_owned)
            });

        let mut excluded_ids = HashSet::new();
        let mut initial_crate = Vec::new();
        let mut provider_lookup: HashMap<String, CatalogueCandidate> = HashMap::new();
        let mut artwork_url = None;
        let mut fallback_daylist_copy: Option<(String, String, DaylistContext)> = None;

        match playlist.kind {
            ManagedPlaylistKind::DiscoverWeekly => {
                if let Some(ref p) = profile
                    && let Ok((ex_ids, ex_ta)) = self.load_discover_exclusions(user_id, p).await
                {
                    excluded_ids = ex_ids;
                    if let Some(editorial) = &self.editorial {
                        let radio_ex = radio_exclusions_from(ex_ta);
                        let top_known = top_known_artists_from_profile(p, 15);
                        if let Ok(seeds) = self.load_radio_seeds(p).await
                            && !seeds.is_empty()
                        {
                            let exp = expand_watch_radio(
                                editorial.as_ref(),
                                self.songs.as_deref(),
                                &seeds,
                                &radio_ex,
                                RadioConfig::default(),
                                context,
                            )
                            .await;
                            for item in exp
                                .candidates
                                .into_iter()
                                .filter(|i| {
                                    effective_obscurity < 0.80
                                        || i.track
                                            .candidate
                                            .artists()
                                            .first()
                                            .map(|a| normalize_name(a.name()))
                                            .is_none_or(|n| !top_known.contains(&n))
                                })
                                .take(25)
                            {
                                push_provider_ref(
                                    item.track.candidate,
                                    false,
                                    &mut provider_lookup,
                                    &mut initial_crate,
                                );
                            }
                        }
                        let (seed_artists, vibe_tags) = profile_community_seeds(p);
                        if !seed_artists.is_empty() || !vibe_tags.is_empty() {
                            let comm = discover_from_community_playlists(
                                editorial.as_ref(),
                                &CommunityDiscoveryRequest {
                                    seed_artists,
                                    vibe_tags,
                                    era: None,
                                    obscurity_level: effective_obscurity,
                                    known_artists: known_artists.clone(),
                                    exclusions: radio_ex,
                                },
                                CommunityDiscoveryConfig::default(),
                                context,
                            )
                            .await;
                            for item in comm.candidates.into_iter().take(12) {
                                push_provider_ref(
                                    item.track.candidate,
                                    false,
                                    &mut provider_lookup,
                                    &mut initial_crate,
                                );
                            }
                        }
                    }
                    if let Ok(local) = self
                        .load_unplayed_library_candidates(p, &excluded_ids)
                        .await
                    {
                        for c in local.into_iter().take(15) {
                            initial_crate.push(CuratedCandidateRef {
                                handle: String::new(),
                                track_id: c.track_id,
                                external_id: c.external_id,
                                title: c.title,
                                primary_artist: c.primary_artist,
                                familiar: false,
                            });
                        }
                    }
                }
            }
            ManagedPlaylistKind::Algotorial => {
                if let Some(editorial) = self.editorial.as_deref()
                    && let Ok(spec) = clean_editorial_spec(&playlist.source_spec)
                    && let Ok(fetched) = fetch_editorial_tracks(editorial, &spec, context).await
                {
                    artwork_url = fetched
                        .playlist
                        .artwork
                        .map(|art| art.reference().to_owned());
                    for t in fetched.tracks.into_iter().take(25) {
                        push_provider_ref(
                            t.candidate,
                            false,
                            &mut provider_lookup,
                            &mut initial_crate,
                        );
                    }
                }
                if let Ok(personal) = self
                    .load_algotorial_personal_pool(playlist, profile.as_ref())
                    .await
                {
                    for c in personal.into_iter().take(25) {
                        initial_crate.push(CuratedCandidateRef {
                            handle: String::new(),
                            track_id: c.track_id,
                            external_id: c.external_id,
                            title: c.title,
                            primary_artist: c.primary_artist,
                            familiar: c.familiar,
                        });
                    }
                }
            }
            ManagedPlaylistKind::DailyMix => {
                if let Some(ref p) = profile
                    && let Ok(cluster) = self.resolve_cluster(user_id, p, playlist).await
                    && let Ok((fam, fresh)) = self
                        .load_daily_mix_pools(
                            user_id,
                            p,
                            &cluster,
                            effective_obscurity,
                            &known_artists,
                            context,
                        )
                        .await
                {
                    prompt.get_or_insert_with(|| format!(
                        "Curate Daily Mix for cluster `{}` (vibes: {}; artists: {}). Aim for ~40% familiar (`F`) and ~60% fresh discovery (`N`), blending newer tracks with older classics/deep cuts in this vibe. Actively search YouTube Music via tools for adjacent artists outside the user's library.",
                        cluster.name, cluster.vibe_tags.join(", "), cluster.artists.join(", ")
                    ));
                    push_mix_refs(
                        fam.into_iter().take(20).chain(fresh.into_iter().take(35)),
                        &mut provider_lookup,
                        &mut initial_crate,
                    );
                }
            }
            ManagedPlaylistKind::Daylist => {
                if let Some(ref p) = profile
                    && let Ok((ctx, vibes, artists, pool)) =
                        self.load_daylist_inputs(p, context).await
                {
                    let (fb_title, fb_comment) = deterministic_daylist_copy(&ctx, &vibes, &artists);
                    prompt.get_or_insert_with(|| format!(
                        "Curate a Daylist for {} {} (time bucket: `{}`, timezone: {}). Vibe tags: [{}]. Top artists: [{}]. Supply a plain 2-4 word `title` and a short 5-12 word Spotify-style `description` (artist list like 'Phoebe Bridgers, Jack Johnson and more.' or a brief plain vibe line — no poetic prose or em-dashes) in finalize_playlist.",
                        ctx.day_name, ctx.period_label, ctx.bucket.as_str(), ctx.timezone, vibes.join(", "), artists.join(", ")
                    ));
                    fallback_daylist_copy = Some((fb_title, fb_comment, ctx));
                    push_mix_refs(
                        pool.into_iter().take(55),
                        &mut provider_lookup,
                        &mut initial_crate,
                    );
                }
            }
            ManagedPlaylistKind::Prompt => {
                let prompt_text =
                    prompt_query_text(parsed_mix.as_ref(), prompt.as_deref(), &playlist.name);
                if let Some(editorial) = &self.editorial {
                    let (seed_artists, vibe_tags, era) =
                        prompt_community_seeds(parsed_mix.as_ref(), &prompt_text);
                    if !seed_artists.is_empty() || !vibe_tags.is_empty() || era.is_some() {
                        let comm = discover_from_community_playlists(
                            editorial.as_ref(),
                            &CommunityDiscoveryRequest {
                                seed_artists,
                                vibe_tags,
                                era,
                                obscurity_level: effective_obscurity,
                                known_artists: known_artists.clone(),
                                exclusions: RadioExclusions::default(),
                            },
                            CommunityDiscoveryConfig::default(),
                            context,
                        )
                        .await;
                        for item in comm.candidates.into_iter().take(20) {
                            push_provider_ref(
                                item.track.candidate,
                                false,
                                &mut provider_lookup,
                                &mut initial_crate,
                            );
                        }
                    }
                }
                if let Ok(pool) = self
                    .load_prompt_pool(user_id, &prompt_text, profile.as_ref(), context)
                    .await
                {
                    push_mix_refs(
                        pool.into_iter().take(35),
                        &mut provider_lookup,
                        &mut initial_crate,
                    );
                }
            }
            _ => {}
        }

        append_prompt_guidance(
            &mut prompt,
            parsed_mix.as_ref(),
            effective_obscurity,
            &prefs,
        );

        let mut curator = LlmPlaylistCurator::new(llm).with_backend(Arc::new(
            PostgresPlaylistToolBackend::new(self.pool.clone()),
        ));
        if let Some(editorial) = &self.editorial {
            curator = curator.with_editorial(Arc::clone(editorial));
        }
        if let Some(songs) = &self.songs {
            curator = curator.with_songs(Arc::clone(songs));
        }

        let request = CurationRequest {
            user_id,
            playlist_name: playlist.name.clone(),
            kind: playlist.kind,
            prompt,
            target_tracks,
            min_tracks,
            familiarity_ratio: effective_familiarity_ratio(
                playlist.kind,
                parsed_mix.as_ref(),
                &prefs,
            ),
            obscurity_level: effective_obscurity,
            taste_profile: profile,
            initial_crate,
        };

        let mut recorded_metrics = None;
        let recorded_fallback_reason;
        match curator.curate(&request).await {
            Ok(mut result) => {
                recorded_metrics = Some(result.metrics.clone());
                if result.metrics.degraded_to_fallback {
                    recorded_fallback_reason = result
                        .rationale
                        .get("reason")
                        .and_then(|v| v.as_str())
                        .map(str::to_owned);
                } else {
                    let slots: Vec<CuratedSlot> = result
                        .selected
                        .into_iter()
                        .filter_map(|item| {
                            if let Some(tid) = item.track_id {
                                (playlist.kind != ManagedPlaylistKind::DiscoverWeekly
                                    || !excluded_ids.contains(tid.as_uuid()))
                                .then_some(CuratedSlot::Library(tid))
                            } else {
                                result
                                    .provider_candidates
                                    .remove(&item.handle)
                                    .or_else(|| {
                                        item.external_id
                                            .as_deref()
                                            .and_then(|e| provider_lookup.get(e).cloned())
                                    })
                                    .map(|c| CuratedSlot::Provider(Box::new(c)))
                            }
                        })
                        .collect();
                    match self.materialize_slots(slots).await {
                        Ok(mut tracks) => {
                            if playlist.kind == ManagedPlaylistKind::DiscoverWeekly {
                                tracks.retain(|id| !excluded_ids.contains(id.as_uuid()));
                            }
                            if tracks.len() >= min_tracks {
                                let (name, comment) = llm_copy_for_kind(
                                    playlist.kind,
                                    &mut result.rationale,
                                    result.title,
                                    result.description,
                                    fallback_daylist_copy,
                                );
                                return Ok(BuiltPlaylist {
                                    name,
                                    comment,
                                    tracks,
                                    artwork_url,
                                    summary: result.rationale,
                                    status: RefreshRunStatus::Succeeded,
                                    strategy: RefreshStrategy::LlmCurated,
                                    metrics: Some(result.metrics),
                                });
                            }
                            recorded_fallback_reason = Some(format!(
                                "materialized only {} tracks (min {min_tracks})",
                                tracks.len()
                            ));
                        }
                        Err(err) => {
                            recorded_fallback_reason = Some(format!("materialize failed: {err}"))
                        }
                    }
                }
            }
            Err(err) => recorded_fallback_reason = Some(err.to_string()),
        }

        let mut built = self.build_deterministic_for_kind(playlist, context).await?;
        if let Some(obj) = built.summary.as_object_mut() {
            obj.insert("degraded_fallback".to_owned(), json!(true));
            if let Some(reason) = recorded_fallback_reason {
                obj.insert("fallback_reason".to_owned(), json!(reason));
            }
        }
        built.status = RefreshRunStatus::DegradedFallback;
        built.strategy = RefreshStrategy::AlgotorialDeterministic;
        built.metrics = recorded_metrics.map(|mut m| {
            m.degraded_to_fallback = true;
            m
        });
        Ok(built)
    }

    async fn resolve_cluster(
        &self,
        user_id: Uuid,
        profile: &UserTasteProfile,
        playlist: &ManagedPlaylist,
    ) -> Result<TasteCluster, RefreshError> {
        let mut clusters: Vec<TasteCluster> =
            serde_json::from_value(profile.clusters_json.clone()).unwrap_or_default();
        if clusters.is_empty() {
            let refreshed = self
                .taste
                .recompute_for_user(user_id)
                .await
                .map_err(|e| RefreshError::Unavailable(e.to_string()))?;
            clusters = serde_json::from_value(refreshed.clusters_json).unwrap_or_default();
        }
        if clusters.is_empty() {
            return Err(RefreshError::Failed(
                "no taste clusters available for daily mix".to_owned(),
            ));
        }
        if let Some(cid) = playlist
            .source_spec
            .get("cluster_id")
            .and_then(|v| v.as_str())
            && let Some(found) = clusters.iter().find(|c| c.id == cid)
        {
            return Ok(found.clone());
        }
        let idx = playlist
            .source_spec
            .get("cluster_index")
            .and_then(|v| v.as_u64())
            .and_then(|v| usize::try_from(v).ok())
            .or_else(|| {
                playlist
                    .template_key
                    .as_str()
                    .strip_prefix("personalized:daily-mix-")
                    .and_then(|n| n.parse::<usize>().ok())
                    .and_then(|n| n.checked_sub(1))
            })
            .unwrap_or(0);
        Ok(clusters
            .get(idx)
            .cloned()
            .unwrap_or_else(|| clusters.into_iter().next().expect("non-empty")))
    }

    async fn load_daily_mix_pools(
        &self,
        user_id: Uuid,
        profile: &UserTasteProfile,
        cluster: &TasteCluster,
        obscurity_level: f64,
        known_artists: &HashSet<String>,
        context: &RequestContext,
    ) -> Result<(Vec<DailyMixCandidate>, Vec<DailyMixCandidate>), RefreshError> {
        let excluded_vec: Vec<Uuid> = profile
            .cooldown_track_ids
            .iter()
            .chain(&profile.suppressed_track_ids)
            .copied()
            .collect();
        let artist_norms: Vec<String> = cluster
            .artists
            .iter()
            .map(|a| normalize_name(a))
            .filter(|a| !a.is_empty())
            .collect();
        let vibe_norms: Vec<String> = cluster
            .vibe_tags
            .iter()
            .map(|t| t.trim().to_lowercase())
            .filter(|t| !t.is_empty())
            .collect();

        #[derive(sqlx::FromRow)]
        struct MixTrackRow {
            id: Uuid,
            title: String,
            primary_artist: String,
            play_count: i32,
            starred: bool,
        }

        let rows = sqlx::query_as::<_, MixTrackRow>(
            "SELECT t.id, t.title, \
                    COALESCE((SELECT c.name FROM track_artist_credits c WHERE c.track_id = t.id ORDER BY c.position ASC LIMIT 1), '') AS primary_artist, \
                    COALESCE(ps.play_count, 0) AS play_count, (tf.track_id IS NOT NULL) AS starred \
             FROM tracks t \
             LEFT JOIN track_play_stats ps ON ps.user_id = $1 AND ps.track_id = t.id \
             LEFT JOIN track_favorites tf ON tf.user_id = $1 AND tf.track_id = t.id \
             WHERE NOT (t.id = ANY($2)) \
               AND (EXISTS (SELECT 1 FROM track_artist_credits c WHERE c.track_id = t.id AND lower(regexp_replace(c.name, '[^[:alnum:]]+', ' ', 'g')) = ANY($3)) \
                    OR EXISTS (SELECT 1 FROM track_genres g WHERE g.track_id = t.id AND g.name_normalized = ANY($4))) \
             ORDER BY COALESCE(ps.play_count, 0) DESC, (tf.track_id IS NOT NULL) DESC, t.created_at DESC, t.id ASC LIMIT 200",
        )
        .bind(user_id).bind(&excluded_vec).bind(&artist_norms).bind(&vibe_norms)
        .fetch_all(&self.pool).await.map_err(|e| RefreshError::Unavailable(e.to_string()))?;

        let (mut familiar_pool, mut fresh_pool, mut radio_ex) =
            (Vec::new(), Vec::new(), RadioExclusions::default());
        for r in rows {
            let fam = r.play_count > 0 || r.starred;
            radio_ex.insert_title_artist(&r.title, &r.primary_artist);
            let score = if fam {
                5.0 + f64::from(r.play_count) + if r.starred { 3.0 } else { 0.0 }
            } else {
                2.0
            };
            let cand = DailyMixCandidate::from_library(r.id, r.title, r.primary_artist, fam, score);
            if fam {
                familiar_pool.push(cand);
            } else {
                fresh_pool.push(cand);
            }
        }

        if let Some(editorial) = &self.editorial {
            let comm = discover_from_community_playlists(
                editorial.as_ref(),
                &CommunityDiscoveryRequest {
                    seed_artists: cluster.artists.iter().take(4).cloned().collect(),
                    vibe_tags: cluster.vibe_tags.iter().take(3).cloned().collect(),
                    era: None,
                    obscurity_level,
                    known_artists: known_artists.clone(),
                    exclusions: radio_ex.clone(),
                },
                CommunityDiscoveryConfig::default(),
                context,
            )
            .await;
            fresh_pool.extend(
                comm.candidates.into_iter().take(10).map(|i| {
                    DailyMixCandidate::from_provider(i.track.candidate, 2.5 + i.score * 5.0)
                }),
            );

            let mut seeds = self
                .load_radio_seeds_for_ids(&cluster.seed_track_ids)
                .await?;
            if seeds.is_empty()
                && let Some(songs) = &self.songs
                && let Ok(limit) = SearchLimit::new(2)
            {
                for artist in cluster.artists.iter().take(3) {
                    if let Ok(q) = SearchQuery::new(artist.clone())
                        && let Ok(cands) = songs
                            .search_tracks(&CatalogueSearch::new(q, limit), context)
                            .await
                    {
                        seeds.extend(cands.into_iter().map(|c| {
                            RadioSeed {
                                source: c.source().clone(),
                                title: c.title().to_owned(),
                                artist: c
                                    .artists()
                                    .first()
                                    .map(|a| a.name().to_owned())
                                    .unwrap_or_default(),
                                duration_ms: c.duration_ms(),
                                video_type: Some(VideoType::Atv),
                            }
                        }));
                    }
                }
            }
            if seeds.is_empty() {
                seeds = self.load_radio_seeds(profile).await?;
            }
            if !seeds.is_empty() {
                let exp = expand_watch_radio(
                    editorial.as_ref(),
                    self.songs.as_deref(),
                    &seeds,
                    &radio_ex,
                    RadioConfig::default(),
                    context,
                )
                .await;
                fresh_pool.extend(
                    exp.candidates.into_iter().map(|i| {
                        DailyMixCandidate::from_provider(i.track.candidate, 3.0 + i.score)
                    }),
                );
            }
        }
        fresh_pool.sort_by(|a, b| b.score.total_cmp(&a.score));
        Ok((familiar_pool, fresh_pool))
    }

    async fn load_radio_seeds_for_ids(
        &self,
        track_ids: &[Uuid],
    ) -> Result<Vec<RadioSeed>, RefreshError> {
        if track_ids.is_empty() {
            return Ok(Vec::new());
        }
        #[derive(sqlx::FromRow)]
        struct SeedRow {
            track_id: Uuid,
            title: String,
            duration_ms: Option<i64>,
            primary_artist: String,
            external_id: String,
        }
        let rows = sqlx::query_as::<_, SeedRow>(
            "SELECT t.id AS track_id, t.title, t.duration_ms, \
                    COALESCE((SELECT c.name FROM track_artist_credits c WHERE c.track_id = t.id ORDER BY c.position ASC LIMIT 1), '') AS primary_artist, \
                    ts.external_id \
             FROM tracks t JOIN track_sources ts ON ts.track_id = t.id \
             WHERE t.id = ANY($1) AND ts.provider_id = $2 AND ts.missing_at IS NULL",
        )
        .bind(track_ids).bind(YOUTUBE_MUSIC_PROVIDER_ID)
        .fetch_all(&self.pool).await.map_err(|e| RefreshError::Unavailable(e.to_string()))?;

        let by_id: HashMap<Uuid, SeedRow> = rows.into_iter().map(|r| (r.track_id, r)).collect();
        let pid = ProviderId::new(YOUTUBE_MUSIC_PROVIDER_ID.to_owned()).unwrap();
        Ok(track_ids
            .iter()
            .filter_map(|id| by_id.get(id))
            .filter_map(|r| {
                SourceIdentity::new(pid.clone(), SourceScope::Global, r.external_id.clone())
                    .ok()
                    .map(|source| RadioSeed {
                        source,
                        title: r.title.clone(),
                        artist: r.primary_artist.clone(),
                        duration_ms: r.duration_ms.and_then(|ms| u64::try_from(ms).ok()),
                        video_type: Some(VideoType::Atv),
                    })
            })
            .collect())
    }

    async fn load_radio_seeds(
        &self,
        profile: &UserTasteProfile,
    ) -> Result<Vec<RadioSeed>, RefreshError> {
        let ids: Vec<Uuid> = profile
            .short_term
            .top_tracks
            .iter()
            .chain(&profile.long_term.top_tracks)
            .map(|t| t.track_id)
            .take(15)
            .collect();
        self.load_radio_seeds_for_ids(&ids).await
    }

    async fn build_daily_mix(
        &self,
        playlist: &ManagedPlaylist,
        context: &RequestContext,
    ) -> Result<BuiltPlaylist, RefreshError> {
        let user_id = playlist.owner_id;
        let target_tracks = spec_max_tracks(&playlist.source_spec);
        let min_tracks = spec_min_tracks(&playlist.source_spec, target_tracks);
        let fam_min = playlist
            .source_spec
            .get("familiar_ratio_min")
            .and_then(|v| v.as_f64())
            .unwrap_or(0.35);
        let fam_max = playlist
            .source_spec
            .get("familiar_ratio_max")
            .and_then(|v| v.as_f64())
            .unwrap_or(0.50);
        let profile = self.profile_required(user_id).await?;
        let cluster = self.resolve_cluster(user_id, &profile, playlist).await?;
        let prefs = self.user_prefs(user_id).await;
        let known_artists = known_artists_from_profile(Some(&profile));
        let (fam, fresh) = self
            .load_daily_mix_pools(
                user_id,
                &profile,
                &cluster,
                prefs.obscurity_level,
                &known_artists,
                context,
            )
            .await?;
        let cfg = QualityGateConfig {
            target_tracks,
            min_tracks,
            max_per_artist: 2,
            no_back_to_back_artist: true,
            familiarity_ratio: Some((fam_min, fam_max)),
        };
        let curated =
            curate_daily_mix(fam, fresh, &cfg).map_err(|e| RefreshError::Failed(e.to_string()))?;
        let familiar_count = curated.iter().filter(|c| c.familiar).count();
        let fresh_count = curated.len().saturating_sub(familiar_count);
        let tracks = self
            .materialize_slots(curated.into_iter().map(|c| c.slot).collect())
            .await?;
        Ok(BuiltPlaylist::deterministic(
            tracks.clone(),
            None,
            json!({ "kind": "daily_mix", "cluster_id": cluster.id, "cluster_name": cluster.name, "familiar_count": familiar_count, "fresh_count": fresh_count, "tracks": tracks.len() }),
        ))
    }

    async fn resolve_daylist_context(
        &self,
        timezone: &str,
    ) -> Result<DaylistContext, RefreshError> {
        let (dow, hour, tz): (i32, i32, String) = sqlx::query_as(
            "SELECT EXTRACT(ISODOW FROM $1 AT TIME ZONE sub.tz)::INT, EXTRACT(HOUR FROM $1 AT TIME ZONE sub.tz)::INT, sub.tz \
             FROM (SELECT CASE WHEN EXISTS (SELECT 1 FROM pg_timezone_names WHERE name = $2) THEN $2 ELSE 'UTC' END AS tz) sub",
        )
        .bind(self.clock.now()).bind(timezone)
        .fetch_one(&self.pool).await.map_err(|e| RefreshError::Unavailable(e.to_string()))?;
        Ok(daylist_slot_from_local(
            u32::try_from(dow).unwrap_or(1),
            u32::try_from(hour).unwrap_or(0),
            tz,
        ))
    }

    async fn load_daylist_inputs(
        &self,
        profile: &UserTasteProfile,
        context: &RequestContext,
    ) -> Result<
        (
            DaylistContext,
            Vec<String>,
            Vec<String>,
            Vec<DailyMixCandidate>,
        ),
        RefreshError,
    > {
        let daylist_ctx = self
            .resolve_daylist_context(&profile.source_stats.timezone)
            .await?;
        let excluded: HashSet<Uuid> = profile
            .cooldown_track_ids
            .iter()
            .chain(&profile.suppressed_track_ids)
            .copied()
            .collect();
        let (mut seen_ids, mut pool, mut top_artists, mut artist_norms, mut radio_ex) = (
            HashSet::new(),
            Vec::new(),
            Vec::new(),
            HashSet::new(),
            RadioExclusions::default(),
        );

        if let Some(bucket) = profile.time_buckets.get(&daylist_ctx.bucket) {
            for a in &bucket.top_artists {
                let norm = normalize_name(&a.artist_name);
                if !norm.is_empty() && artist_norms.insert(norm) {
                    top_artists.push(a.artist_name.clone());
                }
            }
            for t in &bucket.top_tracks {
                if !excluded.contains(&t.track_id) && seen_ids.insert(t.track_id) {
                    radio_ex.insert_title_artist(&t.title, &t.primary_artist);
                    pool.push(DailyMixCandidate::from_library(
                        t.track_id,
                        t.title.clone(),
                        t.primary_artist.clone(),
                        true,
                        12.0 + t.score,
                    ));
                }
            }
        }
        for t in &profile.short_term.top_tracks {
            if !excluded.contains(&t.track_id) && seen_ids.insert(t.track_id) {
                if top_artists.len() < 4 {
                    let norm = normalize_name(&t.primary_artist);
                    if !norm.is_empty() && artist_norms.insert(norm) {
                        top_artists.push(t.primary_artist.clone());
                    }
                }
                radio_ex.insert_title_artist(&t.title, &t.primary_artist);
                pool.push(DailyMixCandidate::from_library(
                    t.track_id,
                    t.title.clone(),
                    t.primary_artist.clone(),
                    t.qualified_plays > 0 || t.starred,
                    6.0 + t.score,
                ));
            }
        }

        let clusters: Vec<TasteCluster> =
            serde_json::from_value(profile.clusters_json.clone()).unwrap_or_default();
        let mut vibe_tags: Vec<String> = Vec::new();
        for cluster in clusters.iter().filter(|c| {
            c.artists
                .iter()
                .any(|a| artist_norms.contains(&normalize_name(a)))
        }) {
            for tag in &cluster.vibe_tags {
                if !vibe_tags.iter().any(|t| t.eq_ignore_ascii_case(tag)) {
                    vibe_tags.push(tag.clone());
                }
            }
        }
        if vibe_tags.is_empty() {
            vibe_tags.extend(
                profile
                    .short_term
                    .top_genres
                    .iter()
                    .take(2)
                    .map(|g| g.genre.clone()),
            );
        }

        if let Some(editorial) = &self.editorial {
            let bucket_ids: Vec<Uuid> = pool
                .iter()
                .filter_map(|c| c.track_id.as_ref().map(|id| *id.as_uuid()))
                .take(10)
                .collect();
            let mut seeds = self.load_radio_seeds_for_ids(&bucket_ids).await?;
            if seeds.is_empty() {
                seeds = self.load_radio_seeds(profile).await?;
            }
            if !seeds.is_empty() {
                let exp = expand_watch_radio(
                    editorial.as_ref(),
                    self.songs.as_deref(),
                    &seeds,
                    &radio_ex,
                    RadioConfig::default(),
                    context,
                )
                .await;
                pool.extend(
                    exp.candidates.into_iter().map(|i| {
                        DailyMixCandidate::from_provider(i.track.candidate, 4.0 + i.score)
                    }),
                );
            }
        }
        if pool.len() < 10 {
            let mut full_ex = excluded;
            full_ex.extend(seen_ids);
            if let Ok(extra) = self
                .load_unplayed_library_candidates(profile, &full_ex)
                .await
            {
                pool.extend(extra.into_iter().take(20).map(|c| DailyMixCandidate {
                    slot: c.slot,
                    track_id: c.track_id,
                    external_id: c.external_id,
                    title: c.title,
                    primary_artist: c.primary_artist,
                    familiar: false,
                    score: 1.0 + c.score,
                }));
            }
        }
        Ok((daylist_ctx, vibe_tags, top_artists, pool))
    }

    async fn gate_and_materialize(
        &self,
        mut pool: Vec<DailyMixCandidate>,
        target_tracks: usize,
        min_tracks: usize,
    ) -> Result<Vec<TrackId>, RefreshError> {
        pool.sort_by(|a, b| b.score.total_cmp(&a.score));
        let cfg = QualityGateConfig {
            target_tracks,
            min_tracks,
            max_per_artist: 2,
            no_back_to_back_artist: true,
            familiarity_ratio: None,
        };
        let gated = apply_quality_gates(
            pool.into_iter()
                .map(DailyMixCandidate::into_quality)
                .collect(),
            &cfg,
        )
        .map_err(|e| RefreshError::Failed(e.to_string()))?;
        self.materialize_slots(gated.items.into_iter().map(|i| i.payload.slot).collect())
            .await
    }

    async fn build_daylist(
        &self,
        playlist: &ManagedPlaylist,
        context: &RequestContext,
    ) -> Result<BuiltPlaylist, RefreshError> {
        let target_tracks = spec_max_tracks(&playlist.source_spec);
        let min_tracks = spec_min_tracks(&playlist.source_spec, target_tracks);
        let profile = self.profile_required(playlist.owner_id).await?;
        let (ctx, vibes, artists, pool) = self.load_daylist_inputs(&profile, context).await?;
        let tracks = self
            .gate_and_materialize(pool, target_tracks, min_tracks)
            .await?;
        let (title, comment) = deterministic_daylist_copy(&ctx, &vibes, &artists);
        let summary = json!({ "kind": "daylist", "bucket": ctx.bucket.as_str(), "timezone": ctx.timezone, "title": title, "tracks": tracks.len() });
        Ok(BuiltPlaylist {
            name: Some(title),
            comment: CommentPatch::Set(Some(comment)),
            ..BuiltPlaylist::deterministic(tracks, None, summary)
        })
    }

    async fn load_prompt_pool(
        &self,
        user_id: Uuid,
        prompt: &str,
        profile: Option<&UserTasteProfile>,
        context: &RequestContext,
    ) -> Result<Vec<DailyMixCandidate>, RefreshError> {
        let backend = PostgresPlaylistToolBackend::new(self.pool.clone());
        let (mut pool, mut seen_ids) = (Vec::new(), HashSet::new());
        for term in prompt
            .split(|c: char| !c.is_alphanumeric())
            .map(str::trim)
            .filter(|w| w.len() >= 3)
            .take(5)
        {
            if let Ok(hits) = backend
                .search_local_library(user_id, Some(term), None, Some(term), 15)
                .await
            {
                for item in hits {
                    if seen_ids.insert(*item.track_id.as_uuid()) {
                        pool.push(DailyMixCandidate::from_library(
                            *item.track_id.as_uuid(),
                            item.title,
                            item.primary_artist,
                            item.familiar,
                            8.0 + if item.owned { 1.0 } else { 0.0 },
                        ));
                    }
                }
            }
        }
        if let Some(songs) = &self.songs
            && let Ok(q) = SearchQuery::new(prompt.to_owned())
            && let Ok(lim) = SearchLimit::new(20)
            && let Ok(cands) = songs
                .search_tracks(&CatalogueSearch::new(q, lim), context)
                .await
        {
            pool.extend(
                cands
                    .into_iter()
                    .map(|c| DailyMixCandidate::from_provider(c, 6.0)),
            );
        }
        if let Some(p) = profile {
            for t in p
                .short_term
                .top_tracks
                .iter()
                .chain(&p.long_term.top_tracks)
            {
                if seen_ids.insert(t.track_id) {
                    pool.push(DailyMixCandidate::from_library(
                        t.track_id,
                        t.title.clone(),
                        t.primary_artist.clone(),
                        t.qualified_plays > 0 || t.starred,
                        2.0 + t.score * 0.1,
                    ));
                }
            }
        }
        if pool.len() < 10
            && let Ok(extra) = backend
                .search_local_library(user_id, None, None, None, 35)
                .await
        {
            for item in extra {
                if seen_ids.insert(*item.track_id.as_uuid()) {
                    pool.push(DailyMixCandidate::from_library(
                        *item.track_id.as_uuid(),
                        item.title,
                        item.primary_artist,
                        item.familiar,
                        1.0,
                    ));
                }
            }
        }
        Ok(pool)
    }

    async fn build_prompt(
        &self,
        playlist: &ManagedPlaylist,
        context: &RequestContext,
    ) -> Result<BuiltPlaylist, RefreshError> {
        let target_tracks = spec_max_tracks(&playlist.source_spec);
        let min_tracks = spec_min_tracks(&playlist.source_spec, target_tracks);
        let prompt = playlist
            .source_spec
            .get("prompt")
            .and_then(|v| v.as_str())
            .unwrap_or(&playlist.name);
        let profile = self.profile_optional(playlist.owner_id).await;
        let pool = self
            .load_prompt_pool(playlist.owner_id, prompt, profile.as_ref(), context)
            .await?;
        let tracks = self
            .gate_and_materialize(pool, target_tracks, min_tracks)
            .await?;
        Ok(BuiltPlaylist::deterministic(
            tracks.clone(),
            None,
            json!({ "kind": "prompt", "prompt": prompt, "tracks": tracks.len() }),
        ))
    }

    async fn build_on_repeat(
        &self,
        playlist: &ManagedPlaylist,
    ) -> Result<(Vec<TrackId>, Option<String>, serde_json::Value), RefreshError> {
        let now = self.clock.now();
        let window_days = playlist
            .source_spec
            .get("window_days")
            .and_then(|v| v.as_i64())
            .filter(|d| *d > 0 && *d <= 180)
            .unwrap_or(DEFAULT_ON_REPEAT_WINDOW_DAYS);
        let target_tracks = spec_max_tracks(&playlist.source_spec);
        let min_tracks = spec_min_tracks(&playlist.source_spec, target_tracks);

        #[derive(sqlx::FromRow)]
        struct OnRepeatRow {
            track_id: Uuid,
            title: String,
            primary_artist: String,
            score: f64,
            qualified_plays: i64,
            last_played_at: DateTime<Utc>,
            suppressed: bool,
            cooldown: bool,
        }

        let rows = sqlx::query_as::<_, OnRepeatRow>(
            "SELECT l.track_id, t.title, \
                    COALESCE((SELECT c.name FROM track_artist_credits c WHERE c.track_id = t.id ORDER BY c.position ASC LIMIT 1), '') AS primary_artist, \
                    SUM(CASE WHEN l.listen_at >= $3 THEN 2.0 ELSE 1.0 END)::DOUBLE PRECISION AS score, \
                    COUNT(*)::BIGINT AS qualified_plays, MAX(l.listen_at) AS last_played_at, \
                    COALESCE(r.rating <= 2, FALSE) AS suppressed, COALESCE(l.track_id = ANY(utp.cooldown_track_ids), FALSE) AS cooldown \
             FROM listens l JOIN tracks t ON t.id = l.track_id \
             LEFT JOIN track_ratings r ON r.user_id = l.user_id AND r.track_id = l.track_id \
             LEFT JOIN user_taste_profiles utp ON utp.user_id = l.user_id \
             WHERE l.user_id = $1 AND l.listen_at >= $2 AND l.listen_at <= $4 AND COALESCE(l.qualified, TRUE) = TRUE \
             GROUP BY l.track_id, t.title, t.id, r.rating, utp.cooldown_track_ids \
             ORDER BY score DESC, qualified_plays DESC, last_played_at DESC, l.track_id ASC LIMIT 250",
        )
        .bind(playlist.owner_id).bind(now - TimeDelta::days(window_days)).bind(now - TimeDelta::days(14)).bind(now)
        .fetch_all(&self.pool).await.map_err(|e| RefreshError::Unavailable(e.to_string()))?;

        let candidates = rows
            .into_iter()
            .map(|r| OnRepeatCandidate {
                track_id: TrackId::from_uuid(r.track_id),
                title: r.title,
                primary_artist: r.primary_artist,
                score: r.score,
                qualified_plays: u32::try_from(r.qualified_plays).unwrap_or(u32::MAX),
                last_played_at: r.last_played_at,
                suppressed: r.suppressed,
                cooldown: r.cooldown,
            })
            .collect();
        let cfg = QualityGateConfig {
            target_tracks,
            min_tracks,
            max_per_artist: 2,
            no_back_to_back_artist: true,
            familiarity_ratio: None,
        };
        let tracks =
            curate_on_repeat(candidates, &cfg).map_err(|e| RefreshError::Failed(e.to_string()))?;
        Ok((
            tracks.clone(),
            None,
            json!({ "kind": "on_repeat", "window_days": window_days, "tracks": tracks.len() }),
        ))
    }

    async fn build_discover_weekly(
        &self,
        playlist: &ManagedPlaylist,
        context: &RequestContext,
    ) -> Result<(Vec<TrackId>, Option<String>, serde_json::Value), RefreshError> {
        let user_id = playlist.owner_id;
        let target_tracks = spec_max_tracks(&playlist.source_spec);
        let min_tracks = spec_min_tracks(&playlist.source_spec, target_tracks);
        let profile = self.profile_required(user_id).await?;
        let (excluded_ids, excluded_ta) = self.load_discover_exclusions(user_id, &profile).await?;
        let mut candidates = Vec::new();
        let mut radio_seeds_used = 0usize;

        if let Some(editorial) = &self.editorial {
            let prefs = self.user_prefs(user_id).await;
            let radio_ex = radio_exclusions_from(excluded_ta.clone());
            let (seed_artists, vibe_tags) = profile_community_seeds(&profile);
            if !seed_artists.is_empty() || !vibe_tags.is_empty() {
                let comm = discover_from_community_playlists(
                    editorial.as_ref(),
                    &CommunityDiscoveryRequest {
                        seed_artists,
                        vibe_tags,
                        era: None,
                        obscurity_level: prefs.obscurity_level,
                        known_artists: known_artists_from_profile(Some(&profile)),
                        exclusions: radio_ex.clone(),
                    },
                    CommunityDiscoveryConfig::default(),
                    context,
                )
                .await;
                candidates.extend(
                    comm.candidates
                        .into_iter()
                        .take(15)
                        .map(|i| discover_from_provider(i.track.candidate, 3.0 + i.score * 5.0)),
                );
            }
            let seeds = self.load_radio_seeds(&profile).await?;
            if !seeds.is_empty() {
                let exp = expand_watch_radio(
                    editorial.as_ref(),
                    self.songs.as_deref(),
                    &seeds,
                    &radio_ex,
                    RadioConfig::default(),
                    context,
                )
                .await;
                radio_seeds_used = exp.seeds_succeeded;
                candidates.extend(
                    exp.candidates
                        .into_iter()
                        .map(|i| discover_from_provider(i.track.candidate, 10.0 + i.score)),
                );
            }
        }
        candidates.extend(
            self.load_unplayed_library_candidates(&profile, &excluded_ids)
                .await?,
        );

        let cfg = QualityGateConfig {
            target_tracks,
            min_tracks,
            max_per_artist: 2,
            no_back_to_back_artist: true,
            familiarity_ratio: Some((0.0, 0.0)),
        };
        let curated = curate_discover_weekly(candidates, &excluded_ids, &excluded_ta, &cfg)
            .map_err(|e| RefreshError::Failed(e.to_string()))?;
        let tracks: Vec<TrackId> = self
            .materialize_slots(curated.into_iter().map(|c| c.slot).collect())
            .await?
            .into_iter()
            .filter(|id| !excluded_ids.contains(id.as_uuid()))
            .collect();
        if tracks.len() < min_tracks {
            return Err(RefreshError::Failed(format!(
                "only {} unplayed tracks remained after materialization (minimum {min_tracks})",
                tracks.len()
            )));
        }
        Ok((
            tracks.clone(),
            None,
            json!({ "kind": "discover_weekly", "radio_seeds_succeeded": radio_seeds_used, "tracks": tracks.len() }),
        ))
    }

    async fn build_algotorial(
        &self,
        playlist: &ManagedPlaylist,
        context: &RequestContext,
    ) -> Result<(Vec<TrackId>, Option<String>, serde_json::Value), RefreshError> {
        let editorial = self.editorial.as_deref().ok_or_else(|| {
            RefreshError::Failed("algotorial refresh requires the YTM editorial client".to_owned())
        })?;
        let anchor_count = playlist
            .source_spec
            .get("anchor_count")
            .and_then(|v| v.as_u64())
            .and_then(|v| usize::try_from(v).ok())
            .unwrap_or(DEFAULT_ANCHOR_COUNT);
        let spec = clean_editorial_spec(&playlist.source_spec)
            .map_err(|e| RefreshError::Failed(e.to_string()))?;
        let fetched = fetch_editorial_tracks(editorial, &spec, context).await?;
        let artwork_url = fetched.playlist.artwork.map(|a| a.reference().to_owned());
        let profile = self.profile_optional(playlist.owner_id).await;

        let editorial_pool: Vec<AlgotorialCandidate> = fetched
            .tracks
            .into_iter()
            .enumerate()
            .map(|(rank, t)| {
                let (ext, title, artist) = candidate_meta(&t.candidate);
                AlgotorialCandidate {
                    slot: CuratedSlot::Provider(Box::new(t.candidate)),
                    track_id: None,
                    external_id: Some(ext),
                    title,
                    primary_artist: artist,
                    genres: Vec::new(),
                    owned: false,
                    familiar: false,
                    editorial_rank: Some(rank),
                }
            })
            .collect();
        let personal_pool = self
            .load_algotorial_personal_pool(playlist, profile.as_ref())
            .await?;
        let target_tracks = usize::from(spec.max_tracks);
        let cfg = QualityGateConfig {
            target_tracks,
            min_tracks: spec_min_tracks(&playlist.source_spec, target_tracks),
            max_per_artist: 2,
            no_back_to_back_artist: true,
            familiarity_ratio: None,
        };
        let curated = curate_algotorial(
            editorial_pool,
            personal_pool,
            profile.as_ref(),
            anchor_count,
            &cfg,
        )
        .map_err(|e| RefreshError::Failed(e.to_string()))?;
        let tracks = self
            .materialize_slots(curated.into_iter().map(|c| c.slot).collect())
            .await?;
        Ok((
            tracks.clone(),
            artwork_url,
            json!({ "kind": "algotorial", "anchor_count": anchor_count, "tracks": tracks.len() }),
        ))
    }

    async fn materialize_slots(
        &self,
        slots: Vec<CuratedSlot>,
    ) -> Result<Vec<TrackId>, RefreshError> {
        let candidates: Vec<CatalogueCandidate> = slots
            .iter()
            .filter_map(|s| match s {
                CuratedSlot::Provider(c) => Some(c.as_ref().clone()),
                _ => None,
            })
            .collect();
        let mut materialized = if candidates.is_empty() {
            Vec::new().into_iter()
        } else {
            let mat = self.materializer.as_deref().ok_or_else(|| {
                RefreshError::Failed("provider track materializer is not configured".to_owned())
            })?;
            mat.materialize(candidates)
                .await
                .map_err(|e| RefreshError::Unavailable(e.to_string()))?
                .into_iter()
        };
        let (mut seen, mut tracks) = (HashSet::new(), Vec::with_capacity(slots.len()));
        for slot in slots {
            let id = match slot {
                CuratedSlot::Library(id) => id,
                CuratedSlot::Provider(_) => materialized.next().ok_or_else(|| {
                    RefreshError::Unavailable("materialization lost a track".to_owned())
                })?,
            };
            if seen.insert(id.clone()) {
                tracks.push(id);
            }
        }
        Ok(tracks)
    }

    async fn load_discover_exclusions(
        &self,
        user_id: Uuid,
        profile: &UserTasteProfile,
    ) -> Result<(HashSet<Uuid>, HashSet<(String, String)>), RefreshError> {
        let mut excluded: HashSet<Uuid> = profile
            .cooldown_track_ids
            .iter()
            .chain(&profile.suppressed_track_ids)
            .copied()
            .collect();
        let rows: Vec<Uuid> = sqlx::query_scalar(
            "SELECT track_id FROM track_play_stats WHERE user_id = $1 AND play_count > 0 \
             UNION SELECT track_id FROM listens WHERE user_id = $1 AND COALESCE(qualified, TRUE) = TRUE \
             UNION SELECT track_id FROM track_favorites WHERE user_id = $1 \
             UNION SELECT track_id FROM track_ratings WHERE user_id = $1 AND rating <= 2",
        )
        .bind(user_id).fetch_all(&self.pool).await.map_err(|e| RefreshError::Unavailable(e.to_string()))?;
        excluded.extend(rows);

        let mut excluded_ta = HashSet::new();
        if !excluded.is_empty() {
            let ids: Vec<Uuid> = excluded.iter().copied().collect();
            let ta_rows: Vec<(String, String)> = sqlx::query_as(
                "SELECT t.title, COALESCE((SELECT c.name FROM track_artist_credits c WHERE c.track_id = t.id ORDER BY c.position ASC LIMIT 1), '') \
                 FROM tracks t WHERE t.id = ANY($1)",
            )
            .bind(&ids).fetch_all(&self.pool).await.map_err(|e| RefreshError::Unavailable(e.to_string()))?;
            for (title, artist) in ta_rows {
                let (nt, na) = (normalize_title(&title), normalize_name(&artist));
                if !nt.is_empty() && !na.is_empty() {
                    excluded_ta.insert((nt, na));
                }
            }
        }
        Ok((excluded, excluded_ta))
    }

    async fn load_unplayed_library_candidates(
        &self,
        profile: &UserTasteProfile,
        excluded_ids: &HashSet<Uuid>,
    ) -> Result<Vec<DiscoverCandidate>, RefreshError> {
        let artist_boosts: HashMap<String, f64> = profile
            .short_term
            .top_artists
            .iter()
            .chain(&profile.long_term.top_artists)
            .map(|a| (normalize_name(&a.artist_name), a.score))
            .collect();
        let excluded_vec: Vec<Uuid> = excluded_ids.iter().copied().collect();
        let rows: Vec<(Uuid, String, String, bool)> = sqlx::query_as(
            "SELECT t.id, t.title, \
                    COALESCE((SELECT c.name FROM track_artist_credits c WHERE c.track_id = t.id ORDER BY c.position ASC LIMIT 1), ''), \
                    EXISTS (SELECT 1 FROM track_sources s WHERE s.track_id = t.id AND s.provider_id = $2 AND s.missing_at IS NULL) AS owned \
             FROM tracks t WHERE NOT (t.id = ANY($1)) ORDER BY owned DESC, t.created_at DESC, t.id ASC LIMIT 200",
        )
        .bind(&excluded_vec).bind(LOCAL_PROVIDER_ID)
        .fetch_all(&self.pool).await.map_err(|e| RefreshError::Unavailable(e.to_string()))?;

        Ok(rows
            .into_iter()
            .map(|(id, title, primary_artist, owned)| {
                let score = artist_boosts
                    .get(&normalize_name(&primary_artist))
                    .copied()
                    .unwrap_or(0.0)
                    + if owned { 1.0 } else { 0.0 };
                let tid = TrackId::from_uuid(id);
                DiscoverCandidate {
                    slot: CuratedSlot::Library(tid.clone()),
                    track_id: Some(tid),
                    external_id: None,
                    title,
                    primary_artist,
                    play_count: 0,
                    starred: false,
                    score,
                }
            })
            .collect())
    }

    async fn load_algotorial_personal_pool(
        &self,
        playlist: &ManagedPlaylist,
        profile: Option<&UserTasteProfile>,
    ) -> Result<Vec<AlgotorialCandidate>, RefreshError> {
        let mut artist_names = Vec::new();
        if let Some(p) = profile {
            for a in p
                .short_term
                .top_artists
                .iter()
                .chain(&p.long_term.top_artists)
                .take(25)
            {
                let norm = normalize_name(&a.artist_name);
                if !norm.is_empty() && !artist_names.contains(&norm) {
                    artist_names.push(norm);
                }
            }
        }
        let tags: Vec<String> = playlist
            .tags
            .as_slice()
            .iter()
            .map(|t| t.trim().to_lowercase())
            .filter(|t| !t.is_empty())
            .collect();
        if artist_names.is_empty() && tags.is_empty() {
            return Ok(Vec::new());
        }

        #[derive(sqlx::FromRow)]
        struct PersonalRow {
            id: Uuid,
            title: String,
            primary_artist: String,
            genres: Vec<String>,
            owned: bool,
            familiar: bool,
        }

        let rows = sqlx::query_as::<_, PersonalRow>(
            "SELECT t.id, t.title, \
                    COALESCE((SELECT c.name FROM track_artist_credits c WHERE c.track_id = t.id ORDER BY c.position ASC LIMIT 1), '') AS primary_artist, \
                    ARRAY(SELECT g.name FROM track_genres g WHERE g.track_id = t.id ORDER BY g.position ASC) AS genres, \
                    EXISTS (SELECT 1 FROM track_sources s WHERE s.track_id = t.id AND s.provider_id = $4 AND s.missing_at IS NULL) AS owned, \
                    (EXISTS (SELECT 1 FROM track_play_stats ps WHERE ps.user_id = $1 AND ps.track_id = t.id AND ps.play_count > 0) \
                     OR EXISTS (SELECT 1 FROM track_favorites tf WHERE tf.user_id = $1 AND tf.track_id = t.id)) AS familiar \
             FROM tracks t \
             WHERE EXISTS (SELECT 1 FROM track_artist_credits c WHERE c.track_id = t.id AND lower(regexp_replace(c.name, '[^[:alnum:]]+', ' ', 'g')) = ANY($2)) \
                OR EXISTS (SELECT 1 FROM track_genres g WHERE g.track_id = t.id AND g.name_normalized = ANY($3)) \
             ORDER BY owned DESC, t.created_at DESC, t.id ASC LIMIT 100",
        )
        .bind(playlist.owner_id).bind(&artist_names).bind(&tags).bind(LOCAL_PROVIDER_ID)
        .fetch_all(&self.pool).await.map_err(|e| RefreshError::Unavailable(e.to_string()))?;

        Ok(rows
            .into_iter()
            .map(|r| {
                let tid = TrackId::from_uuid(r.id);
                AlgotorialCandidate {
                    slot: CuratedSlot::Library(tid.clone()),
                    track_id: Some(tid),
                    external_id: None,
                    title: r.title,
                    primary_artist: r.primary_artist,
                    genres: r.genres,
                    owned: r.owned,
                    familiar: r.familiar,
                    editorial_rank: None,
                }
            })
            .collect())
    }
}

fn clean_editorial_spec(
    spec: &serde_json::Value,
) -> Result<EditorialSourceSpec, crate::playlists::managed::source_spec::SourceSpecError> {
    let mut clean = spec.clone();
    if let Some(obj) = clean.as_object_mut() {
        for key in ["anchor_count", "min_tracks", "prompt"] {
            obj.remove(key);
        }
    }
    EditorialSourceSpec::parse(&clean)
}

fn radio_exclusions_from(ta: HashSet<(String, String)>) -> RadioExclusions {
    let mut ex = RadioExclusions::default();
    ex.normalized_title_artists.extend(ta);
    ex
}

fn discover_from_provider(cand: CatalogueCandidate, score: f64) -> DiscoverCandidate {
    let (ext, title, artist) = candidate_meta(&cand);
    DiscoverCandidate {
        slot: CuratedSlot::Provider(Box::new(cand)),
        track_id: None,
        external_id: Some(ext),
        title,
        primary_artist: artist,
        play_count: 0,
        starred: false,
        score,
    }
}

fn push_provider_ref(
    cand: CatalogueCandidate,
    familiar: bool,
    lookup: &mut HashMap<String, CatalogueCandidate>,
    out: &mut Vec<CuratedCandidateRef>,
) {
    let (ext, title, primary_artist) = candidate_meta(&cand);
    lookup.insert(ext.clone(), cand);
    out.push(CuratedCandidateRef {
        handle: String::new(),
        track_id: None,
        external_id: Some(ext),
        title,
        primary_artist,
        familiar,
    });
}

fn push_mix_refs(
    cands: impl IntoIterator<Item = DailyMixCandidate>,
    lookup: &mut HashMap<String, CatalogueCandidate>,
    out: &mut Vec<CuratedCandidateRef>,
) {
    for c in cands {
        if let CuratedSlot::Provider(cand) = &c.slot
            && let Some(ext) = &c.external_id
        {
            lookup.insert(ext.clone(), cand.as_ref().clone());
        }
        out.push(CuratedCandidateRef {
            handle: String::new(),
            track_id: c.track_id,
            external_id: c.external_id,
            title: c.title,
            primary_artist: c.primary_artist,
            familiar: c.familiar,
        });
    }
}

fn prompt_query_text(mix: Option<&MixSpec>, prompt: Option<&str>, fallback_name: &str) -> String {
    if let Some(mix) = mix {
        let mut parts = Vec::new();
        if !mix.seed_artists.is_empty() {
            parts.push(mix.seed_artists.join(" "));
        }
        if !mix.vibe_tags.is_empty() {
            parts.push(mix.vibe_tags.join(" "));
        }
        if let Some(p) = prompt {
            parts.push(p.to_owned());
        }
        if !parts.is_empty() {
            return parts.join(" ");
        }
    }
    prompt.unwrap_or(fallback_name).to_owned()
}

fn prompt_community_seeds(
    mix: Option<&MixSpec>,
    prompt_text: &str,
) -> (Vec<String>, Vec<String>, Option<String>) {
    if let Some(m) = mix
        && (!m.seed_artists.is_empty() || !m.vibe_tags.is_empty())
    {
        return (m.seed_artists.clone(), m.vibe_tags.clone(), m.era.clone());
    }
    let kw: String = prompt_text
        .split(|c: char| !c.is_alphanumeric())
        .map(str::trim)
        .filter(|w| w.len() >= 3)
        .take(4)
        .collect::<Vec<_>>()
        .join(" ");
    (
        Vec::new(),
        if kw.is_empty() { Vec::new() } else { vec![kw] },
        mix.and_then(|m| m.era.clone()),
    )
}

fn append_prompt_guidance(
    prompt: &mut Option<String>,
    mix: Option<&MixSpec>,
    obscurity: f64,
    prefs: &UserCurationPreferences,
) {
    let mut g = Vec::new();
    if let Some(m) = mix {
        if !m.seed_artists.is_empty() {
            g.push(format!("Seed artists: {}.", m.seed_artists.join(", ")));
        }
        if !m.vibe_tags.is_empty() {
            g.push(format!("Vibe tags: {}.", m.vibe_tags.join(", ")));
        }
        if let Some(ref era) = m.era {
            g.push(format!("Target era: {era}."));
        }
    }
    g.push(if obscurity >= 0.80 {
        "Obscurity preference is high: prioritize respected mid-tier and indie deep-cut artists over mega-mainstream hits, avoiding random amateur uploads."
    } else if obscurity <= 0.30 {
        "Obscurity preference is low: prioritize well-known standout tracks and popular favorites."
    } else {
        "Keep artist selection cohesive and well-regarded (mainstream, indie favorites, and recognized mid-tier acts); avoid random unknown or amateur artists."
    }.to_owned());
    if prefs.region != UserCurationPreferences::default().region {
        g.push(format!("Preferred region: {}.", prefs.region));
    }
    if let Some(ref notes) = prefs.taste_notes {
        g.push(format!("User taste notes: {notes}"));
    }
    let joined = g.join(" ");
    *prompt = Some(match prompt.take() {
        Some(existing) if !existing.trim().is_empty() => format!("{existing} {joined}"),
        _ => joined,
    });
}

fn llm_copy_for_kind(
    kind: ManagedPlaylistKind,
    rationale: &mut serde_json::Value,
    title: Option<String>,
    description: Option<String>,
    fallback_daylist: Option<(String, String, DaylistContext)>,
) -> (Option<String>, CommentPatch) {
    match kind {
        ManagedPlaylistKind::Daylist => {
            let (fb_title, fb_comment, ctx) = fallback_daylist.unwrap_or_else(|| {
                let ctx = daylist_slot_from_local(1, 12, "UTC".to_owned());
                let (t, c) = deterministic_daylist_copy(&ctx, &[], &[]);
                (t, c, ctx)
            });
            let chosen_title = title.filter(|s| !s.trim().is_empty()).unwrap_or(fb_title);
            let chosen_comment = description
                .filter(|s| !s.trim().is_empty())
                .unwrap_or(fb_comment);
            if let Some(obj) = rationale.as_object_mut() {
                obj.insert("bucket".to_owned(), json!(ctx.bucket.as_str()));
                obj.insert("timezone".to_owned(), json!(ctx.timezone));
                obj.insert("title".to_owned(), json!(chosen_title));
            }
            (Some(chosen_title), CommentPatch::Set(Some(chosen_comment)))
        }
        ManagedPlaylistKind::Prompt => (
            None,
            description
                .filter(|s| !s.trim().is_empty())
                .map(|d| CommentPatch::Set(Some(d)))
                .unwrap_or(CommentPatch::Keep),
        ),
        _ => (None, CommentPatch::Keep),
    }
}

fn spec_max_tracks_with_default(spec: &serde_json::Value, default_tracks: usize) -> usize {
    spec.get("max_tracks")
        .and_then(|v| v.as_u64())
        .and_then(|v| usize::try_from(v).ok())
        .filter(|v| *v > 0 && *v <= 500)
        .unwrap_or_else(|| default_tracks.clamp(15, 500))
}
fn spec_max_tracks(spec: &serde_json::Value) -> usize {
    spec_max_tracks_with_default(spec, DEFAULT_PLAYLIST_TRACKS)
}
fn spec_min_tracks(spec: &serde_json::Value, target: usize) -> usize {
    spec.get("min_tracks")
        .and_then(|v| v.as_u64())
        .and_then(|v| usize::try_from(v).ok())
        .filter(|v| *v > 0 && *v <= target)
        .unwrap_or_else(|| MIN_PLAYLIST_TRACKS.min(target))
}

fn known_artists_from_profile(profile: Option<&UserTasteProfile>) -> HashSet<String> {
    profile
        .into_iter()
        .flat_map(|p| {
            p.short_term
                .top_artists
                .iter()
                .chain(&p.long_term.top_artists)
        })
        .map(|a| normalize_name(&a.artist_name))
        .filter(|n| !n.is_empty())
        .collect()
}

fn top_known_artists_from_profile(profile: &UserTasteProfile, limit: usize) -> HashSet<String> {
    let mut seen = HashSet::new();
    for a in profile
        .short_term
        .top_artists
        .iter()
        .chain(&profile.long_term.top_artists)
    {
        let norm = normalize_name(&a.artist_name);
        if !norm.is_empty() && seen.insert(norm) && seen.len() >= limit {
            break;
        }
    }
    seen
}

fn profile_community_seeds(profile: &UserTasteProfile) -> (Vec<String>, Vec<String>) {
    let (mut sa_seen, mut artists, mut g_seen, mut vibes) =
        (HashSet::new(), Vec::new(), HashSet::new(), Vec::new());
    for a in profile
        .short_term
        .top_artists
        .iter()
        .chain(&profile.long_term.top_artists)
    {
        let t = a.artist_name.trim();
        let n = normalize_name(t);
        if !n.is_empty() && sa_seen.insert(n) {
            artists.push(t.to_owned());
            if artists.len() >= 4 {
                break;
            }
        }
    }
    for g in profile
        .short_term
        .top_genres
        .iter()
        .chain(&profile.long_term.top_genres)
    {
        let t = g.genre.trim();
        if !t.is_empty() && g_seen.insert(t.to_ascii_lowercase()) {
            vibes.push(t.to_owned());
            if vibes.len() >= 3 {
                break;
            }
        }
    }
    (artists, vibes)
}

fn effective_familiarity_ratio(
    kind: ManagedPlaylistKind,
    mix: Option<&MixSpec>,
    prefs: &UserCurationPreferences,
) -> Option<(f64, f64)> {
    match kind {
        ManagedPlaylistKind::DiscoverWeekly => Some((0.0, 0.0)),
        ManagedPlaylistKind::Algotorial => None,
        ManagedPlaylistKind::Prompt
            if mix.is_some_and(|m| {
                m.familiar_ratio_min.is_some() || m.familiar_ratio_max.is_some()
            }) =>
        {
            let m = mix.expect("checked");
            let min = m.familiar_ratio_min.unwrap_or(0.0).clamp(0.0, 1.0);
            Some((min, m.familiar_ratio_max.unwrap_or(1.0).clamp(min, 1.0)))
        }
        _ => {
            let fam = (1.0 - prefs.discovery_ratio).clamp(0.0, 1.0);
            Some(((fam - 0.15).max(0.0), (fam + 0.15).min(1.0)))
        }
    }
}

#[cfg(test)]
mod tests {
    use std::collections::BTreeMap;

    use super::*;
    use crate::library::domain::{ArtistCredit, ProviderId, SourceScope, TrackMetadata};
    use crate::playlists::taste::{
        ArtistAffinity, TasteSourceStats, TasteWindowSummary, TrackAffinity,
    };

    fn tid(n: u128) -> TrackId {
        TrackId::from_uuid(Uuid::from_u128(n))
    }

    fn ts(raw: &str) -> DateTime<Utc> {
        raw.parse().unwrap()
    }

    #[test]
    fn on_repeat_excludes_suppressed_and_cooldown_and_orders_deterministically() {
        let items = vec![
            OnRepeatCandidate {
                track_id: tid(1),
                title: "Low Rated".to_owned(),
                primary_artist: "A".to_owned(),
                score: 100.0,
                qualified_plays: 20,
                last_played_at: ts("2026-11-10T10:00:00Z"),
                suppressed: true,
                cooldown: false,
            },
            OnRepeatCandidate {
                track_id: tid(2),
                title: "Skipped Often".to_owned(),
                primary_artist: "B".to_owned(),
                score: 90.0,
                qualified_plays: 15,
                last_played_at: ts("2026-11-10T10:00:00Z"),
                suppressed: false,
                cooldown: true,
            },
            OnRepeatCandidate {
                track_id: tid(3),
                title: "Top Repeat".to_owned(),
                primary_artist: "C".to_owned(),
                score: 12.0,
                qualified_plays: 6,
                last_played_at: ts("2026-11-10T10:00:00Z"),
                suppressed: false,
                cooldown: false,
            },
            OnRepeatCandidate {
                track_id: tid(4),
                title: "Second Repeat".to_owned(),
                primary_artist: "D".to_owned(),
                score: 8.0,
                qualified_plays: 4,
                last_played_at: ts("2026-11-09T10:00:00Z"),
                suppressed: false,
                cooldown: false,
            },
        ];

        let cfg = QualityGateConfig {
            min_tracks: 2,
            ..QualityGateConfig::default()
        };
        let result = curate_on_repeat(items, &cfg).unwrap();
        assert_eq!(result, vec![tid(3), tid(4)]);
    }

    #[test]
    fn discover_weekly_strictly_rejects_played_starred_and_cooldown_tracks() {
        let excluded_ids = HashSet::from([Uuid::from_u128(10)]);
        let excluded_ta = HashSet::from([("already heard".to_owned(), "artist x".to_owned())]);

        let items = vec![
            DiscoverCandidate {
                slot: CuratedSlot::Library(tid(1)),
                track_id: Some(tid(1)),
                external_id: None,
                title: "Played Before".to_owned(),
                primary_artist: "Artist A".to_owned(),
                play_count: 1,
                starred: false,
                score: 99.0,
            },
            DiscoverCandidate {
                slot: CuratedSlot::Library(tid(2)),
                track_id: Some(tid(2)),
                external_id: None,
                title: "Starred Gem".to_owned(),
                primary_artist: "Artist B".to_owned(),
                play_count: 0,
                starred: true,
                score: 95.0,
            },
            DiscoverCandidate {
                slot: CuratedSlot::Library(tid(10)),
                track_id: Some(tid(10)),
                external_id: None,
                title: "Cooldown Song".to_owned(),
                primary_artist: "Artist C".to_owned(),
                play_count: 0,
                starred: false,
                score: 90.0,
            },
            DiscoverCandidate {
                slot: CuratedSlot::Library(tid(11)),
                track_id: Some(tid(11)),
                external_id: Some("ytm_alias".to_owned()),
                title: "Already Heard (Official Video)".to_owned(),
                primary_artist: "Artist X".to_owned(),
                play_count: 0,
                starred: false,
                score: 80.0,
            },
            DiscoverCandidate {
                slot: CuratedSlot::Library(tid(20)),
                track_id: Some(tid(20)),
                external_id: None,
                title: "Fresh Discovery 1".to_owned(),
                primary_artist: "Artist D".to_owned(),
                play_count: 0,
                starred: false,
                score: 5.0,
            },
            DiscoverCandidate {
                slot: CuratedSlot::Library(tid(21)),
                track_id: Some(tid(21)),
                external_id: None,
                title: "Fresh Discovery 2".to_owned(),
                primary_artist: "Artist E".to_owned(),
                play_count: 0,
                starred: false,
                score: 4.0,
            },
        ];

        let cfg = QualityGateConfig {
            min_tracks: 2,
            ..QualityGateConfig::default()
        };
        let out = curate_discover_weekly(items, &excluded_ids, &excluded_ta, &cfg).unwrap();
        let ids: Vec<TrackId> = out.into_iter().filter_map(|c| c.track_id).collect();
        assert_eq!(ids, vec![tid(20), tid(21)]);
    }

    #[test]
    fn algotorial_pins_top_anchors_and_reranks_remaining_by_taste_and_ownership() {
        let taste = UserTasteProfile {
            user_id: Uuid::from_u128(1),
            computed_at: ts("2026-11-10T10:00:00Z"),
            short_term: TasteWindowSummary {
                top_tracks: vec![TrackAffinity {
                    track_id: Uuid::from_u128(100),
                    title: "Owned Pump".to_owned(),
                    primary_artist: "Fav Artist".to_owned(),
                    score: 12.0,
                    qualified_plays: 8,
                    skips: 0,
                    starred: true,
                    rating: Some(5),
                }],
                top_artists: vec![ArtistAffinity {
                    artist_name: "Fav Artist".to_owned(),
                    score: 12.0,
                    track_count: 2,
                }],
                top_genres: Vec::new(),
            },
            long_term: TasteWindowSummary::default(),
            time_buckets: BTreeMap::new(),
            clusters_json: json!([]),
            cooldown_track_ids: Vec::new(),
            suppressed_track_ids: Vec::new(),
            source_stats: TasteSourceStats::default(),
        };

        let make_ed = |idx: usize, ext: &str, title: &str, artist: &str| {
            let source = SourceIdentity::new(
                ProviderId::new(YOUTUBE_MUSIC_PROVIDER_ID.to_owned()).unwrap(),
                SourceScope::Global,
                ext.to_owned(),
            )
            .unwrap();
            let candidate = CatalogueCandidate::new(
                source,
                TrackMetadata::new(
                    title.to_owned(),
                    vec![ArtistCredit::new(artist.to_owned(), None).unwrap()],
                    Some(200_000),
                )
                .unwrap(),
            );
            AlgotorialCandidate {
                slot: CuratedSlot::Provider(Box::new(candidate)),
                track_id: None,
                external_id: Some(ext.to_owned()),
                title: title.to_owned(),
                primary_artist: artist.to_owned(),
                genres: Vec::new(),
                owned: false,
                familiar: false,
                editorial_rank: Some(idx),
            }
        };

        let editorial_pool = vec![
            make_ed(0, "ed0", "Anchor 1", "Anchor Artist 1"),
            make_ed(1, "ed1", "Anchor 2", "Anchor Artist 2"),
            make_ed(2, "ed2", "Anchor 3", "Anchor Artist 3"),
            make_ed(3, "ed3", "Unrelated Filler", "Random Artist"),
        ];

        let personal_pool = vec![AlgotorialCandidate {
            slot: CuratedSlot::Library(tid(100)),
            track_id: Some(tid(100)),
            external_id: None,
            title: "Owned Pump".to_owned(),
            primary_artist: "Fav Artist".to_owned(),
            genres: vec!["Workout".to_owned()],
            owned: true,
            familiar: true,
            editorial_rank: None,
        }];

        let cfg = QualityGateConfig {
            target_tracks: 5,
            min_tracks: 5,
            max_per_artist: 2,
            no_back_to_back_artist: true,
            familiarity_ratio: None,
        };
        let out = curate_algotorial(editorial_pool, personal_pool, Some(&taste), 3, &cfg).unwrap();
        assert_eq!(out[0].external_id.as_deref(), Some("ed0"));
        assert_eq!(out[1].external_id.as_deref(), Some("ed1"));
        assert_eq!(out[2].external_id.as_deref(), Some("ed2"));
        assert_eq!(out[3].track_id, Some(tid(100)));
        assert_eq!(out[4].external_id.as_deref(), Some("ed3"));
    }

    #[test]
    fn daily_mix_blends_approx_70_percent_familiar_and_30_percent_fresh() {
        let fam: Vec<DailyMixCandidate> = (1..=10)
            .map(|i| DailyMixCandidate {
                slot: CuratedSlot::Library(tid(i as u128)),
                track_id: Some(tid(i as u128)),
                external_id: None,
                title: format!("Familiar {i}"),
                primary_artist: format!("Fam Artist {i}"),
                familiar: true,
                score: 20.0 - (i as f64),
            })
            .collect();
        let fresh: Vec<DailyMixCandidate> = (11..=16)
            .map(|i| DailyMixCandidate {
                slot: CuratedSlot::Library(tid(i as u128)),
                track_id: Some(tid(i as u128)),
                external_id: None,
                title: format!("Fresh {i}"),
                primary_artist: format!("Fresh Artist {i}"),
                familiar: false,
                score: 10.0 - ((i - 10) as f64),
            })
            .collect();

        let cfg = QualityGateConfig {
            target_tracks: 10,
            min_tracks: 5,
            max_per_artist: 2,
            no_back_to_back_artist: true,
            familiarity_ratio: Some((0.60, 0.80)),
        };
        let out = curate_daily_mix(fam, fresh, &cfg).unwrap();
        assert_eq!(out.len(), 10);
        let fam_count = out.iter().filter(|c| c.familiar).count();
        let fresh_count = out.len() - fam_count;
        assert_eq!(fam_count, 7);
        assert_eq!(fresh_count, 3);
    }

    #[test]
    fn spec_max_tracks_respects_user_default_when_unspecified() {
        let prefs_default = 50;
        assert_eq!(spec_max_tracks_with_default(&json!({}), prefs_default), 50);
        assert_eq!(spec_max_tracks_with_default(&json!({}), 10), 15);
        assert_eq!(
            spec_max_tracks_with_default(&json!({ "max_tracks": 32 }), prefs_default),
            32
        );
    }

    #[test]
    fn effective_familiarity_ratio_respects_kind_mix_spec_and_prefs() {
        let prefs = UserCurationPreferences {
            discovery_ratio: 0.60,
            ..Default::default()
        };

        assert_eq!(
            effective_familiarity_ratio(ManagedPlaylistKind::DiscoverWeekly, None, &prefs),
            Some((0.0, 0.0))
        );
        assert_eq!(
            effective_familiarity_ratio(ManagedPlaylistKind::Algotorial, None, &prefs),
            None
        );

        let dw_daily =
            effective_familiarity_ratio(ManagedPlaylistKind::DailyMix, None, &prefs).unwrap();
        assert!((dw_daily.0 - 0.25).abs() < 1e-9);
        assert!((dw_daily.1 - 0.55).abs() < 1e-9);

        let mix = MixSpec::parse(&json!({
            "vibe_tags": ["indie"],
            "familiar_ratio_min": 0.10,
            "familiar_ratio_max": 0.30
        }))
        .unwrap();
        assert_eq!(
            effective_familiarity_ratio(ManagedPlaylistKind::Prompt, Some(&mix), &prefs),
            Some((0.10, 0.30))
        );
    }
}
