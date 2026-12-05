use std::collections::HashMap;

use chrono::{DateTime, TimeDelta, Utc};
use uuid::Uuid;

use super::domain::{TimeBucketKey, classify_local_time};
use super::scoring::{
    FavoriteSignal, ListenSignal, PlayStatSignal, RatingSignal, TasteSignals, TrackMeta,
    compute_profile,
};
use super::service::{ImportTrackTarget, parse_history_import};

fn ts(raw: &str) -> DateTime<Utc> {
    raw.parse().unwrap()
}

fn track_meta(id: Uuid, title: &str, artist: &str, genres: &[&str]) -> (Uuid, TrackMeta) {
    (
        id,
        TrackMeta {
            track_id: id,
            title: title.to_owned(),
            primary_artist: artist.to_owned(),
            genres: genres.iter().map(|g| (*g).to_owned()).collect(),
        },
    )
}

#[test]
fn time_bucket_classifier_covers_all_eight_buckets() {
    assert_eq!(classify_local_time(1, 8), TimeBucketKey::WeekdayMorning);
    assert_eq!(classify_local_time(3, 14), TimeBucketKey::WeekdayAfternoon);
    assert_eq!(classify_local_time(5, 19), TimeBucketKey::WeekdayEvening);
    assert_eq!(classify_local_time(2, 23), TimeBucketKey::WeekdayLateNight);
    assert_eq!(classify_local_time(4, 2), TimeBucketKey::WeekdayLateNight);

    assert_eq!(classify_local_time(6, 9), TimeBucketKey::WeekendMorning);
    assert_eq!(classify_local_time(7, 15), TimeBucketKey::WeekendAfternoon);
    assert_eq!(classify_local_time(6, 20), TimeBucketKey::WeekendEvening);
    assert_eq!(classify_local_time(7, 1), TimeBucketKey::WeekendLateNight);
}

#[test]
fn exponential_decay_prefers_recent_plays_short_term_and_keeps_enduring_favorites_long_term() {
    let now = ts("2026-12-01T12:00:00Z");
    let recent_id = Uuid::from_u128(1);
    let stale_fav_id = Uuid::from_u128(2);
    let stale_unstarred_id = Uuid::from_u128(3);

    let tracks = HashMap::from([
        track_meta(recent_id, "Recent Jam", "Artist A", &["Electronic"]),
        track_meta(stale_fav_id, "Old Favorite", "Artist B", &["Rock"]),
        track_meta(stale_unstarred_id, "Old Heavy Play", "Artist C", &["Pop"]),
    ]);

    let mut listens = Vec::new();
    // 5 plays in the last 3 days for Recent Jam
    for d in 0..5 {
        listens.push(ListenSignal {
            track_id: recent_id,
            listen_at: now - TimeDelta::days(d),
            qualified: true,
            bucket: TimeBucketKey::WeekdayAfternoon,
        });
    }
    // 45 plays ~2 years ago for Old Favorite (starred) and Old Heavy Play (unstarred)
    for d in 0..45 {
        listens.push(ListenSignal {
            track_id: stale_fav_id,
            listen_at: now - TimeDelta::days(730 + d),
            qualified: true,
            bucket: TimeBucketKey::WeekendEvening,
        });
        listens.push(ListenSignal {
            track_id: stale_unstarred_id,
            listen_at: now - TimeDelta::days(730 + d),
            qualified: true,
            bucket: TimeBucketKey::WeekendEvening,
        });
    }

    let profile = compute_profile(&TasteSignals {
        user_id: Uuid::from_u128(99),
        now,
        timezone: "UTC".to_owned(),
        existing_clusters_json: serde_json::json!([]),
        tracks,
        listens,
        play_stats: Vec::new(),
        favorites: vec![FavoriteSignal {
            track_id: stale_fav_id,
            starred_at: now - TimeDelta::days(730),
        }],
        ratings: Vec::new(),
        manual_playlist_tracks: Vec::new(),
        library_tracks: Vec::new(),
    });

    assert_eq!(profile.short_term.top_tracks[0].track_id, recent_id);
    let recent_short = profile
        .short_term
        .top_tracks
        .iter()
        .position(|t| t.track_id == recent_id)
        .unwrap();
    let stale_unstarred_short = profile
        .short_term
        .top_tracks
        .iter()
        .position(|t| t.track_id == stale_unstarred_id);
    assert!(
        stale_unstarred_short.is_none_or(|pos| recent_short < pos),
        "recent heavy plays must rank above 2-year-old unstarred plays in short_term"
    );

    assert_eq!(profile.long_term.top_tracks[0].track_id, stale_fav_id);
    assert!(
        profile
            .long_term
            .top_tracks
            .iter()
            .any(|t| t.track_id == recent_id),
        "recent track should still appear in long_term"
    );
}

