//! Deterministic personalized playlist curators (*On Repeat*,
//! *Discover Weekly*, and Algotorial mixes). Pure curation functions work
//! without I/O; `PersonalizedRefresher` wires Postgres + Watch Radio +
//! `TrackMaterializer` and keeps existing tracks intact on failure.

use std::{
    collections::{HashMap, HashSet},
    sync::Arc,
};

use chrono::{DateTime, TimeDelta, Utc};
use serde_json::json;
use sqlx::PgPool;
use uuid::Uuid;

use crate::{
    features::{
        managed_playlists::{
            ManagedPlaylist, ManagedPlaylistError, ManagedPlaylistKind, ManagedPlaylistRefresh,
            ManagedPlaylistService, RefreshError, RefreshOutcome, RefreshRunFinish,
            RefreshRunStatus, RefreshStrategy, SkipReason, TrackMaterializer,
            editorial::{EditorialCatalogue, VideoType},
            refresh::fetch_editorial_tracks,
            source_spec::EditorialSourceSpec,
            studio_match::{normalize_name, normalize_title},
        },
        music_library::{
            catalogue::{CatalogueCandidate, CatalogueProvider},
            domain::{
                CommentPatch, LOCAL_PROVIDER_ID, PlaylistId, SourceIdentity, TrackId,
                YOUTUBE_MUSIC_PROVIDER_ID,
            },
            playlists::{
                curator::{
                    CuratedCandidateRef, CurationMetrics, CurationRequest, PlaylistCuratorPort,
                },
                curators::llm::LlmPlaylistCurator,
                quality_gates::{
                    QualityCandidate, QualityGateConfig, QualityGateError, apply_quality_gates,
                },
                radio::{RadioConfig, RadioExclusions, RadioSeed, expand_watch_radio},
                tools::PostgresPlaylistToolBackend,
            },
            taste::{TasteProfileService, UserTasteProfile},
        },
    },
    integrations::llm::client::LlmChatClient,
    platform::{
        clock::Clock,
        request::{RequestContext, RequestId},
    },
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
    )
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

pub fn curate_on_repeat(
    candidates: Vec<OnRepeatCandidate>,
    config: &QualityGateConfig,
) -> Result<Vec<TrackId>, QualityGateError> {
    let mut eligible: Vec<OnRepeatCandidate> = candidates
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

    let qc: Vec<QualityCandidate<TrackId>> = eligible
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

    let out = apply_quality_gates(qc, config)?;
    Ok(out.items.into_iter().map(|item| item.payload).collect())
}

