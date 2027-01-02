use uuid::Uuid;

use crate::library::domain::AlbumListScope;

pub(crate) type ArtistRow = (Uuid, String, Option<String>, Option<String>);
pub(crate) type AlbumRow = (
    Uuid,
    String,
    Option<Uuid>,
    Option<i16>,
    Option<String>,
    Option<String>,
    Option<String>,
    Option<String>,
);
pub(crate) type StateRow = (
    Uuid,
    Option<chrono::DateTime<chrono::Utc>>,
    Option<i16>,
    i64,
    Option<chrono::DateTime<chrono::Utc>>,
);

#[derive(sqlx::FromRow)]
pub(crate) struct AlbumBrowseRow {
    pub(crate) id: Uuid,
    pub(crate) title: String,
    pub(crate) album_artist_id: Option<Uuid>,
    pub(crate) year: Option<i16>,
    pub(crate) release_type: Option<String>,
    pub(crate) label: Option<String>,
    pub(crate) musicbrainz_release_group_id: Option<String>,
    pub(crate) musicbrainz_release_id: Option<String>,
    pub(crate) created_at: chrono::DateTime<chrono::Utc>,
    pub(crate) artist_id: Option<Uuid>,
    pub(crate) artist_name: Option<String>,
    pub(crate) artist_sort_name: Option<String>,
    pub(crate) artist_musicbrainz_id: Option<String>,
    pub(crate) track_count: i64,
    pub(crate) duration_ms: i64,
}

#[derive(sqlx::FromRow)]
pub(crate) struct TrackRecord {
    pub(crate) id: Uuid,
    pub(crate) title: String,
    pub(crate) duration_ms: Option<i64>,
    pub(crate) musicbrainz_recording_id: Option<String>,
    pub(crate) isrc: Option<String>,
    pub(crate) recording_date: Option<chrono::NaiveDate>,
    pub(crate) recording_date_precision: Option<String>,
    pub(crate) original_date: Option<chrono::NaiveDate>,
    pub(crate) original_date_precision: Option<String>,
}

#[derive(sqlx::FromRow)]
pub(crate) struct TrackSearchRow {
    #[sqlx(flatten)]
    pub(crate) track: TrackRecord,
}

#[derive(sqlx::FromRow)]
pub(crate) struct AlbumEntryRow {
    #[sqlx(flatten)]
    pub(crate) track: TrackRecord,
    pub(crate) disc_number: Option<i16>,
    pub(crate) track_number: Option<i16>,
    pub(crate) position: i32,
    pub(crate) disc_total: Option<i16>,
    pub(crate) track_total: Option<i16>,
}

#[derive(sqlx::FromRow)]
pub(crate) struct TrackPageRow {
    pub(crate) id: Option<Uuid>,
    pub(crate) title: Option<String>,
    pub(crate) duration_ms: Option<i64>,
    pub(crate) musicbrainz_recording_id: Option<String>,
    pub(crate) isrc: Option<String>,
    pub(crate) recording_date: Option<chrono::NaiveDate>,
    pub(crate) recording_date_precision: Option<String>,
    pub(crate) original_date: Option<chrono::NaiveDate>,
    pub(crate) original_date_precision: Option<String>,
    pub(crate) total: i64,
}

pub(crate) const ARTIST_COLUMNS: &str = "id, name, sort_name, musicbrainz_artist_id";
pub(crate) const TRACK_COLUMNS: &str = "t.id, t.title, t.duration_ms, t.musicbrainz_recording_id, \
     t.isrc, t.recording_date, t.recording_date_precision, t.original_date, t.original_date_precision";
pub(crate) const ALBUM_COLUMNS: &str = "id, title, album_artist_id, year, release_type, label, \
     musicbrainz_release_group_id, musicbrainz_release_id";
