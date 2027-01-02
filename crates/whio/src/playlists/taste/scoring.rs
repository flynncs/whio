use std::collections::{BTreeMap, HashMap, HashSet};

use chrono::{DateTime, TimeDelta, Utc};
use uuid::Uuid;

use super::domain::{
    ArtistAffinity, GenreAffinity, TasteSourceStats, TasteWindowSummary, TimeBucketKey,
    TimeBucketSummary, TrackAffinity, UserTasteProfile,
};

pub const SHORT_TERM_HALF_LIFE_DAYS: f64 = 14.0;
pub const LONG_TERM_HALF_LIFE_DAYS: f64 = 180.0;
pub const COOLDOWN_WINDOW_DAYS: i64 = 30;
pub const COOLDOWN_SKIP_THRESHOLD: u32 = 2;

const TOP_TRACK_LIMIT: usize = 50;
const TOP_ARTIST_LIMIT: usize = 30;
const TOP_GENRE_LIMIT: usize = 20;
const BUCKET_TRACK_LIMIT: usize = 25;
const BUCKET_ARTIST_LIMIT: usize = 15;

#[derive(Debug, Clone)]
pub struct TrackMeta {
    pub track_id: Uuid,
    pub title: String,
    pub primary_artist: String,
    pub genres: Vec<String>,
}

#[derive(Debug, Clone)]
pub struct ListenSignal {
    pub track_id: Uuid,
    pub listen_at: DateTime<Utc>,
    pub qualified: bool,
    pub bucket: TimeBucketKey,
}

#[derive(Debug, Clone)]
pub struct PlayStatSignal {
    pub track_id: Uuid,
    pub play_count: u32,
    pub last_played_at: Option<DateTime<Utc>>,
}

#[derive(Debug, Clone)]
pub struct FavoriteSignal {
    pub track_id: Uuid,
    pub starred_at: DateTime<Utc>,
}

#[derive(Debug, Clone)]
pub struct RatingSignal {
    pub track_id: Uuid,
    pub rating: i16,
    pub updated_at: DateTime<Utc>,
}

#[derive(Debug, Clone)]
pub struct TasteSignals {
    pub user_id: Uuid,
    pub now: DateTime<Utc>,
    pub timezone: String,
    pub existing_clusters_json: serde_json::Value,
    pub tracks: HashMap<Uuid, TrackMeta>,
    pub listens: Vec<ListenSignal>,
    pub play_stats: Vec<PlayStatSignal>,
    pub favorites: Vec<FavoriteSignal>,
    pub ratings: Vec<RatingSignal>,
    pub manual_playlist_tracks: Vec<Uuid>,
    pub library_tracks: Vec<Uuid>,
}

#[derive(Default)]
struct TrackAcc {
    short_score: f64,
    long_score: f64,
    qualified_plays: u32,
    ledger_qualified_plays: u32,
    skips: u32,
    recent_skips_30d: u32,
    starred: bool,
    rating: Option<i16>,
    playlist_hits: u32,
}

#[derive(Default)]
struct BucketAcc {
    listen_count: u32,
    track_scores: HashMap<Uuid, f64>,
}

/// Exponential decay factor `0.5^(age_days / half_life_days)` clamped at `1.0` for future timestamps.
pub fn decay_weight(now: DateTime<Utc>, at: DateTime<Utc>, half_life_days: f64) -> f64 {
    let age_days = (now - at).num_seconds() as f64 / 86_400.0;
    0.5_f64.powf(age_days.max(0.0) / half_life_days)
}