#[derive(Debug, Clone)]
pub enum CuratedSlot {
    Library(TrackId),
    Provider(Box<CatalogueCandidate>),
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

pub fn curate_discover_weekly(
    candidates: Vec<DiscoverCandidate>,
    excluded_track_ids: &HashSet<Uuid>,
    excluded_title_artists: &HashSet<(String, String)>,
    config: &QualityGateConfig,
) -> Result<Vec<DiscoverCandidate>, QualityGateError> {
    let mut eligible: Vec<DiscoverCandidate> = candidates
        .into_iter()
        .filter(|c| {
            if c.play_count > 0 || c.starred {
                return false;
            }
            if c.track_id
                .as_ref()
                .is_some_and(|id| excluded_track_ids.contains(id.as_uuid()))
            {
                return false;
            }
            let key = (normalize_title(&c.title), normalize_name(&c.primary_artist));
            if !key.0.is_empty() && !key.1.is_empty() && excluded_title_artists.contains(&key) {
                return false;
            }
            true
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

    let qc: Vec<QualityCandidate<DiscoverCandidate>> = eligible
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

    let out = apply_quality_gates(qc, &strict_cfg)?;
    Ok(out.items.into_iter().map(|item| item.payload).collect())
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

pub fn curate_algotorial(
    editorial_pool: Vec<AlgotorialCandidate>,
    personal_pool: Vec<AlgotorialCandidate>,
    taste: Option<&UserTasteProfile>,
    anchor_count: usize,
    config: &QualityGateConfig,
) -> Result<Vec<AlgotorialCandidate>, QualityGateError> {
    let mut excluded: HashSet<Uuid> = HashSet::new();
    let mut track_scores: HashMap<Uuid, f64> = HashMap::new();
    let mut artist_scores: HashMap<String, f64> = HashMap::new();
    let mut genre_scores: HashMap<String, f64> = HashMap::new();

    if let Some(profile) = taste {
        excluded.extend(&profile.cooldown_track_ids);
        excluded.extend(&profile.suppressed_track_ids);
        for t in &profile.short_term.top_tracks {
            *track_scores.entry(t.track_id).or_insert(0.0) += t.score;
        }
        for t in &profile.long_term.top_tracks {
            *track_scores.entry(t.track_id).or_insert(0.0) += 0.5 * t.score;
        }
        for a in &profile.short_term.top_artists {
            *artist_scores
                .entry(normalize_name(&a.artist_name))
                .or_insert(0.0) += a.score;
        }
        for a in &profile.long_term.top_artists {
            *artist_scores
                .entry(normalize_name(&a.artist_name))
                .or_insert(0.0) += 0.5 * a.score;
        }
        for g in &profile.short_term.top_genres {
            *genre_scores.entry(normalize_name(&g.genre)).or_insert(0.0) += g.score;
        }
        for g in &profile.long_term.top_genres {
            *genre_scores.entry(normalize_name(&g.genre)).or_insert(0.0) += 0.5 * g.score;
        }
    }

    let is_excluded = |c: &AlgotorialCandidate| {
        c.track_id
            .as_ref()
            .is_some_and(|id| excluded.contains(id.as_uuid()))
    };

    let anchors_to_keep = anchor_count.clamp(3, 5).min(editorial_pool.len());
    let mut editorial_iter = editorial_pool.into_iter().filter(|c| !is_excluded(c));

    let mut anchors: Vec<QualityCandidate<AlgotorialCandidate>> = Vec::new();
    for _ in 0..anchors_to_keep {
        let Some(c) = editorial_iter.next() else {
            break;
        };
        anchors.push(QualityCandidate {
            track_id: c.track_id.clone(),
            external_id: c.external_id.clone(),
            title: c.title.clone(),
            primary_artist: c.primary_artist.clone(),
            familiar: c.familiar,
            pinned: true,
            payload: c,
        });
    }

    let score_candidate = |c: &AlgotorialCandidate| -> f64 {
        let track_bonus = c
            .track_id
            .as_ref()
            .and_then(|id| track_scores.get(id.as_uuid()).copied())
            .unwrap_or(0.0);
        let artist_bonus = artist_scores
            .get(&normalize_name(&c.primary_artist))
            .copied()
            .unwrap_or(0.0);
        let genre_bonus: f64 = c
            .genres
            .iter()
            .filter_map(|g| genre_scores.get(&normalize_name(g)).copied())
            .sum();
        let owned_bonus = if c.owned { 2.0 } else { 0.0 };
        let editorial_base = c
            .editorial_rank
            .map(|r| 1.5 / (1.0 + (r as f64) * 0.15))
            .unwrap_or(0.0);
        track_bonus + artist_bonus + genre_bonus + owned_bonus + editorial_base
    };

    let mut remainder: Vec<(f64, AlgotorialCandidate)> = editorial_iter
        .chain(personal_pool.into_iter().filter(|c| !is_excluded(c)))
        .map(|c| (score_candidate(&c), c))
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

    let mut all_qc = anchors;
    all_qc.extend(remainder.into_iter().map(|(_, c)| QualityCandidate {
        track_id: c.track_id.clone(),
        external_id: c.external_id.clone(),
        title: c.title.clone(),
        primary_artist: c.primary_artist.clone(),
        familiar: c.familiar,
        pinned: false,
        payload: c,
    }));

    let out = apply_quality_gates(all_qc, config)?;
    Ok(out.items.into_iter().map(|item| item.payload).collect())
}

pub struct PersonalizedRefresher {
    pool: PgPool,
    playlists: Arc<ManagedPlaylistService>,
    taste: Arc<TasteProfileService>,
    editorial: Option<Arc<dyn EditorialCatalogue>>,
    songs: Option<Arc<dyn CatalogueProvider>>,
    materializer: Option<Arc<dyn TrackMaterializer>>,
    llm: Option<Arc<dyn LlmChatClient>>,
    clock: Clock,
}

struct BuiltPlaylist {
    tracks: Vec<TrackId>,
    artwork_url: Option<String>,
    summary: serde_json::Value,
    status: RefreshRunStatus,
    strategy: RefreshStrategy,
    metrics: Option<CurationMetrics>,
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
        materializer: Arc<dyn TrackMaterializer>,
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

        let initial_strategy = match playlist.kind {
            ManagedPlaylistKind::OnRepeat => RefreshStrategy::SqlStats,
            ManagedPlaylistKind::DiscoverWeekly | ManagedPlaylistKind::Algotorial => {
                if self.llm.is_some() {
                    RefreshStrategy::LlmCurated
                } else {
                    RefreshStrategy::AlgotorialDeterministic
                }
            }
            _ => unreachable!("is_personalized checked above"),
        };

        let run_id = self
            .playlists
            .start_run_at(playlist_id, initial_strategy, self.clock.now())
            .await?;
        let context = RequestContext::new(RequestId::generate());

        let result: Result<BuiltPlaylist, RefreshError> = match playlist.kind {
            ManagedPlaylistKind::OnRepeat => {
                self.build_on_repeat(&playlist)
                    .await
                    .map(|(tracks, artwork_url, summary)| BuiltPlaylist {
                        tracks,
                        artwork_url,
                        summary,
                        status: RefreshRunStatus::Succeeded,
                        strategy: RefreshStrategy::SqlStats,
                        metrics: None,
                    })
            }
            ManagedPlaylistKind::DiscoverWeekly | ManagedPlaylistKind::Algotorial => {
                if let Some(llm) = &self.llm {
                    self.build_with_llm_and_fallback(&playlist, Arc::clone(llm), &context)
                        .await
                } else {
                    self.build_deterministic_for_kind(&playlist, &context)
                        .await
                        .map(|(tracks, artwork_url, summary)| BuiltPlaylist {
                            tracks,
                            artwork_url,
                            summary,
                            status: RefreshRunStatus::Succeeded,
                            strategy: RefreshStrategy::AlgotorialDeterministic,
                            metrics: None,
                        })
                }
            }
            _ => unreachable!("is_personalized checked above"),
        };

        let applied = match result {
            Ok(built) => self
                .apply_tracks(&playlist, built.tracks, built.artwork_url, built.summary)
                .await
                .map(|(tracks_written, summary)| {
                    (
                        tracks_written,
                        summary,
                        built.status,
                        built.strategy,
                        built.metrics,
                    )
                }),
            Err(error) => Err(error),
        };

        match applied {
            Ok((tracks_written, summary, final_status, final_strategy, metrics)) => {
                let (llm_model, llm_tokens_in, llm_tokens_out, tool_calls_count) =
                    if let Some(m) = metrics {
                        (
                            m.llm_model,
                            Some(m.llm_tokens_in),
                            Some(m.llm_tokens_out),
                            Some(m.tool_calls_count),
                        )
                    } else {
                        (None, None, None, None)
                    };
                self.playlists
                    .finish_run(
                        run_id,
                        &RefreshRunFinish {
                            finished_at: self.clock.now(),
                            status: final_status,
                            strategy: final_strategy,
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
                    status: final_status,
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
    ) -> Result<(Vec<TrackId>, Option<String>, serde_json::Value), RefreshError> {
        match playlist.kind {
            ManagedPlaylistKind::DiscoverWeekly => {
                self.build_discover_weekly(playlist, context).await
            }
            ManagedPlaylistKind::Algotorial => self.build_algotorial(playlist, context).await,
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
        let target_tracks = spec_max_tracks(&playlist.source_spec);
        let min_tracks = spec_min_tracks(&playlist.source_spec, target_tracks);

        let profile = match self.taste.get_profile(user_id).await {
            Ok(Some(p)) => Some(p),
            Ok(None) => self.taste.recompute_for_user(user_id).await.ok(),
            Err(_) => None,
        };

        let mut excluded_ids = HashSet::new();
        let mut initial_crate = Vec::new();
        let mut provider_lookup: HashMap<String, CatalogueCandidate> = HashMap::new();
        let mut artwork_url = None;

        if playlist.kind == ManagedPlaylistKind::DiscoverWeekly {
            if let Some(ref p) = profile
                && let Ok((ex_ids, ex_ta)) = self.load_discover_exclusions(user_id, p).await
            {
                excluded_ids = ex_ids;
                if let Some(editorial) = &self.editorial
                    && let Ok(seeds) = self.load_radio_seeds(user_id, p).await
                    && !seeds.is_empty()
                {
                    let mut radio_ex = RadioExclusions::default();
                    for (t, a) in ex_ta {
                        radio_ex.normalized_title_artists.insert((t, a));
                    }
                    let exp = expand_watch_radio(
                        editorial.as_ref(),
                        self.songs.as_deref(),
                        &seeds,
                        &radio_ex,
                        RadioConfig::default(),
                        context,
                    )
                    .await;
                    for item in exp.candidates.into_iter().take(25) {
                        let cand = item.track.candidate;
                        let ext = cand.source().external_id().to_owned();
                        let title = cand.title().to_owned();
                        let primary_artist = cand
                            .artists()
                            .first()
                            .map(|a| a.name().to_owned())
                            .unwrap_or_default();
                        provider_lookup.insert(ext.clone(), cand);
                        initial_crate.push(CuratedCandidateRef {
                            handle: String::new(),
                            track_id: None,
                            external_id: Some(ext),
                            title,
                            primary_artist,
                            familiar: false,
                        });
                    }
                }
                if let Ok(local_cands) = self
                    .load_unplayed_library_candidates(user_id, p, &excluded_ids)
                    .await
                {
                    for c in local_cands.into_iter().take(25) {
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
        } else if playlist.kind == ManagedPlaylistKind::Algotorial {
            if let Some(editorial) = self.editorial.as_deref() {
                let mut clean_spec = playlist.source_spec.clone();
                if let Some(obj) = clean_spec.as_object_mut() {
                    obj.remove("anchor_count");
                    obj.remove("min_tracks");
                }
                if let Ok(spec) = EditorialSourceSpec::parse(&clean_spec)
                    && let Ok(fetched) = fetch_editorial_tracks(editorial, &spec, context).await
                {
                    artwork_url = fetched
                        .playlist
                        .artwork
                        .map(|art| art.reference().to_owned());
                    for t in fetched.tracks.into_iter().take(25) {
                        let cand = t.candidate;
                        let ext = cand.source().external_id().to_owned();
                        let title = cand.title().to_owned();
                        let primary_artist = cand
                            .artists()
                            .first()
                            .map(|a| a.name().to_owned())
                            .unwrap_or_default();
                        provider_lookup.insert(ext.clone(), cand);
                        initial_crate.push(CuratedCandidateRef {
                            handle: String::new(),
                            track_id: None,
                            external_id: Some(ext),
                            title,
                            primary_artist,
                            familiar: false,
                        });
                    }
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

        let backend = Arc::new(PostgresPlaylistToolBackend::new(self.pool.clone()));
        let mut curator = LlmPlaylistCurator::new(llm).with_backend(backend);
        if let Some(editorial) = &self.editorial {
            curator = curator.with_editorial(Arc::clone(editorial));
        }
        if let Some(songs) = &self.songs {
            curator = curator.with_songs(Arc::clone(songs));
        }

        let prompt = playlist
            .source_spec
            .get("prompt")
            .and_then(|v| v.as_str())
            .map(str::to_owned);

        let request = CurationRequest {
            user_id,
            playlist_name: playlist.name.clone(),
            kind: playlist.kind,
            prompt,
            target_tracks,
            min_tracks,
            taste_profile: profile,
            initial_crate,
        };

        let mut recorded_metrics: Option<CurationMetrics> = None;
        if let Ok(mut result) = curator.curate(&request).await {
            recorded_metrics = Some(result.metrics.clone());
            if !result.metrics.degraded_to_fallback {
                let mut slots = Vec::with_capacity(result.selected.len());
                for item in result.selected {
                    if let Some(tid) = item.track_id {
                        if playlist.kind == ManagedPlaylistKind::DiscoverWeekly
                            && excluded_ids.contains(tid.as_uuid())
                        {
                            continue;
                        }
                        slots.push(CuratedSlot::Library(tid));
                    } else if let Some(cand) =
                        result.provider_candidates.remove(&item.handle).or_else(|| {
                            item.external_id
                                .as_deref()
                                .and_then(|ext| provider_lookup.get(ext).cloned())
                        })
                    {
                        slots.push(CuratedSlot::Provider(Box::new(cand)));
                    }
                }

                if let Ok(mut tracks) = self.materialize_slots(slots).await {
                    if playlist.kind == ManagedPlaylistKind::DiscoverWeekly {
                        tracks.retain(|id| !excluded_ids.contains(id.as_uuid()));
                    }
                    if tracks.len() >= min_tracks {
                        return Ok(BuiltPlaylist {
                            tracks,
                            artwork_url,
                            summary: result.rationale,
                            status: RefreshRunStatus::Succeeded,
                            strategy: RefreshStrategy::LlmCurated,
                            metrics: Some(result.metrics),
                        });
                    }
                }
            }
        }

        let (tracks, det_artwork, mut summary) =
            self.build_deterministic_for_kind(playlist, context).await?;
        if let Some(obj) = summary.as_object_mut() {
            obj.insert("degraded_fallback".to_owned(), json!(true));
        }
        let metrics = recorded_metrics.map(|mut m| {
            m.degraded_to_fallback = true;
            m
        });

        Ok(BuiltPlaylist {
            tracks,
            artwork_url: det_artwork,
            summary,
            status: RefreshRunStatus::DegradedFallback,
            strategy: RefreshStrategy::AlgotorialDeterministic,
            metrics,
        })
    }

    async fn apply_tracks(
        &self,
        playlist: &ManagedPlaylist,
        tracks: Vec<TrackId>,
        artwork_url: Option<String>,
        summary: serde_json::Value,
    ) -> Result<(u32, serde_json::Value), RefreshError> {
        let now = self.clock.now();
        let next = i64::try_from(playlist.cadence.seconds())
            .ok()
            .and_then(TimeDelta::try_seconds)
            .and_then(|d| now.checked_add_signed(d))
            .unwrap_or(DateTime::<Utc>::MAX_UTC);
        let current = playlist.artwork_source_url.as_ref().map(|u| u.as_str());
        let artwork = match artwork_url.as_deref() {
            Some(url) if Some(url) != current => Some(Some(url)),
            _ => None,
        };
        let count = u32::try_from(tracks.len()).unwrap_or(u32::MAX);
        let refresh =
            ManagedPlaylistRefresh::new(None, CommentPatch::Keep, tracks, now, next, artwork, true)
                .map_err(|error| RefreshError::Failed(error.to_string()))?;

        self.playlists
            .apply_refresh(&playlist.playlist_id, &refresh)
            .await
            .map_err(|error| match error {
                ManagedPlaylistError::NotFound => RefreshError::NotFound,
                ManagedPlaylistError::UnknownTrack { track_id } => {
                    RefreshError::Unavailable(format!("track {track_id} vanished during refresh"))
                }
                other => RefreshError::Store(other),
            })?;

        Ok((count, summary))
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

        let window_start = now - TimeDelta::days(window_days);
        let recent_cutoff = now - TimeDelta::days(14);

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
            "SELECT l.track_id,
                    t.title,
                    COALESCE(
                        (SELECT c.name FROM track_artist_credits c
                         WHERE c.track_id = t.id ORDER BY c.position ASC LIMIT 1),
                        ''
                    ) AS primary_artist,
                    SUM(CASE WHEN l.listen_at >= $3 THEN 2.0 ELSE 1.0 END)::DOUBLE PRECISION AS score,
                    COUNT(*)::BIGINT AS qualified_plays,
                    MAX(l.listen_at) AS last_played_at,
                    COALESCE(r.rating <= 2, FALSE) AS suppressed,
                    COALESCE(l.track_id = ANY(utp.cooldown_track_ids), FALSE) AS cooldown
             FROM listens l
             JOIN tracks t ON t.id = l.track_id
             LEFT JOIN track_ratings r ON r.user_id = l.user_id AND r.track_id = l.track_id
             LEFT JOIN user_taste_profiles utp ON utp.user_id = l.user_id
             WHERE l.user_id = $1
               AND l.listen_at >= $2
               AND l.listen_at <= $4
               AND COALESCE(l.qualified, TRUE) = TRUE
             GROUP BY l.track_id, t.title, t.id, r.rating, utp.cooldown_track_ids
             ORDER BY score DESC, qualified_plays DESC, last_played_at DESC, l.track_id ASC
             LIMIT 250",
        )
        .bind(playlist.owner_id)
        .bind(window_start)
        .bind(recent_cutoff)
        .bind(now)
        .fetch_all(&self.pool)
        .await
        .map_err(|error| RefreshError::Unavailable(error.to_string()))?;

        let candidates: Vec<OnRepeatCandidate> = rows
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

        let config = QualityGateConfig {
            target_tracks,
            min_tracks,
            max_per_artist: 2,
            no_back_to_back_artist: true,
            familiarity_ratio: None,
        };
        let tracks = curate_on_repeat(candidates, &config)
            .map_err(|error| RefreshError::Failed(error.to_string()))?;
        let summary = json!({
            "kind": "on_repeat",
            "window_days": window_days,
            "tracks": tracks.len(),
        });
        Ok((tracks, None, summary))
    }

    async fn build_discover_weekly(
        &self,
        playlist: &ManagedPlaylist,
        context: &RequestContext,
    ) -> Result<(Vec<TrackId>, Option<String>, serde_json::Value), RefreshError> {
        let user_id = playlist.owner_id;
        let target_tracks = spec_max_tracks(&playlist.source_spec);
        let min_tracks = spec_min_tracks(&playlist.source_spec, target_tracks);

        let profile = match self
            .taste
            .get_profile(user_id)
            .await
            .map_err(|e| RefreshError::Unavailable(e.to_string()))?
        {
            Some(p) => p,
            None => self
                .taste
                .recompute_for_user(user_id)
                .await
                .map_err(|e| RefreshError::Unavailable(e.to_string()))?,
        };

        let (excluded_ids, excluded_title_artists) =
            self.load_discover_exclusions(user_id, &profile).await?;

        let mut candidates: Vec<DiscoverCandidate> = Vec::new();

        // 1. Multi-seed Watch Radio expansion when editorial catalogue is configured.
        let mut radio_seeds_used = 0_usize;
        if let Some(editorial) = &self.editorial {
            let seeds = self.load_radio_seeds(user_id, &profile).await?;
            if !seeds.is_empty() {
                let mut radio_exclusions = RadioExclusions::default();
                for (title, artist) in &excluded_title_artists {
                    radio_exclusions
                        .normalized_title_artists
                        .insert((title.clone(), artist.clone()));
                }
                let expansion = expand_watch_radio(
                    editorial.as_ref(),
                    self.songs.as_deref(),
                    &seeds,
                    &radio_exclusions,
                    RadioConfig::default(),
                    context,
                )
                .await;
                radio_seeds_used = expansion.seeds_succeeded;
                for item in expansion.candidates {
                    let ext_id = item.track.candidate.source().external_id().to_owned();
                    let title = item.track.candidate.title().to_owned();
                    let primary_artist = item
                        .track
                        .candidate
                        .artists()
                        .first()
                        .map(|a| a.name().to_owned())
                        .unwrap_or_default();
                    candidates.push(DiscoverCandidate {
                        slot: CuratedSlot::Provider(Box::new(item.track.candidate)),
                        track_id: None,
                        external_id: Some(ext_id),
                        title,
                        primary_artist,
                        play_count: 0,
                        starred: false,
                        score: 10.0 + item.score,
                    });
                }
            }
        }

        // 2. Unplayed, unstarred local/library tracks matching user's taste artists or general library.
        let library_candidates = self
            .load_unplayed_library_candidates(user_id, &profile, &excluded_ids)
            .await?;
        candidates.extend(library_candidates);

        let config = QualityGateConfig {
            target_tracks,
            min_tracks,
            max_per_artist: 2,
            no_back_to_back_artist: true,
            familiarity_ratio: Some((0.0, 0.0)),
        };

        let curated =
            curate_discover_weekly(candidates, &excluded_ids, &excluded_title_artists, &config)
                .map_err(|error| RefreshError::Failed(error.to_string()))?;

        let slots: Vec<CuratedSlot> = curated.into_iter().map(|c| c.slot).collect();
        let tracks = self
            .materialize_slots(slots)
            .await?
            .into_iter()
            .filter(|tid| !excluded_ids.contains(tid.as_uuid()))
            .collect::<Vec<_>>();

        if tracks.len() < min_tracks {
            return Err(RefreshError::Failed(format!(
                "only {} unplayed tracks remained after materialization (minimum {min_tracks})",
                tracks.len()
            )));
        }

        let summary = json!({
            "kind": "discover_weekly",
            "radio_seeds_succeeded": radio_seeds_used,
            "tracks": tracks.len(),
        });
        Ok((tracks, None, summary))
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
            .map(|v| usize::try_from(v).unwrap_or(DEFAULT_ANCHOR_COUNT))
            .unwrap_or(DEFAULT_ANCHOR_COUNT);

        let mut clean_spec = playlist.source_spec.clone();
        if let Some(obj) = clean_spec.as_object_mut() {
            obj.remove("anchor_count");
            obj.remove("min_tracks");
        }
        let spec = EditorialSourceSpec::parse(&clean_spec)
            .map_err(|error| RefreshError::Failed(error.to_string()))?;

        let fetched = fetch_editorial_tracks(editorial, &spec, context).await?;
        let artwork_url = fetched
            .playlist
            .artwork
            .map(|art| art.reference().to_owned());

        let profile = match self
            .taste
            .get_profile(playlist.owner_id)
            .await
            .map_err(|e| RefreshError::Unavailable(e.to_string()))?
        {
            Some(p) => Some(p),
            None => self.taste.recompute_for_user(playlist.owner_id).await.ok(),
        };

        let editorial_pool: Vec<AlgotorialCandidate> = fetched
            .tracks
            .into_iter()
            .enumerate()
            .map(|(rank, t)| {
                let ext_id = t.candidate.source().external_id().to_owned();
                let title = t.candidate.title().to_owned();
                let primary_artist = t
                    .candidate
                    .artists()
                    .first()
                    .map(|a| a.name().to_owned())
                    .unwrap_or_default();
                AlgotorialCandidate {
                    slot: CuratedSlot::Provider(Box::new(t.candidate)),
                    track_id: None,
                    external_id: Some(ext_id),
                    title,
                    primary_artist,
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
        let min_tracks = spec_min_tracks(&playlist.source_spec, target_tracks);
        let config = QualityGateConfig {
            target_tracks,
            min_tracks,
            max_per_artist: 2,
            no_back_to_back_artist: true,
            familiarity_ratio: None,
        };

        let curated = curate_algotorial(
            editorial_pool,
            personal_pool,
            profile.as_ref(),
            anchor_count,
            &config,
        )
        .map_err(|error| RefreshError::Failed(error.to_string()))?;

        let slots: Vec<CuratedSlot> = curated.into_iter().map(|c| c.slot).collect();
        let tracks = self.materialize_slots(slots).await?;
        let summary = json!({
            "kind": "algotorial",
            "anchor_count": anchor_count,
            "tracks": tracks.len(),
        });
        Ok((tracks, artwork_url, summary))
    }

    async fn materialize_slots(
        &self,
        slots: Vec<CuratedSlot>,
    ) -> Result<Vec<TrackId>, RefreshError> {
        let candidates: Vec<CatalogueCandidate> = slots
            .iter()
            .filter_map(|slot| match slot {
                CuratedSlot::Provider(c) => Some(c.as_ref().clone()),
                CuratedSlot::Library(_) => None,
            })
            .collect();

        let mut materialized = if candidates.is_empty() {
            Vec::new().into_iter()
        } else {
            let materializer = self.materializer.as_deref().ok_or_else(|| {
                RefreshError::Failed("provider track materializer is not configured".to_owned())
            })?;
            materializer
                .materialize(candidates)
                .await
                .map_err(|error| RefreshError::Unavailable(error.to_string()))?
                .into_iter()
        };

        let mut seen = HashSet::new();
        let mut tracks = Vec::with_capacity(slots.len());
        for slot in slots {
            let track = match slot {
                CuratedSlot::Library(id) => id,
                CuratedSlot::Provider(_) => materialized.next().ok_or_else(|| {
                    RefreshError::Unavailable("materialization lost a track".to_owned())
                })?,
            };
            if seen.insert(track.clone()) {
                tracks.push(track);
            }
        }
        Ok(tracks)
    }

    async fn load_discover_exclusions(
        &self,
        user_id: Uuid,
        profile: &UserTasteProfile,
    ) -> Result<(HashSet<Uuid>, HashSet<(String, String)>), RefreshError> {
        let mut excluded: HashSet<Uuid> = HashSet::new();
        excluded.extend(&profile.cooldown_track_ids);
        excluded.extend(&profile.suppressed_track_ids);

        let played_or_starred: Vec<Uuid> = sqlx::query_scalar(
            "SELECT track_id FROM track_play_stats WHERE user_id = $1 AND play_count > 0
             UNION
             SELECT track_id FROM listens WHERE user_id = $1 AND COALESCE(qualified, TRUE) = TRUE
             UNION
             SELECT track_id FROM track_favorites WHERE user_id = $1
             UNION
             SELECT track_id FROM track_ratings WHERE user_id = $1 AND rating <= 2",
        )
        .bind(user_id)
        .fetch_all(&self.pool)
        .await
        .map_err(|error| RefreshError::Unavailable(error.to_string()))?;

        excluded.extend(played_or_starred);

        let mut excluded_ta: HashSet<(String, String)> = HashSet::new();
        if !excluded.is_empty() {
            let ids: Vec<Uuid> = excluded.iter().copied().collect();
            #[derive(sqlx::FromRow)]
            struct TitleArtistRow {
                title: String,
                primary_artist: String,
            }
            let rows = sqlx::query_as::<_, TitleArtistRow>(
                "SELECT t.title,
                        COALESCE(
                            (SELECT c.name FROM track_artist_credits c
                             WHERE c.track_id = t.id ORDER BY c.position ASC LIMIT 1),
                            ''
                        ) AS primary_artist
                 FROM tracks t
                 WHERE t.id = ANY($1)",
            )
            .bind(&ids)
            .fetch_all(&self.pool)
            .await
            .map_err(|error| RefreshError::Unavailable(error.to_string()))?;

            for row in rows {
                let nt = normalize_title(&row.title);
                let na = normalize_name(&row.primary_artist);
                if !nt.is_empty() && !na.is_empty() {
                    excluded_ta.insert((nt, na));
                }
            }
        }

        Ok((excluded, excluded_ta))
    }

    async fn load_radio_seeds(
        &self,
        user_id: Uuid,
        profile: &UserTasteProfile,
    ) -> Result<Vec<RadioSeed>, RefreshError> {
        let candidate_ids: Vec<Uuid> = profile
            .short_term
            .top_tracks
            .iter()
            .chain(profile.long_term.top_tracks.iter())
            .map(|t| t.track_id)
            .take(15)
            .collect();

        if candidate_ids.is_empty() {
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
            "SELECT t.id AS track_id,
                    t.title,
                    t.duration_ms,
                    COALESCE(
                        (SELECT c.name FROM track_artist_credits c
                         WHERE c.track_id = t.id ORDER BY c.position ASC LIMIT 1),
                        ''
                    ) AS primary_artist,
                    ts.external_id
             FROM tracks t
             JOIN track_sources ts ON ts.track_id = t.id
             WHERE t.id = ANY($1)
               AND ts.provider_id = $2
               AND ts.missing_at IS NULL
             ORDER BY t.created_at DESC",
        )
        .bind(&candidate_ids)
        .bind(YOUTUBE_MUSIC_PROVIDER_ID)
        .fetch_all(&self.pool)
        .await
        .map_err(|error| RefreshError::Unavailable(error.to_string()))?;

        let by_id: HashMap<Uuid, SeedRow> = rows.into_iter().map(|r| (r.track_id, r)).collect();
        let mut seeds = Vec::new();
        let _ = user_id;
        for id in candidate_ids {
            if let Some(row) = by_id.get(&id)
                && let Ok(source) = SourceIdentity::new(
                    crate::features::music_library::domain::ProviderId::new(
                        YOUTUBE_MUSIC_PROVIDER_ID.to_owned(),
                    )
                    .unwrap(),
                    crate::features::music_library::domain::SourceScope::Global,
                    row.external_id.clone(),
                )
            {
                seeds.push(RadioSeed {
                    source,
                    title: row.title.clone(),
                    artist: row.primary_artist.clone(),
                    duration_ms: row.duration_ms.and_then(|ms| u64::try_from(ms).ok()),
                    video_type: Some(VideoType::Atv),
                });
            }
        }
        Ok(seeds)
    }

    async fn load_unplayed_library_candidates(
        &self,
        _user_id: Uuid,
        profile: &UserTasteProfile,
        excluded_ids: &HashSet<Uuid>,
    ) -> Result<Vec<DiscoverCandidate>, RefreshError> {
        let artist_boosts: HashMap<String, f64> = profile
            .short_term
            .top_artists
            .iter()
            .chain(profile.long_term.top_artists.iter())
            .map(|a| (normalize_name(&a.artist_name), a.score))
            .collect();

        let excluded_vec: Vec<Uuid> = excluded_ids.iter().copied().collect();

        #[derive(sqlx::FromRow)]
        struct LibRow {
            id: Uuid,
            title: String,
            primary_artist: String,
            owned: bool,
        }

        let rows = sqlx::query_as::<_, LibRow>(
            "SELECT t.id,
                    t.title,
                    COALESCE(
                        (SELECT c.name FROM track_artist_credits c
                         WHERE c.track_id = t.id ORDER BY c.position ASC LIMIT 1),
                        ''
                    ) AS primary_artist,
                    EXISTS (
                        SELECT 1 FROM track_sources s
                        WHERE s.track_id = t.id
                          AND s.provider_id = $2
                          AND s.missing_at IS NULL
                    ) AS owned
             FROM tracks t
             WHERE NOT (t.id = ANY($1))
             ORDER BY owned DESC, t.created_at DESC, t.id ASC
             LIMIT 200",
        )
        .bind(&excluded_vec)
        .bind(LOCAL_PROVIDER_ID)
        .fetch_all(&self.pool)
        .await
        .map_err(|error| RefreshError::Unavailable(error.to_string()))?;

        Ok(rows
            .into_iter()
            .map(|row| {
                let artist_score = artist_boosts
                    .get(&normalize_name(&row.primary_artist))
                    .copied()
                    .unwrap_or(0.0);
                let owned_bonus = if row.owned { 1.0 } else { 0.0 };
                let tid = TrackId::from_uuid(row.id);
                DiscoverCandidate {
                    slot: CuratedSlot::Library(tid.clone()),
                    track_id: Some(tid),
                    external_id: None,
                    title: row.title,
                    primary_artist: row.primary_artist,
                    play_count: 0,
                    starred: false,
                    score: artist_score + owned_bonus,
                }
            })
            .collect())
    }

    async fn load_algotorial_personal_pool(
        &self,
        playlist: &ManagedPlaylist,
        profile: Option<&UserTasteProfile>,
    ) -> Result<Vec<AlgotorialCandidate>, RefreshError> {
        let mut artist_names: Vec<String> = Vec::new();
        if let Some(p) = profile {
            for a in p
                .short_term
                .top_artists
                .iter()
                .chain(p.long_term.top_artists.iter())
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
            "SELECT t.id,
                    t.title,
                    COALESCE(
                        (SELECT c.name FROM track_artist_credits c
                         WHERE c.track_id = t.id ORDER BY c.position ASC LIMIT 1),
                        ''
                    ) AS primary_artist,
                    ARRAY(SELECT g.name FROM track_genres g
                          WHERE g.track_id = t.id ORDER BY g.position ASC) AS genres,
                    EXISTS (
                        SELECT 1 FROM track_sources s
                        WHERE s.track_id = t.id
                          AND s.provider_id = $4
                          AND s.missing_at IS NULL
                    ) AS owned,
                    (
                        EXISTS (
                            SELECT 1 FROM track_play_stats ps
                            WHERE ps.user_id = $1 AND ps.track_id = t.id AND ps.play_count > 0
                        )
                        OR EXISTS (
                            SELECT 1 FROM track_favorites tf
                            WHERE tf.user_id = $1 AND tf.track_id = t.id
                        )
                    ) AS familiar
             FROM tracks t
             WHERE EXISTS (
                     SELECT 1 FROM track_artist_credits c
                     WHERE c.track_id = t.id
                       AND lower(regexp_replace(c.name, '[^[:alnum:]]+', ' ', 'g')) = ANY($2)
                 )
                 OR EXISTS (
                     SELECT 1 FROM track_genres g
                     WHERE g.track_id = t.id
                       AND g.name_normalized = ANY($3)
                 )
             ORDER BY owned DESC, t.created_at DESC, t.id ASC
             LIMIT 100",
        )
        .bind(playlist.owner_id)
        .bind(&artist_names)
        .bind(&tags)
        .bind(LOCAL_PROVIDER_ID)
        .fetch_all(&self.pool)
        .await
        .map_err(|error| RefreshError::Unavailable(error.to_string()))?;

        Ok(rows
            .into_iter()
            .map(|row| {
                let tid = TrackId::from_uuid(row.id);
                AlgotorialCandidate {
                    slot: CuratedSlot::Library(tid.clone()),
                    track_id: Some(tid),
                    external_id: None,
                    title: row.title,
                    primary_artist: row.primary_artist,
                    genres: row.genres,
                    owned: row.owned,
                    familiar: row.familiar,
                    editorial_rank: None,
                }
            })
            .collect())
    }
}

fn spec_max_tracks(spec: &serde_json::Value) -> usize {
    spec.get("max_tracks")
        .and_then(|v| v.as_u64())
        .and_then(|v| usize::try_from(v).ok())
        .filter(|v| *v > 0 && *v <= 500)
        .unwrap_or(DEFAULT_PLAYLIST_TRACKS)
}

fn spec_min_tracks(spec: &serde_json::Value, target: usize) -> usize {
    spec.get("min_tracks")
        .and_then(|v| v.as_u64())
        .and_then(|v| usize::try_from(v).ok())
        .filter(|v| *v > 0 && *v <= target)
        .unwrap_or_else(|| MIN_PLAYLIST_TRACKS.min(target))
}

#[cfg(test)]
mod tests {
    use std::collections::BTreeMap;

    use super::*;
    use crate::features::music_library::{
        domain::{ArtistCredit, ProviderId, SourceScope, TrackMetadata},
        taste::{ArtistAffinity, TasteSourceStats, TasteWindowSummary, TrackAffinity},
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
}
