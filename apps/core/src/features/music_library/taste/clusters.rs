//! Weekly artist/vibe taste cluster synthesis.
//!
//! Uses a configured `LlmChatClient` (bounded by `max_turns`) to group the
//! user's top artists into 3–6 distinct, non-overlapping listening clusters, and
//! falls back deterministically by genre, listening time-bucket, and affinity
//! score when LLM is disabled, errors, or returns invalid artists.

use std::collections::{BTreeMap, HashMap, HashSet};

use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use uuid::Uuid;

use crate::{
    features::managed_playlists::studio_match::normalize_name,
    integrations::llm::{
        client::LlmChatClient,
        types::{ChatMessage, ChatRequest, ToolChoice, ToolDefinition},
    },
};

use super::domain::{TimeBucketKey, UserTasteProfile};

pub const MIN_CLUSTERS: usize = 3;
pub const MAX_CLUSTERS: usize = 6;
const MAX_CLUSTER_ARTISTS: usize = 30;
const MAX_CLUSTER_SEEDS: usize = 5;

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct TasteCluster {
    pub id: String,
    pub name: String,
    pub vibe_tags: Vec<String>,
    pub artists: Vec<String>,
    pub seed_track_ids: Vec<Uuid>,
}

#[derive(Debug, Clone)]
struct ArtistSummary {
    display_name: String,
    norm_name: String,
    score: f64,
    genres: Vec<String>,
    dominant_bucket: Option<TimeBucketKey>,
    track_ids: Vec<Uuid>,
}

