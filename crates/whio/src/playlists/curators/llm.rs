//! Zero-hallucination LLM playlist curator (`PlaylistCuratorPort`) with bounded
//! tool turns, strict handle validation, quality gates, and deterministic
//! fallback.

use std::{collections::HashMap, sync::Arc};

use async_trait::async_trait;
use serde::Deserialize;
use serde_json::{Value, json};

use crate::library::catalogue::{CatalogueCandidate, CatalogueProvider};
use crate::llm::{
    client::LlmChatClient,
    types::{ChatMessage, ChatRequest, ToolChoice},
};
use crate::platform::request::{RequestContext, RequestId};
use crate::playlists::{
    curator::{
        CuratedCandidateRef, CurationError, CurationMetrics, CurationRequest, CurationResult,
        PlaylistCuratorPort,
    },
    managed::{ManagedPlaylistKind, editorial::EditorialCatalogue},
    quality_gates::{QualityCandidate, QualityGateConfig, QualityGateError, apply_quality_gates},
    taste::UserTasteProfile,
    tools::{PlaylistToolBackend, PlaylistToolSession, RegisteredCandidate},
};

pub struct LlmPlaylistCurator {
    llm: Arc<dyn LlmChatClient>,
    backend: Option<Arc<dyn PlaylistToolBackend>>,
    editorial: Option<Arc<dyn EditorialCatalogue>>,
    songs: Option<Arc<dyn CatalogueProvider>>,
    fallback: Option<Arc<dyn PlaylistCuratorPort>>,
    quality_gates: QualityGateConfig,
}

impl LlmPlaylistCurator {
    pub fn new(llm: Arc<dyn LlmChatClient>) -> Self {
        Self {
            llm,
            backend: None,
            editorial: None,
            songs: None,
            fallback: None,
            quality_gates: QualityGateConfig::default(),
        }
    }

    pub fn with_backend(mut self, backend: Arc<dyn PlaylistToolBackend>) -> Self {
        self.backend = Some(backend);
        self
    }

    pub fn with_editorial(mut self, editorial: Arc<dyn EditorialCatalogue>) -> Self {
        self.editorial = Some(editorial);
        self
    }

    pub fn with_songs(mut self, songs: Arc<dyn CatalogueProvider>) -> Self {
        self.songs = Some(songs);
        self
    }

    pub fn with_fallback(mut self, fallback: Arc<dyn PlaylistCuratorPort>) -> Self {
        self.fallback = Some(fallback);
        self
    }

    pub fn with_quality_gates(mut self, config: QualityGateConfig) -> Self {
        self.quality_gates = config;
        self
    }

    fn effective_quality_gates(&self, request: &CurationRequest) -> QualityGateConfig {
        let mut cfg = self.quality_gates;
        if request.target_tracks > 0 {
            cfg.target_tracks = request.target_tracks;
        }
        cfg.min_tracks = request.min_tracks.min(cfg.target_tracks);
        if request.kind == ManagedPlaylistKind::DiscoverWeekly {
            cfg.familiarity_ratio = Some((0.0, 0.0));
        } else if let Some(ratio) = request.familiarity_ratio {
            cfg.familiarity_ratio = Some(ratio);
        }
        cfg
    }
}

#[derive(Deserialize)]
struct FinalizeArgs {
    handles: Vec<String>,
    title: Option<String>,
    description: Option<String>,
    rationale: Option<Value>,
}