/// Pure, deterministic computation of a user's taste profile from gathered signals.
pub fn compute_profile(signals: &TasteSignals) -> UserTasteProfile {
    let mut accs: HashMap<Uuid, TrackAcc> = HashMap::new();
    let mut buckets: HashMap<TimeBucketKey, BucketAcc> = HashMap::new();
    let cooldown_cutoff = signals.now - TimeDelta::days(COOLDOWN_WINDOW_DAYS);

    let mut total_qualified_listens: u32 = 0;
    let mut total_unqualified_skips: u32 = 0;

    for listen in &signals.listens {
        if !signals.tracks.contains_key(&listen.track_id) {
            continue;
        }
        let acc = accs.entry(listen.track_id).or_default();
        let short_w = decay_weight(signals.now, listen.listen_at, SHORT_TERM_HALF_LIFE_DAYS);
        let long_w = decay_weight(signals.now, listen.listen_at, LONG_TERM_HALF_LIFE_DAYS);

        if listen.qualified {
            total_qualified_listens += 1;
            acc.qualified_plays += 1;
            acc.ledger_qualified_plays += 1;
            acc.short_score += short_w;
            acc.long_score += long_w;

            let bucket = buckets.entry(listen.bucket).or_default();
            bucket.listen_count += 1;
            *bucket.track_scores.entry(listen.track_id).or_insert(0.0) += 0.5 + short_w;
        } else {
            total_unqualified_skips += 1;
            acc.skips += 1;
            acc.short_score -= 0.75 * short_w;
            acc.long_score -= 0.35 * long_w;
            if listen.listen_at >= cooldown_cutoff {
                acc.recent_skips_30d += 1;
            }
        }
    }

    for stat in &signals.play_stats {
        if !signals.tracks.contains_key(&stat.track_id) {
            continue;
        }
        let acc = accs.entry(stat.track_id).or_default();
        let residual = stat.play_count.saturating_sub(acc.ledger_qualified_plays);
        if residual > 0 {
            let at = stat
                .last_played_at
                .unwrap_or_else(|| signals.now - TimeDelta::days(90));
            let short_w = decay_weight(signals.now, at, SHORT_TERM_HALF_LIFE_DAYS);
            let long_w = decay_weight(signals.now, at, LONG_TERM_HALF_LIFE_DAYS);
            acc.qualified_plays += residual;
            acc.short_score += f64::from(residual) * short_w;
            acc.long_score += f64::from(residual) * long_w;
        }
    }

    let mut favorites_count: u32 = 0;
    for fav in &signals.favorites {
        if !signals.tracks.contains_key(&fav.track_id) {
            continue;
        }
        favorites_count += 1;
        let acc = accs.entry(fav.track_id).or_default();
        acc.starred = true;
        acc.short_score += 1.5;
        acc.long_score += 3.0;
    }

    let mut ratings_count: u32 = 0;
    let mut suppressed_set: HashSet<Uuid> = HashSet::new();
    for rating in &signals.ratings {
        if !signals.tracks.contains_key(&rating.track_id) {
            continue;
        }
        ratings_count += 1;
        let acc = accs.entry(rating.track_id).or_default();
        acc.rating = Some(rating.rating);
        match rating.rating {
            r if r <= 2 => {
                suppressed_set.insert(rating.track_id);
            }
            3 => {
                acc.long_score += 0.5;
            }
            4 => {
                acc.short_score += 1.5;
                acc.long_score += 2.5;
            }
            _ => {
                acc.short_score += 2.5;
                acc.long_score += 4.0;
            }
        }
    }

    let mut manual_playlist_tracks: u32 = 0;
    for track_id in &signals.manual_playlist_tracks {
        if !signals.tracks.contains_key(track_id) {
            continue;
        }
        manual_playlist_tracks += 1;
        let acc = accs.entry(*track_id).or_default();
        if acc.playlist_hits < 3 {
            acc.playlist_hits += 1;
            acc.short_score += 0.5;
            acc.long_score += 1.0;
        }
    }

    let cold_start =
        total_qualified_listens == 0 && signals.play_stats.iter().all(|p| p.play_count == 0);
    if cold_start {
        let has_positive = accs
            .iter()
            .any(|(id, acc)| !suppressed_set.contains(id) && acc.long_score > 0.0);
        if !has_positive {
            for track_id in signals.library_tracks.iter().take(TOP_TRACK_LIMIT) {
                if signals.tracks.contains_key(track_id) && !suppressed_set.contains(track_id) {
                    let acc = accs.entry(*track_id).or_default();
                    acc.short_score += 0.25;
                    acc.long_score += 0.25;
                }
            }
        }
    }

    let mut cooldown_track_ids: Vec<Uuid> = accs
        .iter()
        .filter(|(_, acc)| acc.recent_skips_30d >= COOLDOWN_SKIP_THRESHOLD)
        .map(|(id, _)| *id)
        .collect();
    cooldown_track_ids.sort();

    let mut suppressed_track_ids: Vec<Uuid> = suppressed_set.iter().copied().collect();
    suppressed_track_ids.sort();

    let short_term = build_window_summary(&signals.tracks, &accs, &suppressed_set, |acc| {
        acc.short_score
    });
    let long_term = build_window_summary(&signals.tracks, &accs, &suppressed_set, |acc| {
        acc.long_score
    });

    let mut time_buckets = BTreeMap::new();
    for key in TimeBucketKey::ALL {
        let Some(bucket_acc) = buckets.get(&key) else {
            continue;
        };
        let mut top_tracks: Vec<TrackAffinity> = bucket_acc
            .track_scores
            .iter()
            .filter(|(id, score)| !suppressed_set.contains(id) && **score > 0.0)
            .filter_map(|(id, score)| {
                let meta = signals.tracks.get(id)?;
                let acc = accs.get(id)?;
                Some(TrackAffinity {
                    track_id: *id,
                    title: meta.title.clone(),
                    primary_artist: meta.primary_artist.clone(),
                    score: *score,
                    qualified_plays: acc.qualified_plays,
                    skips: acc.skips,
                    starred: acc.starred,
                    rating: acc.rating,
                })
            })
            .collect();
        sort_track_affinities(&mut top_tracks);
        top_tracks.truncate(BUCKET_TRACK_LIMIT);

        let top_artists = aggregate_artists(&top_tracks, BUCKET_ARTIST_LIMIT);

        time_buckets.insert(
            key,
            TimeBucketSummary {
                bucket: key,
                listen_count: bucket_acc.listen_count,
                top_tracks,
                top_artists,
            },
        );
    }

    let clusters_json = if signals.existing_clusters_json.is_array() {
        signals.existing_clusters_json.clone()
    } else {
        serde_json::json!([])
    };

    UserTasteProfile {
        user_id: signals.user_id,
        computed_at: signals.now,
        short_term,
        long_term,
        time_buckets,
        clusters_json,
        cooldown_track_ids,
        suppressed_track_ids,
        source_stats: TasteSourceStats {
            qualified_listens: total_qualified_listens,
            unqualified_skips: total_unqualified_skips,
            favorites_count,
            ratings_count,
            manual_playlist_tracks,
            cold_start,
            timezone: signals.timezone.clone(),
        },
    }
}