/// Pure, deterministic 3–6 non-overlapping artist clustering using genres,
/// listening time-buckets, and affinity score strata.
pub fn cluster_deterministic(
    profile: &UserTasteProfile,
    track_genres: &HashMap<Uuid, Vec<String>>,
) -> Vec<TasteCluster> {
    let summaries = collect_artist_summaries(profile, track_genres);
    if summaries.is_empty() {
        return Vec::new();
    }

    if summaries.len() < MIN_CLUSTERS {
        return summaries
            .into_iter()
            .enumerate()
            .map(|(idx, artist)| {
                let mut vibe_tags = artist.genres.clone();
                if vibe_tags.is_empty()
                    && let Some(bucket) = artist.dominant_bucket
                {
                    vibe_tags.push(bucket.as_str().to_owned());
                }
                TasteCluster {
                    id: format!("cluster_{}", idx + 1),
                    name: format!("{} Mix", artist.display_name),
                    vibe_tags,
                    artists: vec![artist.display_name],
                    seed_track_ids: artist
                        .track_ids
                        .into_iter()
                        .take(MAX_CLUSTER_SEEDS)
                        .collect(),
                }
            })
            .collect();
    }

    // Group artists by primary genre or dominant listening time-bucket.
    #[derive(Clone)]
    struct Group {
        label: String,
        tags: Vec<String>,
        members: Vec<ArtistSummary>,
    }

    let mut by_key: BTreeMap<String, Group> = BTreeMap::new();
    for artist in summaries {
        let (key, label, tag) = if let Some(genre) = artist.genres.first() {
            let trimmed = genre.trim();
            (
                format!("genre:{}", normalize_name(trimmed)),
                trimmed.to_owned(),
                trimmed.to_owned(),
            )
        } else if let Some(bucket) = artist.dominant_bucket {
            let label = bucket_display_label(bucket);
            (
                format!("bucket:{}", bucket.as_str()),
                label,
                bucket.as_str().to_owned(),
            )
        } else {
            (
                "general".to_owned(),
                "Personal Rotation".to_owned(),
                "favorites".to_owned(),
            )
        };

        let entry = by_key.entry(key).or_insert_with(|| Group {
            label,
            tags: Vec::new(),
            members: Vec::new(),
        });
        if !tag.is_empty() && !entry.tags.iter().any(|t| t.eq_ignore_ascii_case(&tag)) {
            entry.tags.push(tag);
        }
        entry.members.push(artist);
    }

    let mut groups: Vec<Group> = by_key.into_values().collect();
    groups.sort_by(|a, b| {
        let score_a: f64 = a.members.iter().map(|m| m.score).sum();
        let score_b: f64 = b.members.iter().map(|m| m.score).sum();
        score_b
            .total_cmp(&score_a)
            .then_with(|| a.label.cmp(&b.label))
    });

    // Collapse excess groups into the smallest groups down to MAX_CLUSTERS (6).
    while groups.len() > MAX_CLUSTERS {
        let tail = groups.pop().expect("len > MAX_CLUSTERS");
        let Some(target) = groups.last_mut() else {
            break;
        };
        for tag in tail.tags {
            if !target.tags.iter().any(|t| t.eq_ignore_ascii_case(&tag)) && target.tags.len() < 4 {
                target.tags.push(tag);
            }
        }
        target.members.extend(tail.members);
    }

    // Split largest groups until at least MIN_CLUSTERS (3) clusters exist
    // (bounded by available distinct artists).
    let mut split_counter = 1_usize;
    while groups.len() < MIN_CLUSTERS {
        let Some((idx, _)) = groups
            .iter()
            .enumerate()
            .filter(|(_, g)| g.members.len() > 1)
            .max_by_key(|(_, g)| g.members.len())
        else {
            break;
        };

        let mid = groups[idx].members.len() / 2;
        let split_members = groups[idx].members.split_off(mid.max(1));
        let mut tags = Vec::new();
        for m in &split_members {
            for g in &m.genres {
                if !tags.iter().any(|t: &String| t.eq_ignore_ascii_case(g)) && tags.len() < 3 {
                    tags.push(g.clone());
                }
            }
        }
        if tags.is_empty() {
            if let Some(bucket) = split_members.iter().find_map(|m| m.dominant_bucket) {
                tags.push(bucket.as_str().to_owned());
            } else {
                tags.push("discovery".to_owned());
            }
        }
        let label = if let Some(first_genre) = tags.first().filter(|t| !t.contains('_')) {
            first_genre.clone()
        } else if let Some(first_artist) = split_members.first() {
            format!("{} & More", first_artist.display_name)
        } else {
            format!("Rotation {split_counter}")
        };
        split_counter += 1;
        groups.push(Group {
            label,
            tags,
            members: split_members,
        });
    }

    groups
        .into_iter()
        .enumerate()
        .map(|(idx, group)| {
            let mut seen_seeds = HashSet::new();
            let mut seed_track_ids = Vec::new();
            let mut artists = Vec::with_capacity(group.members.len());
            for member in group.members {
                artists.push(member.display_name);
                for tid in member.track_ids {
                    if seed_track_ids.len() < MAX_CLUSTER_SEEDS && seen_seeds.insert(tid) {
                        seed_track_ids.push(tid);
                    }
                }
            }

            let name =
                if group.label.to_ascii_lowercase().ends_with("mix") || group.label.contains('&') {
                    group.label
                } else {
                    format!("{} Mix", group.label)
                };

            TasteCluster {
                id: format!("cluster_{}", idx + 1),
                name,
                vibe_tags: group.tags,
                artists,
                seed_track_ids,
            }
        })
        .collect()
}