#[async_trait]
impl PlaylistCuratorPort for LlmPlaylistCurator {
    async fn curate(&self, request: &CurationRequest) -> Result<CurationResult, CurationError> {
        let mut session = PlaylistToolSession::new(
            request.user_id,
            request.taste_profile.clone(),
            self.backend.clone(),
            self.editorial.clone(),
            self.songs.clone(),
            RequestContext::new(RequestId::generate()),
        );
        let initial_crate_json = session.seed_initial_crate(request.initial_crate.clone());
        let initial_crate_compact = compact_tracks_lines(&initial_crate_json);
        let gate_cfg = self.effective_quality_gates(request);
        let tools = PlaylistToolSession::tool_definitions();

        let mut messages = vec![
            ChatMessage::system(build_system_prompt(request, &gate_cfg)),
            ChatMessage::user(
                json!({
                    "playlist_name": request.playlist_name,
                    "kind": request.kind.as_str(),
                    "prompt": request.prompt,
                    "target_tracks": gate_cfg.target_tracks,
                    "min_tracks": gate_cfg.min_tracks,
                    "taste_summary": compact_taste_summary(request.taste_profile.as_ref()),
                    "initial_crate": initial_crate_compact,
                })
                .to_string(),
            ),
        ];

        let mut metrics = CurationMetrics {
            llm_model: Some(self.llm.model().to_owned()),
            ..CurationMetrics::default()
        };
        let mut fallback_reason = "LLM exhausted turn budget without finalizing".to_owned();
        let max_turns = self.llm.max_turns().max(1);

        for turn in 0..max_turns {
            let final_turn = turn + 1 == max_turns && max_turns > 1;
            if final_turn && turn > 0 {
                messages.push(ChatMessage::user(
                    "This is your final turn. Call finalize_playlist now with the best registered c_XX handles from this session.",
                ));
            }
            let chat_req = ChatRequest {
                messages: messages.clone(),
                tools: tools.clone(),
                tool_choice: if final_turn {
                    Some(ToolChoice::Function("finalize_playlist".to_owned()))
                } else {
                    Some(ToolChoice::Auto)
                },
                max_tokens: Some(self.llm.max_tokens()),
                temperature: Some(0.4),
            };

            let response = match self.llm.complete(&chat_req).await {
                Ok(resp) => resp,
                Err(error) => {
                    fallback_reason = error.to_string();
                    tracing::warn!(
                        kind = request.kind.as_str(),
                        reason = %fallback_reason,
                        "LLM playlist curation errored; switching to deterministic fallback"
                    );
                    break;
                }
            };

            metrics.llm_model = Some(response.model.clone());
            metrics.llm_tokens_in = metrics
                .llm_tokens_in
                .saturating_add(response.usage.prompt_tokens);
            metrics.llm_tokens_out = metrics
                .llm_tokens_out
                .saturating_add(response.usage.completion_tokens);

            let tool_calls = response.message.tool_calls.clone();
            messages.push(response.message);

            if tool_calls.is_empty() {
                if turn + 1 < max_turns {
                    messages.push(ChatMessage::user(
                        "Use read tools if needed, then call `finalize_playlist` strictly with registered `c_XX` handles.",
                    ));
                    continue;
                }
                fallback_reason = "LLM finished without invoking finalize_playlist".to_owned();
                break;
            }

            let mut completed_result: Option<CurationResult> = None;

            for call in tool_calls {
                metrics.tool_calls_count = metrics.tool_calls_count.saturating_add(1);

                if call.name == "finalize_playlist" {
                    match serde_json::from_value::<FinalizeArgs>(call.arguments.clone()) {
                        Err(error) => {
                            messages.push(ChatMessage::tool_result(
                                call.id,
                                json!({
                                    "error": format!("invalid finalize_playlist arguments: {error}"),
                                })
                                .to_string(),
                            ));
                        }
                        Ok(parsed) => match session.registry.validate_handles(&parsed.handles) {
                            Err(rejected) => {
                                fallback_reason = format!(
                                    "LLM returned unregistered handles: {}",
                                    rejected.join(", ")
                                );
                                messages.push(ChatMessage::tool_result(
                                    call.id,
                                    json!({
                                        "error": "unknown or hallucinated track handles rejected; pass only registered `c_XX` handles from this session",
                                        "rejected": rejected,
                                        "registered_handles_count": session.registry.len(),
                                    })
                                    .to_string(),
                                ));
                            }
                            Ok(registered) => {
                                match run_quality_gates_on_registered(registered, &gate_cfg) {
                                    Ok(gated) => {
                                        completed_result = Some(CurationResult {
                                            title: clean_opt(parsed.title),
                                            description: clean_opt(parsed.description),
                                            selected: gated.selected,
                                            provider_candidates: gated.provider_candidates,
                                            metrics: metrics.clone(),
                                            rationale: json!({
                                                "mode": "llm_curated",
                                                "model_rationale": parsed.rationale,
                                                "duplicates_removed": gated.duplicates_removed,
                                                "artist_cap_removed": gated.artist_cap_removed,
                                            }),
                                        });
                                        break;
                                    }
                                    Err(QualityGateError::TooFewTracks(err)) => {
                                        let found = err.found;
                                        let min = err.min;
                                        fallback_reason = format!(
                                            "finalize_playlist produced only {found} tracks after quality gates (minimum {min})"
                                        );
                                        messages.push(ChatMessage::tool_result(
                                            call.id,
                                            json!({
                                                "error": format!("only {found} unique valid tracks survived quality gates (minimum {min})"),
                                                "hint": "discover additional candidates via read tools and call finalize_playlist again",
                                            })
                                            .to_string(),
                                        ));
                                    }
                                }
                            }
                        },
                    }
                } else {
                    let output = session.execute_read_tool(&call.name, &call.arguments).await;
                    messages.push(ChatMessage::tool_result(
                        call.id,
                        compact_tool_output(&output),
                    ));
                }
            }

            if let Some(result) = completed_result {
                return Ok(result);
            }
        }

        // Deterministic fallback
        metrics.degraded_to_fallback = true;
        if let Some(fallback) = &self.fallback
            && let Ok(mut fb_res) = fallback.curate(request).await
        {
            fb_res.metrics = CurationMetrics {
                llm_model: metrics.llm_model.or(fb_res.metrics.llm_model),
                llm_tokens_in: metrics.llm_tokens_in,
                llm_tokens_out: metrics.llm_tokens_out,
                tool_calls_count: metrics.tool_calls_count,
                degraded_to_fallback: true,
            };
            return Ok(fb_res);
        }

        let all_candidates: Vec<RegisteredCandidate> = session
            .registry
            .handles()
            .iter()
            .filter_map(|h| session.registry.get(h).cloned())
            .collect();

        match run_quality_gates_on_registered(all_candidates, &gate_cfg) {
            Ok(gated) => Ok(CurationResult {
                title: None,
                description: None,
                selected: gated.selected,
                provider_candidates: gated.provider_candidates,
                metrics,
                rationale: json!({
                    "mode": "degraded_fallback",
                    "reason": fallback_reason,
                    "duplicates_removed": gated.duplicates_removed,
                    "artist_cap_removed": gated.artist_cap_removed,
                }),
            }),
            Err(QualityGateError::TooFewTracks(err)) => Err(CurationError::TooFewTracks {
                found: err.found,
                min: err.min,
            }),
        }
    }
}