pub(crate) const ALBUM_BROWSE_COLUMNS: &str = "a.id, a.title, a.album_artist_id, a.year, a.release_type, \
     a.label, a.musicbrainz_release_group_id, a.musicbrainz_release_id, a.created_at, \
     ar.id AS artist_id, ar.name AS artist_name, ar.sort_name AS artist_sort_name, \
     ar.musicbrainz_artist_id AS artist_musicbrainz_id, \
     COUNT(DISTINCT mt.track_id)::BIGINT AS track_count, COALESCE(SUM(t.duration_ms), 0)::BIGINT AS duration_ms";
pub(crate) const ALBUM_BROWSE_FROM: &str = "FROM albums AS a \
     LEFT JOIN artists AS ar ON ar.id = a.album_artist_id \
     LEFT JOIN album_tracks AS mt ON mt.album_id = a.id \
     LEFT JOIN tracks AS t ON t.id = mt.track_id";

pub(crate) fn folded(v: &str) -> String {
    format!(
        "translate(lower(regexp_replace(normalize({v}, NFC), '\\s+', ' ', 'g')), U&'\\2019\\2018\\02BC\\2013\\2014\\2011', U&'\\0027\\0027\\0027\\002D\\002D\\002D')"
    )
}

pub(crate) fn search_folded(v: &str) -> String {
    format!("whio_search_fold({v})")
}

pub(crate) fn primary_album_order(album: &str, lib: u8) -> String {
    format!(
        "NOT EXISTS (SELECT 1 FROM album_sources AS la WHERE la.album_id = {album}.id AND la.provider_id = ANY(${lib}::TEXT[])), \
         NOT EXISTS (SELECT 1 FROM album_tracks AS lm JOIN track_sources AS lms ON lms.track_id = lm.track_id WHERE lm.album_id = {album}.id AND lms.provider_id = ANY(${lib}::TEXT[])), \
         {album}.id"
    )
}

pub(crate) fn album_is_owned(a: &str, lib: u8) -> String {
    format!(
        "(EXISTS (SELECT 1 FROM album_tracks AS omt JOIN track_sources AS o ON o.track_id = omt.track_id WHERE omt.album_id = {a}.id AND o.provider_id = ANY(${lib}::TEXT[])) \
         AND (EXISTS (SELECT 1 FROM album_sources AS oas WHERE oas.album_id = {a}.id AND oas.provider_id = ANY(${lib}::TEXT[])) \
              OR NOT EXISTS (SELECT 1 FROM album_sources AS aas WHERE aas.album_id = {a}.id)))"
    )
}

pub(crate) fn track_belongs_primarily_to_album(album: &str, track: &str, lib: u8) -> String {
    format!(
        "({album} = (SELECT pa.id FROM album_tracks AS pmt JOIN albums AS pa ON pa.id = pmt.album_id WHERE pmt.track_id = {track} \
         ORDER BY NOT (EXISTS (SELECT 1 FROM album_sources AS pls WHERE pls.album_id = pa.id AND pls.provider_id = ANY(${lib}::TEXT[])) \
                       OR NOT EXISTS (SELECT 1 FROM album_sources AS pany WHERE pany.album_id = pa.id)), \
                  CASE WHEN pa.release_type = 'single' THEN 1 ELSE 0 END, pa.created_at, pa.id LIMIT 1))"
    )
}