/// Synthesizes 3–6 weekly artist/vibe clusters using `llm` when available,
/// falling back cleanly to `cluster_deterministic` on any LLM error, budget
/// exhaustion, or invalid/overlapping output.
pub async fn synthesize_clusters(
    profile: &UserTasteProfile,
    track_genres: &HashMap<Uuid, Vec<String>>,
    llm: Option<&dyn LlmChatClient>,
) -> Vec<TasteCluster> {
    let summaries = collect_artist_summaries(profile, track_genres);
    if summaries.len() < MIN_CLUSTERS {
        return cluster_deterministic(profile, track_genres);
    }

    let Some(client) = llm else {
        return cluster_deterministic(profile, track_genres);
    };

    let by_norm: HashMap<String, ArtistSummary> = summaries
        .iter()
        .map(|s| (s.norm_name.clone(), s.clone()))
        .collect();

    let tool = ToolDefinition {
        name: "submit_taste_clusters".to_owned(),
        description: "Submit 3 to 6 distinct, non-overlapping weekly artist taste clusters."
            .to_owned(),
        parameters: json!({
            "type": "object",
            "properties": {
                "clusters": {
                    "type": "array",
                    "minItems": MIN_CLUSTERS,
                    "maxItems": MAX_CLUSTERS,
                    "items": {
                        "type": "object",
                        "properties": {
                            "name": { "type": "string" },
                            "vibe_tags": { "type": "array", "items": { "type": "string" } },
                            "artists": { "type": "array", "items": { "type": "string" } }
                        },
                        "required": ["name", "vibe_tags", "artists"]
                    }
                }
            },
            "required": ["clusters"]
        }),
    };

    let artist_lines: Vec<Value> = summaries
        .iter()
        .map(|s| {
            json!({
                "artist": s.display_name,
                "score": (s.score * 100.0).round() / 100.0,
                "genres": s.genres,
                "time_bucket": s.dominant_bucket.map(|b| b.as_str()),
            })
        })
        .collect();

    let mut messages = vec![
        ChatMessage::system(
            "Group the user's top artists into 3 to 6 distinct, non-overlapping weekly vibe clusters. \
             Every artist name MUST match one from the supplied list verbatim, and no artist may appear in more than one cluster. \
             Always commit via `submit_taste_clusters`.",
        ),
        ChatMessage::user(
            json!({
                "artists": artist_lines,
                "required_clusters": "3..=6",
            })
            .to_string(),
        ),
    ];

    let max_turns = client.max_turns().clamp(1, 2);
    for turn in 0..max_turns {
        let req = ChatRequest {
            messages: messages.clone(),
            tools: vec![tool.clone()],
            tool_choice: if turn == 0 {
                Some(ToolChoice::Function("submit_taste_clusters".to_owned()))
            } else {
                Some(ToolChoice::Auto)
            },
            max_tokens: Some(client.max_tokens().min(1200)),
            temperature: Some(0.2),
        };

        let response = match client.complete(&req).await {
            Ok(resp) => resp,
            Err(error) => {
                tracing::warn!(%error, "LLM cluster synthesis failed; using deterministic fallback");
                return cluster_deterministic(profile, track_genres);
            }
        };

        messages.push(response.message.clone());

        let Some(call) = response
            .message
            .tool_calls
            .iter()
            .find(|c| c.name == "submit_taste_clusters")
        else {
            if turn + 1 < max_turns {
                messages.push(ChatMessage::user(
                    "Please invoke `submit_taste_clusters` with 3 to 6 non-overlapping artist clusters.",
                ));
                continue;
            }
            return cluster_deterministic(profile, track_genres);
        };

        match validate_llm_clusters(&call.arguments, &by_norm) {
            Ok(clusters) => return clusters,
            Err(reason) => {
                if turn + 1 < max_turns {
                    messages.push(ChatMessage::tool_result(
                        call.id.clone(),
                        json!({ "error": reason }).to_string(),
                    ));
                    continue;
                }
                tracing::warn!(
                    %reason,
                    "LLM cluster synthesis produced invalid clusters; using deterministic fallback"
                );
                return cluster_deterministic(profile, track_genres);
            }
        }
    }

    cluster_deterministic(profile, track_genres)
}

#[derive(Deserialize)]
struct SubmitClustersArgs {
    clusters: Vec<RawLlmCluster>,
}

#[derive(Deserialize)]
struct RawLlmCluster {
    name: String,
    #[serde(default)]
    vibe_tags: Vec<String>,
    artists: Vec<String>,
}