struct GatedSelection {
    selected: Vec<CuratedCandidateRef>,
    provider_candidates: HashMap<String, CatalogueCandidate>,
    duplicates_removed: usize,
    artist_cap_removed: usize,
}

fn run_quality_gates_on_registered(
    registered: Vec<RegisteredCandidate>,
    config: &QualityGateConfig,
) -> Result<GatedSelection, QualityGateError> {
    let qc: Vec<QualityCandidate<RegisteredCandidate>> = registered
        .into_iter()
        .map(|entry| QualityCandidate {
            track_id: entry.reference.track_id.clone(),
            external_id: entry.reference.external_id.clone(),
            title: entry.reference.title.clone(),
            primary_artist: entry.reference.primary_artist.clone(),
            familiar: entry.reference.familiar,
            pinned: false,
            payload: entry,
        })
        .collect();

    let out = apply_quality_gates(qc, config)?;
    let mut selected = Vec::with_capacity(out.items.len());
    let mut provider_candidates = HashMap::new();
    for item in out.items {
        let handle = item.payload.reference.handle.clone();
        selected.push(item.payload.reference);
        if let Some(cand) = item.payload.provider_candidate {
            provider_candidates.insert(handle, cand);
        }
    }
    Ok(GatedSelection {
        selected,
        provider_candidates,
        duplicates_removed: out.report.duplicates_removed,
        artist_cap_removed: out.report.artist_cap_removed,
    })
}

fn format_compact_track(item: &Value) -> Option<String> {
    let obj = item.as_object()?;
    let handle = obj.get("handle")?.as_str()?;
    let title = obj.get("title").and_then(Value::as_str).unwrap_or("");
    let artist = obj.get("artist").and_then(Value::as_str).unwrap_or("");
    let familiar = obj
        .get("familiar")
        .and_then(Value::as_bool)
        .unwrap_or(false);
    let flag = if familiar { "F" } else { "N" };
    Some(format!("{handle}|{title}|{artist}|{flag}"))
}

fn compact_tracks_lines(items: &[Value]) -> Vec<String> {
    items.iter().filter_map(format_compact_track).collect()
}