pub(crate) fn artist_album_display_filter(u: u8, lib: u8) -> String {
    let owned = album_is_owned("a", lib);
    let other_owned = album_is_owned("other", lib);
    let better = format!(
        "({other_owned} \
          OR (SELECT COUNT(*) FROM album_tracks AS omt WHERE omt.album_id = other.id) > (SELECT COUNT(*) FROM album_tracks AS amt WHERE amt.album_id = a.id) \
          OR ((SELECT COUNT(*) FROM album_tracks AS omt WHERE omt.album_id = other.id) = (SELECT COUNT(*) FROM album_tracks AS amt WHERE amt.album_id = a.id) \
              AND ((other.year IS NOT NULL AND a.year IS NULL) \
                   OR ((other.year IS NOT NULL) = (a.year IS NOT NULL) \
                       AND ((other.release_type IS NOT NULL AND a.release_type IS NULL) \
                            OR ((other.release_type IS NOT NULL) = (a.release_type IS NOT NULL) AND other.id < a.id))))))"
    );
    format!(
        "({owned} \
          OR EXISTS (SELECT 1 FROM album_favorites AS af WHERE af.album_id = a.id AND af.user_id = ${u}) \
          OR EXISTS (SELECT 1 FROM album_ratings AS ar_r WHERE ar_r.album_id = a.id AND ar_r.user_id = ${u}) \
          OR (NOT EXISTS (SELECT 1 FROM albums AS other WHERE other.id <> a.id AND other.album_artist_id = a.album_artist_id AND other.title_normalized = a.title_normalized AND {better}) \
              AND NOT ((a.release_type = 'single' OR (a.release_type IS NULL AND (SELECT COUNT(*) FROM album_tracks AS amt WHERE amt.album_id = a.id) <= 1)) \
                       AND ((EXISTS (SELECT 1 FROM album_tracks AS amt WHERE amt.album_id = a.id) \
                             AND NOT EXISTS (SELECT 1 FROM album_tracks AS amt WHERE amt.album_id = a.id \
                                             AND NOT EXISTS (SELECT 1 FROM album_tracks AS omt JOIN albums AS other ON other.id = omt.album_id \
                                                             WHERE omt.track_id = amt.track_id AND other.id <> a.id AND other.album_artist_id = a.album_artist_id \
                                                               AND COALESCE(other.release_type, '') <> 'single' \
                                                               AND ((SELECT COUNT(*) FROM album_tracks AS omt2 WHERE omt2.album_id = other.id) >= 2 OR other.release_type IN ('album', 'ep'))))) \
                            OR EXISTS (SELECT 1 FROM albums AS other WHERE other.id <> a.id AND other.album_artist_id = a.album_artist_id \
                                       AND COALESCE(other.release_type, '') <> 'single' \
                                       AND (other.release_type = 'album' OR (SELECT COUNT(*) FROM album_tracks AS omt WHERE omt.album_id = other.id) >= 2) \
                                       AND (other.title_normalized = a.title_normalized \
                                            OR EXISTS (SELECT 1 FROM album_tracks AS omt JOIN tracks AS ot ON ot.id = omt.track_id WHERE omt.album_id = other.id AND ot.title_normalized = a.title_normalized)))))))"
    )
}

pub(crate) fn track_engaged(u: u8, lib: u8) -> String {
    format!(
        "(EXISTS (SELECT 1 FROM track_sources AS es WHERE es.track_id = t.id AND es.provider_id = ANY(${lib}::TEXT[])) \
          OR EXISTS (SELECT 1 FROM track_favorites AS ef WHERE ef.track_id = t.id AND ef.user_id = ${u}) \
          OR EXISTS (SELECT 1 FROM track_ratings AS er WHERE er.track_id = t.id AND er.user_id = ${u}) \
          OR EXISTS (SELECT 1 FROM track_play_stats AS ep WHERE ep.track_id = t.id AND ep.user_id = ${u} AND ep.play_count > 0) \
          OR EXISTS (SELECT 1 FROM playlist_entries AS ee JOIN playlists AS el ON el.id = ee.playlist_id WHERE ee.track_id = t.id AND el.user_id = ${u}) \
          OR EXISTS (SELECT 1 FROM restore_queue_entries AS eq WHERE eq.track_id = t.id AND eq.queue_user_id = ${u}))"
    )
}

pub(crate) fn track_owned(u: u8, lib: u8) -> String {
    format!(
        "(${u}::UUID IS NOT NULL OR ${u}::UUID IS NULL) AND EXISTS (SELECT 1 FROM track_sources AS o WHERE o.track_id = t.id AND o.provider_id = ANY(${lib}::TEXT[]))"
    )
}