fn build_window_summary(
    tracks: &HashMap<Uuid, TrackMeta>,
    accs: &HashMap<Uuid, TrackAcc>,
    suppressed: &HashSet<Uuid>,
    score_fn: impl Fn(&TrackAcc) -> f64,
) -> TasteWindowSummary {
    let mut scored_tracks: Vec<TrackAffinity> = accs
        .iter()
        .filter(|(id, acc)| !suppressed.contains(id) && score_fn(acc) > 0.0)
        .filter_map(|(id, acc)| {
            let meta = tracks.get(id)?;
            Some(TrackAffinity {
                track_id: *id,
                title: meta.title.clone(),
                primary_artist: meta.primary_artist.clone(),
                score: score_fn(acc),
                qualified_plays: acc.qualified_plays,
                skips: acc.skips,
                starred: acc.starred,
                rating: acc.rating,
            })
        })
        .collect();

    sort_track_affinities(&mut scored_tracks);
    let top_artists = aggregate_artists(&scored_tracks, TOP_ARTIST_LIMIT);
    let top_genres = aggregate_genres(tracks, &scored_tracks, TOP_GENRE_LIMIT);
    scored_tracks.truncate(TOP_TRACK_LIMIT);

    TasteWindowSummary {
        top_tracks: scored_tracks,
        top_artists,
        top_genres,
    }
}

fn sort_track_affinities(items: &mut [TrackAffinity]) {
    items.sort_by(|a, b| {
        b.score
            .total_cmp(&a.score)
            .then_with(|| a.track_id.cmp(&b.track_id))
    });
}

fn aggregate_artists(tracks: &[TrackAffinity], limit: usize) -> Vec<ArtistAffinity> {
    let mut by_key: HashMap<String, (String, f64, u32)> = HashMap::new();
    for track in tracks {
        let name = track.primary_artist.trim();
        if name.is_empty() {
            continue;
        }
        let key = name.to_lowercase();
        let entry = by_key
            .entry(key)
            .or_insert_with(|| (name.to_owned(), 0.0, 0));
        entry.1 += track.score;
        entry.2 += 1;
    }

    let mut artists: Vec<ArtistAffinity> = by_key
        .into_values()
        .map(|(artist_name, score, track_count)| ArtistAffinity {
            artist_name,
            score,
            track_count,
        })
        .collect();

    artists.sort_by(|a, b| {
        b.score
            .total_cmp(&a.score)
            .then_with(|| a.artist_name.cmp(&b.artist_name))
    });
    artists.truncate(limit);
    artists
}

fn aggregate_genres(
    metas: &HashMap<Uuid, TrackMeta>,
    tracks: &[TrackAffinity],
    limit: usize,
) -> Vec<GenreAffinity> {
    let mut by_key: HashMap<String, (String, f64, u32)> = HashMap::new();
    for track in tracks {
        let Some(meta) = metas.get(&track.track_id) else {
            continue;
        };
        let mut seen_in_track = HashSet::new();
        for genre in &meta.genres {
            let trimmed = genre.trim();
            if trimmed.is_empty() {
                continue;
            }
            let key = trimmed.to_lowercase();
            if !seen_in_track.insert(key.clone()) {
                continue;
            }
            let entry = by_key
                .entry(key)
                .or_insert_with(|| (trimmed.to_owned(), 0.0, 0));
            entry.1 += track.score;
            entry.2 += 1;
        }
    }

    let mut genres: Vec<GenreAffinity> = by_key
        .into_values()
        .map(|(genre, score, track_count)| GenreAffinity {
            genre,
            score,
            track_count,
        })
        .collect();

    genres.sort_by(|a, b| {
        b.score
            .total_cmp(&a.score)
            .then_with(|| a.genre.cmp(&b.genre))
    });
    genres.truncate(limit);
    genres
}