#[test]
fn repeated_skips_trigger_cooldown_and_low_ratings_suppress_tracks() {
    let now = ts("2026-12-01T12:00:00Z");
    let skipped_twice = Uuid::from_u128(10);
    let skipped_once = Uuid::from_u128(11);
    let old_skips = Uuid::from_u128(12);
    let low_rated = Uuid::from_u128(13);
    let liked = Uuid::from_u128(14);

    let tracks = HashMap::from([
        track_meta(skipped_twice, "Skip Me", "Artist X", &[]),
        track_meta(skipped_once, "One Skip", "Artist Y", &[]),
        track_meta(old_skips, "Old Skips", "Artist Z", &[]),
        track_meta(low_rated, "Bad Song", "Artist Bad", &["Noise"]),
        track_meta(liked, "Good Song", "Artist Good", &["Jazz"]),
    ]);

    let listens = vec![
        ListenSignal {
            track_id: skipped_twice,
            listen_at: now - TimeDelta::days(2),
            qualified: false,
            bucket: TimeBucketKey::WeekdayMorning,
        },
        ListenSignal {
            track_id: skipped_twice,
            listen_at: now - TimeDelta::days(5),
            qualified: false,
            bucket: TimeBucketKey::WeekdayMorning,
        },
        ListenSignal {
            track_id: skipped_once,
            listen_at: now - TimeDelta::days(1),
            qualified: false,
            bucket: TimeBucketKey::WeekdayMorning,
        },
        ListenSignal {
            track_id: old_skips,
            listen_at: now - TimeDelta::days(45),
            qualified: false,
            bucket: TimeBucketKey::WeekdayMorning,
        },
        ListenSignal {
            track_id: old_skips,
            listen_at: now - TimeDelta::days(50),
            qualified: false,
            bucket: TimeBucketKey::WeekdayMorning,
        },
        ListenSignal {
            track_id: low_rated,
            listen_at: now - TimeDelta::days(1),
            qualified: true,
            bucket: TimeBucketKey::WeekdayMorning,
        },
        ListenSignal {
            track_id: liked,
            listen_at: now - TimeDelta::days(1),
            qualified: true,
            bucket: TimeBucketKey::WeekdayMorning,
        },
    ];

    let profile = compute_profile(&TasteSignals {
        user_id: Uuid::from_u128(99),
        now,
        timezone: "UTC".to_owned(),
        existing_clusters_json: serde_json::json!([]),
        tracks,
        listens,
        play_stats: vec![PlayStatSignal {
            track_id: skipped_once,
            play_count: 2,
            last_played_at: Some(now - TimeDelta::days(3)),
        }],
        favorites: Vec::new(),
        ratings: vec![RatingSignal {
            track_id: low_rated,
            rating: 2,
            updated_at: now,
        }],
        manual_playlist_tracks: Vec::new(),
        library_tracks: Vec::new(),
    });

    assert_eq!(profile.cooldown_track_ids, vec![skipped_twice]);
    assert_eq!(profile.suppressed_track_ids, vec![low_rated]);
    assert!(
        profile
            .short_term
            .top_tracks
            .iter()
            .all(|t| t.track_id != low_rated)
    );
    assert!(
        profile
            .short_term
            .top_artists
            .iter()
            .all(|a| a.artist_name != "Artist Bad")
    );
    assert!(
        profile
            .short_term
            .top_tracks
            .iter()
            .any(|t| t.track_id == liked)
    );
}

#[test]
fn cold_start_succeeds_with_zero_listens_and_empty_genres() {
    let now = ts("2026-12-01T12:00:00Z");
    let fav_id = Uuid::from_u128(20);
    let pl_id = Uuid::from_u128(21);

    let tracks = HashMap::from([
        track_meta(fav_id, "YTM Fav", "YTM Artist", &[]),
        track_meta(pl_id, "Playlist Track", "Local Artist", &[]),
    ]);

    let profile = compute_profile(&TasteSignals {
        user_id: Uuid::from_u128(99),
        now,
        timezone: "UTC".to_owned(),
        existing_clusters_json: serde_json::json!([]),
        tracks,
        listens: Vec::new(),
        play_stats: Vec::new(),
        favorites: vec![FavoriteSignal {
            track_id: fav_id,
            starred_at: now - TimeDelta::days(3),
        }],
        ratings: Vec::new(),
        manual_playlist_tracks: vec![pl_id],
        library_tracks: Vec::new(),
    });

    assert!(profile.source_stats.cold_start);
    assert!(profile.short_term.top_genres.is_empty());
    assert_eq!(profile.long_term.top_tracks.len(), 2);
    assert_eq!(profile.long_term.top_tracks[0].track_id, fav_id);
}

#[test]
fn parse_history_import_accepts_iso_and_epoch_formats() {
    let track_uuid = Uuid::from_u128(42);
    let payload = serde_json::json!({
        "listens": [
            {
                "track_id": track_uuid,
                "listened_at": "2026-10-01T08:00:00Z"
            },
            {
                "title": "Blue Monday",
                "artist": "New Order",
                "played_at": 1760000000_i64
            },
            {
                "track_name": "Age of Consent",
                "artist_name": "New Order",
                "timestamp": 1760000500000_i64,
                "qualified": false
            }
        ]
    });

    let entries = parse_history_import(payload.to_string().as_bytes()).unwrap();
    assert_eq!(entries.len(), 3);
    assert_eq!(entries[0].target, ImportTrackTarget::TrackId(track_uuid));
    assert_eq!(entries[0].listened_at, ts("2026-10-01T08:00:00Z"));
    assert_eq!(
        entries[1].target,
        ImportTrackTarget::TitleArtist {
            title: "Blue Monday".to_owned(),
            artist: "New Order".to_owned()
        }
    );
    assert_eq!(entries[2].qualified, Some(false));
}