pub(crate) fn album_scope(scope: AlbumListScope, u: u8, lib: u8) -> String {
    match scope {
        AlbumListScope::Engaged => {
            let primary = track_belongs_primarily_to_album("a.id", "t.id", lib);
            let engaged = track_engaged(u, lib);
            format!(
                "(EXISTS (SELECT 1 FROM album_tracks AS emt JOIN tracks AS t ON t.id = emt.track_id WHERE emt.album_id = a.id AND {primary} AND {engaged}) \
                  OR EXISTS (SELECT 1 FROM album_favorites AS f WHERE f.album_id = a.id AND f.user_id = ${u}) \
                  OR EXISTS (SELECT 1 FROM album_ratings AS r WHERE r.album_id = a.id AND r.user_id = ${u}))"
            )
        }
        AlbumListScope::EngagedOrDiscovered => format!(
            "({} OR EXISTS (SELECT 1 FROM album_sources AS da WHERE da.album_id = a.id AND da.provider_id <> ALL(${lib}::TEXT[])))",
            album_scope(AlbumListScope::Engaged, u, lib),
        ),
        AlbumListScope::Owned => format!(
            "(${u}::UUID IS NOT NULL OR ${u}::UUID IS NULL) AND {}",
            album_is_owned("a", lib),
        ),
    }
}

pub(crate) fn artist_owned_scope(u: u8, lib: u8) -> String {
    let owned_album = album_scope(AlbumListScope::Owned, u, lib);
    format!(
        "(EXISTS (SELECT 1 FROM track_artist_credits AS oc JOIN track_sources AS o ON o.track_id = oc.track_id WHERE oc.artist_id = ar.id AND o.provider_id = ANY(${lib}::TEXT[])) \
          OR EXISTS (SELECT 1 FROM albums AS a WHERE a.album_artist_id = ar.id AND {owned_album}))"
    )
}

pub(crate) fn artist_credited_engagement(u: u8, lib: u8) -> String {
    let engaged = track_engaged(u, lib);
    format!(
        "(EXISTS (SELECT 1 FROM track_artist_credits AS c JOIN tracks AS t ON t.id = c.track_id WHERE c.artist_id = ar.id AND {engaged}) \
          OR EXISTS (SELECT 1 FROM artist_favorites AS f WHERE f.artist_id = ar.id AND f.user_id = ${u}) \
          OR EXISTS (SELECT 1 FROM artist_ratings AS r WHERE r.artist_id = ar.id AND r.user_id = ${u}))"
    )
}

pub(crate) fn artist_scope(u: u8, lib: u8) -> String {
    format!(
        "({} OR EXISTS (SELECT 1 FROM albums AS a WHERE a.album_artist_id = ar.id AND {}))",
        artist_credited_engagement(u, lib),
        album_scope(AlbumListScope::Engaged, u, lib),
    )
}

pub(crate) fn artist_membership(credit_condition: Option<&str>, album_artist: bool) -> String {
    let mut parts = Vec::new();
    if let Some(cond) = credit_condition {
        parts.push(format!(
            "SELECT ma.id AS album_id, mt.id AS track_id FROM track_artist_credits AS membership_credit \
             JOIN tracks AS mt ON mt.id = membership_credit.track_id \
             LEFT JOIN album_tracks AS mm ON mm.track_id = mt.id \
             LEFT JOIN albums AS ma ON ma.id = mm.album_id \
             WHERE membership_credit.artist_id = ar.id{cond}"
        ));
    }
    if album_artist {
        parts.push(
            "SELECT aaa.id AS album_id, aam.track_id AS track_id FROM albums AS aaa \
             LEFT JOIN album_tracks AS aam ON aam.album_id = aaa.id \
             WHERE aaa.album_artist_id = ar.id"
                .to_owned(),
        );
    }
    parts.join(" UNION ALL ")
}