fn compact_tool_output(output: &Value) -> String {
    let Some(obj) = output.as_object() else {
        return output.to_string();
    };
    let Some(Value::Array(tracks)) = obj.get("tracks") else {
        return output.to_string();
    };
    if tracks
        .iter()
        .any(|item| format_compact_track(item).is_none())
    {
        return output.to_string();
    }
    let mut compacted = obj.clone();
    compacted.insert("tracks".to_owned(), json!(compact_tracks_lines(tracks)));
    Value::Object(compacted).to_string()
}

fn clean_opt(value: Option<String>) -> Option<String> {
    value.map(|s| s.trim().to_owned()).filter(|s| !s.is_empty())
}

fn build_system_prompt(request: &CurationRequest, gate: &QualityGateConfig) -> String {
    let novelty_rule = if request.kind == ManagedPlaylistKind::DiscoverWeekly {
        "Every selected track MUST be unfamiliar discovery (`N`). "
    } else {
        ""
    };
    let obscurity_rule = if request.obscurity_level >= 0.80 {
        "Obscurity preference is high: prioritize genuinely unfamiliar artists NOT in the user's short_term_artists or long_term_artists lists. Prefer `ytm_search_playlists` with `scope: \"community\"` (queries like 'underrated <vibe>' or 'if you like <artist>') plus `ytm_fetch_playlist_tracks` over Watch Radio, which leans mainstream. Stick to established indie/underground acts rather than random amateur uploads. "
    } else {
        "Focus on cohesive, well-regarded, established artists (mainstream, indie darlings, and respected mid-tier acts) that genuinely fit the user's taste. Avoid random, ultra-obscure, or unknown amateur artists. "
    };
    format!(
        "You are Whio's music curator for a `{}` playlist. Aim for the full target of {} tracks (minimum {}) from this session's candidate crate or live read-only tools — do not stop early on a small initial_crate. \
         {novelty_rule}\
         {obscurity_rule}\
         Track entries in initial_crate and tool results use compact `handle|title|artist|F|N` strings (`F`=familiar, `N`=new discovery). \
         Use initial_crate first, and proactively batch read-tool calls (`ytm_watch_radio`, `ytm_search_tracks`, and `ytm_search_playlists` using `scope: \"featured\"` for popular/curated/seasonal mixes or `scope: \"community\"` for cohesive vibe matching + `ytm_fetch_playlist_tracks`) in parallel across 1-2 turns to bring in fresh tracks (`N`) from adjacent artists and varied eras outside the user's existing library, then call finalize_playlist promptly. \
         Keep any `description` short and plain (5-12 words, e.g. 'Radiohead, The Strokes, Jeff Buckley and more.' or 'Soft acoustic and mellow indie for winding down.'). Never write poetic prose, metaphors, or em-dashes. \
         CRITICAL: You MUST commit ONLY via `finalize_playlist` passing opaque candidate handles (`c_01`, `c_02`, ...). \
         Never invent handles or pass raw track titles. Limit to at most {} tracks per artist and avoid consecutive tracks by the same artist.",
        request.kind.as_str(),
        gate.target_tracks,
        gate.min_tracks,
        gate.max_per_artist
    )
}

fn compact_taste_summary(profile: Option<&UserTasteProfile>) -> Value {
    let Some(p) = profile else {
        return json!({ "available": false });
    };
    json!({
        "available": true,
        "cold_start": p.source_stats.cold_start,
        "short_term_artists": p.short_term.top_artists.iter().take(8).map(|a| &a.artist_name).collect::<Vec<_>>(),
        "long_term_artists": p.long_term.top_artists.iter().take(8).map(|a| &a.artist_name).collect::<Vec<_>>(),
        "top_genres": p.short_term.top_genres.iter().take(6).map(|g| &g.genre).collect::<Vec<_>>(),
        "clusters": p.clusters_json,
    })
}

#[cfg(test)]
mod tests {
    use std::sync::{
        Mutex,
        atomic::{AtomicUsize, Ordering},
    };

    use uuid::Uuid;

    use super::*;
    use crate::library::domain::TrackId;
    use crate::llm::types::{ChatResponse, LlmError, TokenUsage, ToolCall};

    struct SequenceLlm {
        responses: Vec<Result<ChatResponse, LlmError>>,
        calls: AtomicUsize,
        requests: Mutex<Vec<ChatRequest>>,
        max_turns: u32,
    }