fn validate_llm_clusters(
    args: &Value,
    known_by_norm: &HashMap<String, ArtistSummary>,
) -> Result<Vec<TasteCluster>, String> {
    let parsed: SubmitClustersArgs = serde_json::from_value(args.clone())
        .map_err(|e| format!("invalid submit_taste_clusters arguments: {e}"))?;

    let mut seen_artists: HashSet<String> = HashSet::new();
    let mut validated: Vec<TasteCluster> = Vec::new();

    for raw in parsed.clusters {
        let name = raw.name.trim().to_owned();
        if name.is_empty() {
            continue;
        }
        let mut cluster_artists = Vec::new();
        let mut seed_track_ids = Vec::new();
        let mut seen_seeds = HashSet::new();

        for raw_artist in raw.artists {
            let norm = normalize_name(&raw_artist);
            if norm.is_empty() || !seen_artists.insert(norm.clone()) {
                continue;
            }
            let Some(summary) = known_by_norm.get(&norm) else {
                continue;
            };
            cluster_artists.push(summary.display_name.clone());
            for &tid in &summary.track_ids {
                if seed_track_ids.len() < MAX_CLUSTER_SEEDS && seen_seeds.insert(tid) {
                    seed_track_ids.push(tid);
                }
            }
        }

        if cluster_artists.is_empty() {
            continue;
        }

        let vibe_tags: Vec<String> = raw
            .vibe_tags
            .into_iter()
            .map(|t| t.trim().to_owned())
            .filter(|t| !t.is_empty())
            .take(5)
            .collect();

        validated.push(TasteCluster {
            id: format!("cluster_{}", validated.len() + 1),
            name,
            vibe_tags,
            artists: cluster_artists,
            seed_track_ids,
        });
    }

    if !(MIN_CLUSTERS..=MAX_CLUSTERS).contains(&validated.len()) {
        return Err(format!(
            "expected between {MIN_CLUSTERS} and {MAX_CLUSTERS} non-empty non-overlapping clusters, got {}",
            validated.len()
        ));
    }

    Ok(validated)
}

fn collect_artist_summaries(
    profile: &UserTasteProfile,
    track_genres: &HashMap<Uuid, Vec<String>>,
) -> Vec<ArtistSummary> {
    let excluded: HashSet<Uuid> = profile
        .cooldown_track_ids
        .iter()
        .chain(profile.suppressed_track_ids.iter())
        .copied()
        .collect();

    #[derive(Default)]
    struct Acc {
        display_name: String,
        score: f64,
        genre_weights: HashMap<String, f64>,
        bucket_weights: HashMap<TimeBucketKey, f64>,
        tracks: Vec<(Uuid, f64)>,
        seen_tracks: HashSet<Uuid>,
    }

    let mut by_norm: HashMap<String, Acc> = HashMap::new();

    for (weight, affinity) in profile
        .short_term
        .top_artists
        .iter()
        .map(|a| (1.0, a))
        .chain(profile.long_term.top_artists.iter().map(|a| (0.5, a)))
    {
        let norm = normalize_name(&affinity.artist_name);
        if norm.is_empty() {
            continue;
        }
        let acc = by_norm.entry(norm).or_default();
        if acc.display_name.is_empty() {
            acc.display_name = affinity.artist_name.trim().to_owned();
        }
        acc.score += affinity.score * weight;
    }

    for (weight, track) in profile
        .short_term
        .top_tracks
        .iter()
        .map(|t| (1.0, t))
        .chain(profile.long_term.top_tracks.iter().map(|t| (0.5, t)))
    {
        if excluded.contains(&track.track_id) {
            continue;
        }
        let norm = normalize_name(&track.primary_artist);
        if norm.is_empty() {
            continue;
        }
        let acc = by_norm.entry(norm).or_default();
        if acc.display_name.is_empty() {
            acc.display_name = track.primary_artist.trim().to_owned();
        }
        if acc.score == 0.0 {
            acc.score += track.score * weight;
        }
        if acc.seen_tracks.insert(track.track_id) {
            acc.tracks.push((track.track_id, track.score * weight));
        }
        if let Some(genres) = track_genres.get(&track.track_id) {
            for genre in genres {
                let g = genre.trim();
                if !g.is_empty() {
                    *acc.genre_weights.entry(g.to_owned()).or_insert(0.0) += track.score * weight;
                }
            }
        }
    }

    for (&bucket, summary) in &profile.time_buckets {
        for artist in &summary.top_artists {
            let norm = normalize_name(&artist.artist_name);
            if let Some(acc) = by_norm.get_mut(&norm) {
                *acc.bucket_weights.entry(bucket).or_insert(0.0) += artist.score;
            }
        }
    }

    let mut out: Vec<ArtistSummary> = by_norm
        .into_iter()
        .map(|(norm_name, mut acc)| {
            acc.tracks
                .sort_by(|a, b| b.1.total_cmp(&a.1).then_with(|| a.0.cmp(&b.0)));

            let mut genres: Vec<(String, f64)> = acc.genre_weights.into_iter().collect();
            genres.sort_by(|a, b| b.1.total_cmp(&a.1).then_with(|| a.0.cmp(&b.0)));
            let top_genres = genres.into_iter().map(|(g, _)| g).take(3).collect();

            let dominant_bucket = acc
                .bucket_weights
                .into_iter()
                .max_by(|a, b| a.1.total_cmp(&b.1).then_with(|| a.0.cmp(&b.0)))
                .map(|(b, _)| b);

            ArtistSummary {
                display_name: acc.display_name,
                norm_name,
                score: acc.score,
                genres: top_genres,
                dominant_bucket,
                track_ids: acc.tracks.into_iter().map(|(id, _)| id).collect(),
            }
        })
        .collect();

    out.sort_by(|a, b| {
        b.score
            .total_cmp(&a.score)
            .then_with(|| a.norm_name.cmp(&b.norm_name))
    });
    out.truncate(MAX_CLUSTER_ARTISTS);
    out
}