    impl SequenceLlm {
        fn new(max_turns: u32, responses: Vec<Result<ChatResponse, LlmError>>) -> Self {
            Self {
                responses,
                calls: AtomicUsize::new(0),
                requests: Mutex::new(Vec::new()),
                max_turns,
            }
        }
    }

    #[async_trait]
    impl LlmChatClient for SequenceLlm {
        async fn complete(&self, request: &ChatRequest) -> Result<ChatResponse, LlmError> {
            self.requests.lock().unwrap().push(request.clone());
            let idx = self.calls.fetch_add(1, Ordering::SeqCst);
            self.responses.get(idx).cloned().unwrap_or_else(|| {
                Err(LlmError::BudgetExceeded {
                    reason: "no scripted response".to_owned(),
                })
            })
        }

        fn model(&self) -> &str {
            "mock-curator-llm"
        }

        fn max_turns(&self) -> u32 {
            self.max_turns
        }

        fn max_tokens(&self) -> u32 {
            2048
        }
    }

    fn candidate(idx: u128, artist: &str, familiar: bool) -> CuratedCandidateRef {
        CuratedCandidateRef {
            handle: String::new(),
            track_id: Some(TrackId::from_uuid(Uuid::from_u128(idx))),
            external_id: None,
            title: format!("Track {idx}"),
            primary_artist: artist.to_owned(),
            familiar,
        }
    }

    fn sample_request(count: usize) -> CurationRequest {
        CurationRequest {
            user_id: Uuid::from_u128(1),
            playlist_name: "Discover Weekly".to_owned(),
            kind: ManagedPlaylistKind::DiscoverWeekly,
            prompt: None,
            target_tracks: 5,
            min_tracks: 3,
            familiarity_ratio: None,
            obscurity_level: 0.5,
            taste_profile: None,
            initial_crate: (1..=count)
                .map(|i| candidate(i as u128, &format!("Artist {i}"), false))
                .collect(),
        }
    }

    fn tool_response(calls: Vec<ToolCall>, in_tok: u32, out_tok: u32) -> ChatResponse {
        ChatResponse {
            model: "mock-curator-llm".to_owned(),
            message: ChatMessage::assistant(None, calls),
            finish_reason: Some("tool_calls".to_owned()),
            usage: TokenUsage {
                prompt_tokens: in_tok,
                completion_tokens: out_tok,
                total_tokens: in_tok + out_tok,
            },
        }
    }

    #[tokio::test]
    async fn rejects_hallucinated_handles_and_accepts_corrected_turn() {
        let llm = Arc::new(SequenceLlm::new(
            4,
            vec![
                // Turn 1: hallucinated handle c_999 and raw track title
                Ok(tool_response(
                    vec![ToolCall {
                        id: "tc_bad".to_owned(),
                        name: "finalize_playlist".to_owned(),
                        arguments: json!({
                            "handles": ["c_01", "c_999", "Bohemian Rhapsody"]
                        }),
                        extra_content: None,
                    }],
                    100,
                    20,
                )),
                // Turn 2: valid registered handles
                Ok(tool_response(
                    vec![ToolCall {
                        id: "tc_ok".to_owned(),
                        name: "finalize_playlist".to_owned(),
                        arguments: json!({
                            "handles": ["c_01", "c_02", "c_03", "c_04"],
                            "rationale": "diverse indie discovery"
                        }),
                        extra_content: None,
                    }],
                    150,
                    30,
                )),
            ],
        ));

        let curator = LlmPlaylistCurator::new(llm.clone());
        let res = curator.curate(&sample_request(6)).await.unwrap();

        assert!(!res.metrics.degraded_to_fallback);
        assert_eq!(res.metrics.llm_tokens_in, 250);
        assert_eq!(res.metrics.llm_tokens_out, 50);
        assert_eq!(res.metrics.tool_calls_count, 2);
        assert_eq!(res.selected.len(), 4);
        assert_eq!(
            res.selected[0].track_id,
            Some(TrackId::from_uuid(Uuid::from_u128(1)))
        );

        // Confirm second turn saw rejection feedback in tool message
        let reqs = llm.requests.lock().unwrap();
        let tool_feedback = reqs[1]
            .messages
            .iter()
            .filter_map(|m| m.content.as_deref())
            .find(|c| c.contains("c_999"))
            .expect("tool feedback listing rejected handle");
        assert!(tool_feedback.contains("Bohemian Rhapsody"));
    }