fn bucket_display_label(bucket: TimeBucketKey) -> String {
    match bucket {
        TimeBucketKey::WeekdayMorning => "Weekday Morning".to_owned(),
        TimeBucketKey::WeekdayAfternoon => "Weekday Afternoon".to_owned(),
        TimeBucketKey::WeekdayEvening => "Weekday Evening".to_owned(),
        TimeBucketKey::WeekdayLateNight => "Weekday Late Night".to_owned(),
        TimeBucketKey::WeekendMorning => "Weekend Morning".to_owned(),
        TimeBucketKey::WeekendAfternoon => "Weekend Afternoon".to_owned(),
        TimeBucketKey::WeekendEvening => "Weekend Evening".to_owned(),
        TimeBucketKey::WeekendLateNight => "Weekend Late Night".to_owned(),
    }
}

#[cfg(test)]
mod tests {
    use std::sync::atomic::{AtomicUsize, Ordering};

    use async_trait::async_trait;
    use chrono::Utc;

    use super::*;
    use crate::{
        features::music_library::taste::{
            ArtistAffinity, TasteSourceStats, TasteWindowSummary, TrackAffinity,
        },
        integrations::llm::types::{ChatResponse, LlmError, TokenUsage, ToolCall},
    };

    fn rich_profile() -> (UserTasteProfile, HashMap<Uuid, Vec<String>>) {
        let artists = [
            ("Artist Rock A", "Rock"),
            ("Artist Rock B", "Rock"),
            ("Artist Synth C", "Synthwave"),
            ("Artist Synth D", "Synthwave"),
            ("Artist Jazz E", "Jazz"),
            ("Artist Folk F", "Folk"),
            ("Artist Ambient G", "Ambient"),
        ];

        let mut top_tracks = Vec::new();
        let mut top_artists = Vec::new();
        let mut track_genres = HashMap::new();

        for (idx, (artist, genre)) in artists.iter().enumerate() {
            let tid = Uuid::from_u128((idx + 1) as u128);
            let score = 20.0 - (idx as f64);
            top_tracks.push(TrackAffinity {
                track_id: tid,
                title: format!("Song {idx}"),
                primary_artist: (*artist).to_owned(),
                score,
                qualified_plays: 4,
                skips: 0,
                starred: false,
                rating: None,
            });
            top_artists.push(ArtistAffinity {
                artist_name: (*artist).to_owned(),
                score,
                track_count: 1,
            });
            track_genres.insert(tid, vec![(*genre).to_owned()]);
        }

        let profile = UserTasteProfile {
            user_id: Uuid::from_u128(1),
            computed_at: Utc::now(),
            short_term: TasteWindowSummary {
                top_tracks,
                top_artists,
                top_genres: Vec::new(),
            },
            long_term: TasteWindowSummary::default(),
            time_buckets: BTreeMap::new(),
            clusters_json: json!([]),
            cooldown_track_ids: Vec::new(),
            suppressed_track_ids: Vec::new(),
            source_stats: TasteSourceStats::default(),
        };

        (profile, track_genres)
    }

    struct MockClusterLlm {
        responses: Vec<Result<ChatResponse, LlmError>>,
        calls: AtomicUsize,
        max_turns: u32,
    }