    #[tokio::test]
    async fn persistent_hallucination_or_timeout_falls_back_cleanly() {
        let bad_only = Arc::new(SequenceLlm::new(
            2,
            vec![
                Ok(tool_response(
                    vec![ToolCall {
                        id: "tc_1".to_owned(),
                        name: "finalize_playlist".to_owned(),
                        arguments: json!({ "handles": ["c_999"] }),
                        extra_content: None,
                    }],
                    40,
                    10,
                )),
                Ok(tool_response(
                    vec![ToolCall {
                        id: "tc_2".to_owned(),
                        name: "finalize_playlist".to_owned(),
                        arguments: json!({ "handles": ["Fake Title"] }),
                        extra_content: None,
                    }],
                    50,
                    10,
                )),
            ],
        ));

        let curator = LlmPlaylistCurator::new(bad_only);
        let res = curator.curate(&sample_request(5)).await.unwrap();
        assert!(res.metrics.degraded_to_fallback);
        assert_eq!(res.selected.len(), 5);

        let timeout_llm = Arc::new(SequenceLlm::new(3, vec![Err(LlmError::Timeout)]));
        let timeout_curator = LlmPlaylistCurator::new(timeout_llm);
        let timeout_res = timeout_curator.curate(&sample_request(5)).await.unwrap();
        assert!(timeout_res.metrics.degraded_to_fallback);
        assert_eq!(timeout_res.selected.len(), 5);
    }

    #[test]
    fn compacts_track_arrays_and_preserves_errors() {
        let track_payload = json!({
            "window": "short_term",
            "tracks": [
                {
                    "handle": "c_01",
                    "title": "Take a Bite",
                    "artist": "beabadoobee",
                    "familiar": true,
                    "genres": ["indie"],
                    "play_count": 12
                },
                {
                    "handle": "c_02",
                    "title": "vampire",
                    "artist": "Olivia Rodrigo",
                    "familiar": false
                }
            ]
        });
        let compacted: Value = serde_json::from_str(&compact_tool_output(&track_payload)).unwrap();
        assert_eq!(compacted["window"], json!("short_term"));
        assert_eq!(
            compacted["tracks"],
            json!([
                "c_01|Take a Bite|beabadoobee|F",
                "c_02|vampire|Olivia Rodrigo|N"
            ])
        );

        let err_payload = json!({ "error": "boom" });
        assert_eq!(compact_tool_output(&err_payload), err_payload.to_string());
    }

    #[test]
    fn effective_quality_gates_applies_request_familiarity_and_discover_override() {
        let llm = Arc::new(SequenceLlm::new(1, Vec::new()));
        let curator = LlmPlaylistCurator::new(llm);

        let mut daily_req = sample_request(5);
        daily_req.kind = ManagedPlaylistKind::DailyMix;
        daily_req.familiarity_ratio = Some((0.25, 0.55));
        let daily_gates = curator.effective_quality_gates(&daily_req);
        assert_eq!(daily_gates.familiarity_ratio, Some((0.25, 0.55)));

        let mut dw_req = sample_request(5);
        dw_req.kind = ManagedPlaylistKind::DiscoverWeekly;
        dw_req.familiarity_ratio = Some((0.25, 0.55));
        let dw_gates = curator.effective_quality_gates(&dw_req);
        assert_eq!(dw_gates.familiarity_ratio, Some((0.0, 0.0)));
    }

    #[test]
    fn system_prompt_adds_community_mining_guidance_at_high_obscurity() {
        let mut req = sample_request(5);
        let gate = QualityGateConfig::default();

        req.obscurity_level = 0.85;
        let high_prompt = build_system_prompt(&req, &gate);
        assert!(high_prompt.contains("Obscurity preference is high"));
        assert!(high_prompt.contains("scope: \"community\""));
        assert!(high_prompt.contains("ytm_fetch_playlist_tracks"));
        assert!(high_prompt.contains("established indie/underground acts"));

        for balanced in [0.50, 0.65] {
            req.obscurity_level = balanced;
            let prompt = build_system_prompt(&req, &gate);
            assert!(prompt.contains("well-regarded, established artists"));
            assert!(!prompt.contains("Obscurity preference is high"));
        }
    }
}