    #[async_trait]
    impl LlmChatClient for MockClusterLlm {
        async fn complete(&self, _request: &ChatRequest) -> Result<ChatResponse, LlmError> {
            let idx = self.calls.fetch_add(1, Ordering::SeqCst);
            self.responses.get(idx).cloned().unwrap_or_else(|| {
                Err(LlmError::BudgetExceeded {
                    reason: "unexpected extra call".to_owned(),
                })
            })
        }

        fn model(&self) -> &str {
            "mock-model"
        }

        fn max_turns(&self) -> u32 {
            self.max_turns
        }

        fn max_tokens(&self) -> u32 {
            1024
        }
    }

    fn assert_clusters_distinct_and_bounded(clusters: &[TasteCluster]) {
        assert!(
            (MIN_CLUSTERS..=MAX_CLUSTERS).contains(&clusters.len()),
            "expected 3..=6 clusters, got {}",
            clusters.len()
        );
        let mut seen = HashSet::new();
        for cluster in clusters {
            assert!(!cluster.artists.is_empty());
            for artist in &cluster.artists {
                let norm = normalize_name(artist);
                assert!(
                    seen.insert(norm.clone()),
                    "artist `{artist}` appeared in multiple clusters"
                );
            }
        }
    }

    #[test]
    fn deterministic_clusters_produce_3_to_6_non_overlapping_groups() {
        let (profile, genres) = rich_profile();
        let clusters = cluster_deterministic(&profile, &genres);
        assert_clusters_distinct_and_bounded(&clusters);

        // Also test when all artists have empty genres (splits cleanly to >= 3 clusters).
        let empty_genres = HashMap::new();
        let split_clusters = cluster_deterministic(&profile, &empty_genres);
        assert_clusters_distinct_and_bounded(&split_clusters);
    }

    #[tokio::test]
    async fn synthesize_clusters_filters_hallucinated_and_overlapping_artists_within_max_turns() {
        let (profile, genres) = rich_profile();
        let llm = MockClusterLlm {
            max_turns: 2,
            calls: AtomicUsize::new(0),
            responses: vec![Ok(ChatResponse {
                model: "mock-model".to_owned(),
                message: ChatMessage::assistant(
                    None,
                    vec![ToolCall {
                        id: "call_1".to_owned(),
                        name: "submit_taste_clusters".to_owned(),
                        arguments: json!({
                            "clusters": [
                                {
                                    "name": "Guitar & Grit",
                                    "vibe_tags": ["rock"],
                                    "artists": ["Artist Rock A", "Artist Rock B", "Imaginary Band"]
                                },
                                {
                                    "name": "Neon Pulse",
                                    "vibe_tags": ["synthwave"],
                                    "artists": ["artist synth c", "Artist Rock A", "Artist Synth D"]
                                },
                                {
                                    "name": "Quiet Hours",
                                    "vibe_tags": ["jazz", "ambient"],
                                    "artists": ["Artist Jazz E", "Artist Ambient G"]
                                }
                            ]
                        }),
                        extra_content: None,
                    }],
                ),
                finish_reason: Some("tool_calls".to_owned()),
                usage: TokenUsage::default(),
            })],
        };

        let clusters = synthesize_clusters(&profile, &genres, Some(&llm)).await;
        assert_eq!(llm.calls.load(Ordering::SeqCst), 1);
        assert_clusters_distinct_and_bounded(&clusters);
        assert_eq!(clusters[0].artists, vec!["Artist Rock A", "Artist Rock B"]);
        assert_eq!(
            clusters[1].artists,
            vec!["Artist Synth C", "Artist Synth D"]
        );
        assert!(!clusters[0].seed_track_ids.is_empty());
    }

    #[tokio::test]
    async fn synthesize_clusters_falls_back_on_llm_error_without_exceeding_max_turns() {
        let (profile, genres) = rich_profile();
        let llm = MockClusterLlm {
            max_turns: 2,
            calls: AtomicUsize::new(0),
            responses: vec![Err(LlmError::Timeout)],
        };

        let clusters = synthesize_clusters(&profile, &genres, Some(&llm)).await;
        assert_eq!(llm.calls.load(Ordering::SeqCst), 1);
        assert_clusters_distinct_and_bounded(&clusters);
    }
}
