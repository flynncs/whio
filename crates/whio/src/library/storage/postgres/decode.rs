use std::collections::HashMap;

use sqlx::PgPool;
use uuid::Uuid;

use crate::library::{
    domain::{
        Album, AlbumId, AlbumSummary, AlbumTrack, Artist, ArtistCredit, ArtistId, ArtistSummary,
        CreditRole, DatePrecision, LibraryState, PartialDate, ProviderId, SourceIdentity,
        SourceScope, Track, TrackHit, TrackId, TrackMetadata,
    },
    storage::{SourceFileFacts, TrackRepositoryError},
};

use super::schema::{
    ALBUM_BROWSE_COLUMNS, ALBUM_BROWSE_FROM, AlbumBrowseRow, AlbumRow, ArtistRow, StateRow,
    TRACK_COLUMNS, TrackRecord, TrackSearchRow, artist_membership, primary_album_order,
    track_belongs_primarily_to_album,
};

pub fn repository_error(error: sqlx::Error) -> TrackRepositoryError {
    if let sqlx::Error::Database(db) = &error
        && (db.is_unique_violation() || db.is_check_violation() || db.is_foreign_key_violation())
    {
        return TrackRepositoryError::InvalidData;
    }
    TrackRepositoryError::Unavailable
}

fn inv<E>(_: E) -> TrackRepositoryError {
    TrackRepositoryError::InvalidData
}

pub(crate) fn opt_cast<T, U: TryFrom<T>>(
    value: Option<T>,
) -> Result<Option<U>, TrackRepositoryError> {
    value.map(U::try_from).transpose().map_err(inv)
}

pub(crate) fn encode_smallint(v: Option<u16>) -> Result<Option<i16>, TrackRepositoryError> {
    opt_cast(v)
}
pub(crate) fn decode_smallint(v: Option<i16>) -> Result<Option<u16>, TrackRepositoryError> {
    opt_cast(v)
}
pub(crate) fn encode_integer(v: Option<u32>) -> Result<Option<i32>, TrackRepositoryError> {
    opt_cast(v)
}
pub(crate) fn decode_integer(v: Option<i32>) -> Result<Option<u32>, TrackRepositoryError> {
    opt_cast(v)
}
pub(crate) fn encode_byte(v: Option<u8>) -> Option<i16> {
    v.map(i16::from)
}
pub(crate) fn decode_byte(v: Option<i16>) -> Result<Option<u8>, TrackRepositoryError> {
    opt_cast(v)
}
pub(crate) fn encode_facts_version(v: u16) -> Result<i16, TrackRepositoryError> {
    i16::try_from(v).map_err(inv)
}
pub(crate) fn encode_duration_ms(v: Option<u64>) -> Result<Option<i64>, TrackRepositoryError> {
    opt_cast(v)
}
pub(crate) fn encode_date(v: Option<PartialDate>) -> Option<chrono::NaiveDate> {
    v.map(|d| d.date())
}
pub(crate) fn encode_date_precision(v: Option<PartialDate>) -> Option<&'static str> {
    v.map(|d| d.precision().as_str())
}

pub(crate) fn encode_source_scope(scope: &SourceScope) -> String {
    match scope {
        SourceScope::Global => "global".to_owned(),
        SourceScope::Named(name) => format!("named:{name}"),
    }
}

pub(crate) fn decode_source(
    provider_id: String,
    source_scope: String,
    external_id: String,
) -> Result<SourceIdentity, TrackRepositoryError> {
    let provider_id = ProviderId::new(provider_id).map_err(inv)?;
    let scope = match source_scope.as_str() {
        "global" => SourceScope::Global,
        s if s.starts_with("named:") && s.len() > 6 => SourceScope::Named(s[6..].to_owned()),
        _ => return Err(TrackRepositoryError::InvalidData),
    };
    SourceIdentity::new(provider_id, scope, external_id).map_err(inv)
}

pub(crate) fn decode_artist(
    (id, name, sort, mbid): ArtistRow,
) -> Result<Artist, TrackRepositoryError> {
    Artist::new(ArtistId::from_uuid(id), name, sort, mbid).map_err(inv)
}

pub(crate) fn decode_album(
    (id, title, artist_id, year, release_type, label, group_id, release_id): AlbumRow,
) -> Result<Album, TrackRepositoryError> {
    Album::new(
        AlbumId::from_uuid(id),
        title,
        artist_id.map(ArtistId::from_uuid),
        year.map(i32::from),
        release_type,
        label,
        group_id,
        release_id,
    )
    .map_err(inv)
}

pub(crate) fn decode_album_summary(
    row: AlbumBrowseRow,
) -> Result<AlbumSummary, TrackRepositoryError> {
    let album = decode_album((
        row.id,
        row.title,
        row.album_artist_id,
        row.year,
        row.release_type,
        row.label,
        row.musicbrainz_release_group_id,
        row.musicbrainz_release_id,
    ))?;
    let album_artist = match (row.artist_id, row.artist_name) {
        (Some(id), Some(name)) => Some(decode_artist((
            id,
            name,
            row.artist_sort_name,
            row.artist_musicbrainz_id,
        ))?),
        _ => None,
    };
    Ok(AlbumSummary::new(
        album,
        album_artist,
        u32::try_from(row.track_count).map_err(inv)?,
        row.duration_ms.max(0) as u64,
        row.created_at,
    ))
}

pub(crate) fn decode_artist_summary(
    (id, name, sort, mbid, albums, songs): (Uuid, String, Option<String>, Option<String>, i64, i64),
) -> Result<ArtistSummary, TrackRepositoryError> {
    let artist = decode_artist((id, name, sort, mbid))?;
    Ok(
        ArtistSummary::new(artist, u32::try_from(albums).map_err(inv)?)
            .with_song_count(u32::try_from(songs).map_err(inv)?),
    )
}

pub(crate) fn artist_count_expressions(membership: &str) -> (String, String) {
    (
        format!("(SELECT COUNT(DISTINCT m.album_id) FROM ({membership}) AS m)"),
        format!("(SELECT COUNT(DISTINCT m.track_id) FROM ({membership}) AS m)"),
    )
}

pub(crate) fn artist_album_artist_membership() -> String {
    artist_membership(None, true)
}

pub(crate) fn decode_date(
    date: Option<chrono::NaiveDate>,
    precision: Option<String>,
) -> Result<Option<PartialDate>, TrackRepositoryError> {
    match (date, precision) {
        (None, None) => Ok(None),
        (Some(d), Some(p)) => Ok(Some(PartialDate::new(
            d,
            DatePrecision::parse(&p).ok_or(TrackRepositoryError::InvalidData)?,
        ))),
        _ => Err(TrackRepositoryError::InvalidData),
    }
}

pub(crate) fn decode_track(
    r: TrackRecord,
    genres: Vec<String>,
    credits: Vec<ArtistCredit>,
) -> Result<Track, TrackRepositoryError> {
    let (artists, roles) = credits.into_iter().partition(|c| c.role().is_none());
    let metadata = TrackMetadata::new(r.title, artists, opt_cast(r.duration_ms)?)
        .map_err(inv)?
        .with_recording_id(r.musicbrainz_recording_id)
        .map_err(inv)?
        .with_isrc(r.isrc)
        .map_err(inv)?
        .with_genres(genres)
        .with_credits(roles)
        .with_recording_date(decode_date(r.recording_date, r.recording_date_precision)?)
        .with_original_date(decode_date(r.original_date, r.original_date_precision)?);
    Ok(Track::new(TrackId::from_uuid(r.id), metadata))
}

pub(crate) fn decode_membership(
    disc: Option<i16>,
    track: Option<i16>,
    position: i32,
    disc_total: Option<i16>,
    track_total: Option<i16>,
) -> Result<AlbumTrack, TrackRepositoryError> {
    Ok(AlbumTrack::new(
        decode_smallint(disc)?,
        decode_smallint(track)?,
        u32::try_from(position).map_err(inv)?,
    )
    .map_err(inv)?
    .with_totals(decode_smallint(disc_total)?, decode_smallint(track_total)?))
}

#[derive(sqlx::FromRow)]
pub(crate) struct SourceFileFactsRow {
    pub(crate) path: Option<String>,
    pub(crate) size_bytes: Option<i64>,
    pub(crate) modified_at: Option<chrono::DateTime<chrono::Utc>>,
    pub(crate) missing_at: Option<chrono::DateTime<chrono::Utc>>,
    pub(crate) content_type: Option<String>,
    pub(crate) suffix: Option<String>,
    pub(crate) container: Option<String>,
    pub(crate) codec: Option<String>,
    pub(crate) bitrate_kbps: Option<i32>,
    pub(crate) sample_rate_hz: Option<i32>,
    pub(crate) bit_depth: Option<i16>,
    pub(crate) channels: Option<i16>,
    pub(crate) facts_version: i16,
    pub(crate) acoustid_fingerprint: Option<String>,
}

pub(crate) fn decode_file_facts(
    r: SourceFileFactsRow,
) -> Result<SourceFileFacts, TrackRepositoryError> {
    Ok(SourceFileFacts {
        path: r.path,
        size_bytes: r.size_bytes.unwrap_or_default().max(0) as u64,
        modified_at: r.modified_at,
        missing_at: r.missing_at,
        content_type: r.content_type,
        suffix: r.suffix,
        container: r.container,
        codec: r.codec,
        bitrate_kbps: decode_integer(r.bitrate_kbps)?,
        sample_rate_hz: decode_integer(r.sample_rate_hz)?,
        bit_depth: decode_byte(r.bit_depth)?,
        channels: decode_byte(r.channels)?,
        facts_version: u16::try_from(r.facts_version).map_err(inv)?,
        acoustid_fingerprint: r.acoustid_fingerprint,
    })
}

#[derive(sqlx::FromRow)]
pub(crate) struct ScannedPathRow {
    pub(crate) provider_id: String,
    pub(crate) source_scope: String,
    pub(crate) external_id: String,
    #[sqlx(flatten)]
    pub(crate) facts: SourceFileFactsRow,
}

pub(crate) fn decode_scanned_path(
    row: ScannedPathRow,
) -> Result<(SourceIdentity, SourceFileFacts), TrackRepositoryError> {
    Ok((
        decode_source(row.provider_id, row.source_scope, row.external_id)?,
        decode_file_facts(row.facts)?,
    ))
}

fn decode_states(rows: Vec<StateRow>) -> Result<HashMap<Uuid, LibraryState>, TrackRepositoryError> {
    rows.into_iter()
        .map(|(id, starred_at, rating, play_count, last_played_at)| {
            let state = LibraryState::new(
                starred_at,
                opt_cast(rating)?,
                u32::try_from(play_count.max(0)).map_err(inv)?,
                last_played_at,
            )
            .map_err(inv)?;
            Ok((id, state))
        })
        .collect()
}

pub(crate) async fn track_states(
    pool: &PgPool,
    user: Option<Uuid>,
    ids: &[Uuid],
) -> Result<HashMap<Uuid, LibraryState>, TrackRepositoryError> {
    let (Some(user), false) = (user, ids.is_empty()) else {
        return Ok(HashMap::new());
    };
    let rows = sqlx::query_as::<_, StateRow>(
        "SELECT t.id, fav.starred_at, rating.rating, \
                COALESCE(plays.play_count, 0)::BIGINT AS play_count, plays.last_played_at \
         FROM tracks AS t \
         LEFT JOIN track_favorites AS fav ON fav.track_id = t.id AND fav.user_id = $1 \
         LEFT JOIN track_ratings AS rating ON rating.track_id = t.id AND rating.user_id = $1 \
         LEFT JOIN (SELECT track_id, SUM(play_count)::BIGINT AS play_count, \
                           MAX(last_played_at) AS last_played_at \
                    FROM track_play_stats WHERE user_id = $1 AND track_id = ANY($2) \
                    GROUP BY track_id) AS plays ON plays.track_id = t.id \
         WHERE t.id = ANY($2)",
    )
    .bind(user)
    .bind(ids)
    .fetch_all(pool)
    .await
    .map_err(repository_error)?;
    decode_states(rows)
}

pub(crate) async fn album_states(
    pool: &PgPool,
    user: Option<Uuid>,
    ids: &[Uuid],
    library_ids: &[String],
) -> Result<HashMap<Uuid, LibraryState>, TrackRepositoryError> {
    let (Some(user), false) = (user, ids.is_empty()) else {
        return Ok(HashMap::new());
    };
    let primary = track_belongs_primarily_to_album("mt.album_id", "stats.track_id", 3);
    let rows = sqlx::query_as::<_, StateRow>(&format!(
        "SELECT a.id, fav.starred_at, rating.rating, \
                COALESCE(plays.play_count, 0)::BIGINT AS play_count, plays.last_played_at \
         FROM albums AS a \
         LEFT JOIN album_favorites AS fav ON fav.album_id = a.id AND fav.user_id = $1 \
         LEFT JOIN album_ratings AS rating ON rating.album_id = a.id AND rating.user_id = $1 \
         LEFT JOIN (SELECT mt.album_id, SUM(stats.play_count)::BIGINT AS play_count, \
                           MAX(stats.last_played_at) AS last_played_at \
                    FROM track_play_stats AS stats \
                    JOIN album_tracks AS mt ON mt.track_id = stats.track_id \
                    WHERE stats.user_id = $1 AND mt.album_id = ANY($2) AND {primary} \
                    GROUP BY mt.album_id) AS plays ON plays.album_id = a.id \
         WHERE a.id = ANY($2)"
    ))
    .bind(user)
    .bind(ids)
    .bind(library_ids)
    .fetch_all(pool)
    .await
    .map_err(repository_error)?;
    decode_states(rows)
}

pub(crate) async fn artist_states(
    pool: &PgPool,
    user: Option<Uuid>,
    ids: &[Uuid],
) -> Result<HashMap<Uuid, LibraryState>, TrackRepositoryError> {
    let (Some(user), false) = (user, ids.is_empty()) else {
        return Ok(HashMap::new());
    };
    let rows = sqlx::query_as::<_, StateRow>(
        "SELECT ar.id, fav.starred_at, rating.rating, \
                COALESCE(plays.play_count, 0)::BIGINT AS play_count, plays.last_played_at \
         FROM artists AS ar \
         LEFT JOIN artist_favorites AS fav ON fav.artist_id = ar.id AND fav.user_id = $1 \
         LEFT JOIN artist_ratings AS rating ON rating.artist_id = ar.id AND rating.user_id = $1 \
         LEFT JOIN (SELECT albums.album_artist_id AS artist_id, \
                           SUM(stats.play_count)::BIGINT AS play_count, \
                           MAX(stats.last_played_at) AS last_played_at \
                    FROM track_play_stats AS stats \
                    JOIN album_tracks AS mt ON mt.track_id = stats.track_id \
                    JOIN albums ON albums.id = mt.album_id \
                    WHERE stats.user_id = $1 AND albums.album_artist_id = ANY($2) \
                    GROUP BY albums.album_artist_id) AS plays ON plays.artist_id = ar.id \
         WHERE ar.id = ANY($2)",
    )
    .bind(user)
    .bind(ids)
    .fetch_all(pool)
    .await
    .map_err(repository_error)?;
    decode_states(rows)
}

pub(crate) async fn attach_album_states(
    pool: &PgPool,
    user: Option<Uuid>,
    summaries: &mut [AlbumSummary],
    library_ids: &[String],
) -> Result<(), TrackRepositoryError> {
    if summaries.is_empty() {
        return Ok(());
    }
    let ids: Vec<Uuid> = summaries
        .iter()
        .map(|s| *s.album().id().as_uuid())
        .collect();
    let states = album_states(pool, user, &ids, library_ids).await?;
    for s in summaries {
        let state = states
            .get(s.album().id().as_uuid())
            .copied()
            .unwrap_or_default();
        *s = s.clone().with_state(state);
    }
    Ok(())
}

pub(crate) async fn attach_artist_states(
    pool: &PgPool,
    user: Option<Uuid>,
    summaries: &mut [ArtistSummary],
) -> Result<(), TrackRepositoryError> {
    if summaries.is_empty() {
        return Ok(());
    }
    let ids: Vec<Uuid> = summaries
        .iter()
        .map(|s| *s.artist().id().as_uuid())
        .collect();
    let states = artist_states(pool, user, &ids).await?;
    for s in summaries {
        let state = states
            .get(s.artist().id().as_uuid())
            .copied()
            .unwrap_or_default();
        *s = s.clone().with_state(state);
    }
    Ok(())
}

pub(crate) async fn tracks_by_ids(
    pool: &PgPool,
    ids: &[Uuid],
    user: Uuid,
    library_ids: &[String],
) -> Result<Vec<TrackHit>, TrackRepositoryError> {
    if ids.is_empty() {
        return Ok(Vec::new());
    }
    let rows = sqlx::query_as::<_, TrackSearchRow>(&format!(
        "SELECT {TRACK_COLUMNS} FROM tracks AS t WHERE t.id = ANY($1)"
    ))
    .bind(ids)
    .fetch_all(pool)
    .await
    .map_err(repository_error)?;
    let mut by_id: HashMap<_, _> = hits_from_rows(pool, rows, Some(user), library_ids)
        .await?
        .into_iter()
        .map(|h| (*h.track().id().as_uuid(), h))
        .collect();
    Ok(ids.iter().filter_map(|id| by_id.remove(id)).collect())
}

pub(crate) async fn album_summaries_by_ids(
    pool: &PgPool,
    ids: &[Uuid],
    user: Option<Uuid>,
    library_ids: &[String],
) -> Result<Vec<AlbumSummary>, TrackRepositoryError> {
    if ids.is_empty() {
        return Ok(Vec::new());
    }
    let rows = sqlx::query_as::<_, AlbumBrowseRow>(&format!(
        "SELECT {ALBUM_BROWSE_COLUMNS} {ALBUM_BROWSE_FROM} WHERE a.id = ANY($1) GROUP BY a.id, ar.id"
    ))
    .bind(ids)
    .fetch_all(pool)
    .await
    .map_err(repository_error)?;
    let states = album_states(pool, user, ids, library_ids).await?;
    let mut by_id = HashMap::with_capacity(rows.len());
    for row in rows {
        let s = decode_album_summary(row)?;
        let id = *s.album().id().as_uuid();
        by_id.insert(
            id,
            s.with_state(states.get(&id).copied().unwrap_or_default()),
        );
    }
    Ok(ids.iter().filter_map(|id| by_id.remove(id)).collect())
}

pub(crate) async fn artist_summaries_by_ids(
    pool: &PgPool,
    ids: &[Uuid],
    user: Option<Uuid>,
) -> Result<Vec<ArtistSummary>, TrackRepositoryError> {
    artist_summaries(pool, ids, user, true).await
}

pub(crate) async fn artist_summaries_for_ids(
    pool: &PgPool,
    ids: &[Uuid],
    user: Option<Uuid>,
) -> Result<Vec<ArtistSummary>, TrackRepositoryError> {
    artist_summaries(pool, ids, user, false).await
}

async fn artist_summaries(
    pool: &PgPool,
    ids: &[Uuid],
    user: Option<Uuid>,
    album_artist_gate: bool,
) -> Result<Vec<ArtistSummary>, TrackRepositoryError> {
    if ids.is_empty() {
        return Ok(Vec::new());
    }
    let membership = artist_album_artist_membership();
    let (album_count, song_count) = artist_count_expressions(&membership);
    let gate = if album_artist_gate {
        format!("AND EXISTS (SELECT 1 FROM ({membership}) AS m)")
    } else {
        String::new()
    };
    let rows =
        sqlx::query_as::<_, (Uuid, String, Option<String>, Option<String>, i64, i64)>(&format!(
            "SELECT ar.id, ar.name, ar.sort_name, ar.musicbrainz_artist_id, \
                    {album_count} AS album_count, {song_count} AS song_count \
             FROM artists AS ar WHERE ar.id = ANY($1) {gate}"
        ))
        .bind(ids)
        .fetch_all(pool)
        .await
        .map_err(repository_error)?;
    let states = artist_states(pool, user, ids).await?;
    let mut by_id = HashMap::with_capacity(rows.len());
    for row in rows {
        let s = decode_artist_summary(row)?;
        let id = *s.artist().id().as_uuid();
        by_id.insert(
            id,
            s.with_state(states.get(&id).copied().unwrap_or_default()),
        );
    }
    Ok(ids.iter().filter_map(|id| by_id.remove(id)).collect())
}

pub(crate) async fn hits_from_rows(
    pool: &PgPool,
    rows: Vec<TrackSearchRow>,
    user: Option<Uuid>,
    library_ids: &[String],
) -> Result<Vec<TrackHit>, TrackRepositoryError> {
    let ids: Vec<Uuid> = rows.iter().map(|r| r.track.id).collect();
    let mut credits = credits_for_tracks(pool, &ids).await?;
    let mut genres = genres_for_tracks(pool, &ids).await?;
    let mut sources = sources_for_tracks(pool, &ids).await?;
    let mut albums = albums_for_tracks(pool, &ids, None, library_ids).await?;
    let states = track_states(pool, user, &ids).await?;

    rows.into_iter()
        .map(|row| {
            let id = row.track.id;
            let track = decode_track(
                row.track,
                genres.remove(&id).unwrap_or_default(),
                credits.remove(&id).unwrap_or_default(),
            )?;
            let album = albums.remove(&id).map(|(a, _, _)| a);
            let state = states.get(&id).copied().unwrap_or_default();
            Ok(
                TrackHit::new(track, album, sources.remove(&id).unwrap_or_default())
                    .with_state(state),
            )
        })
        .collect()
}

pub(crate) async fn credits_for_tracks(
    pool: &PgPool,
    ids: &[Uuid],
) -> Result<HashMap<Uuid, Vec<ArtistCredit>>, TrackRepositoryError> {
    if ids.is_empty() {
        return Ok(HashMap::new());
    }
    let rows = sqlx::query_as::<_, (Uuid, String, Option<String>, Option<String>)>(
        "SELECT c.track_id, c.name, a.musicbrainz_artist_id, c.role \
         FROM track_artist_credits AS c LEFT JOIN artists AS a ON a.id = c.artist_id \
         WHERE c.track_id = ANY($1) ORDER BY c.track_id, c.position",
    )
    .bind(ids)
    .fetch_all(pool)
    .await
    .map_err(repository_error)?;

    let mut out: HashMap<Uuid, Vec<ArtistCredit>> = HashMap::new();
    for (tid, name, mbid, role) in rows {
        let mut credit = ArtistCredit::new(name, mbid).map_err(inv)?;
        if let Some(role) = role {
            credit = credit
                .with_role(CreditRole::parse(&role).ok_or(TrackRepositoryError::InvalidData)?);
        }
        out.entry(tid).or_default().push(credit);
    }
    Ok(out)
}

pub(crate) async fn genres_for_tracks(
    pool: &PgPool,
    ids: &[Uuid],
) -> Result<HashMap<Uuid, Vec<String>>, TrackRepositoryError> {
    if ids.is_empty() {
        return Ok(HashMap::new());
    }
    let rows = sqlx::query_as::<_, (Uuid, String)>(
        "SELECT track_id, name FROM track_genres WHERE track_id = ANY($1) ORDER BY track_id, position",
    )
    .bind(ids)
    .fetch_all(pool)
    .await
    .map_err(repository_error)?;
    let mut out: HashMap<Uuid, Vec<String>> = HashMap::new();
    for (tid, name) in rows {
        out.entry(tid).or_default().push(name);
    }
    Ok(out)
}

pub(crate) async fn sources_for_tracks(
    pool: &PgPool,
    ids: &[Uuid],
) -> Result<HashMap<Uuid, Vec<SourceIdentity>>, TrackRepositoryError> {
    if ids.is_empty() {
        return Ok(HashMap::new());
    }
    let rows = sqlx::query_as::<_, (Uuid, String, String, String)>(
        "SELECT track_id, provider_id, source_scope, external_id \
         FROM track_sources WHERE track_id = ANY($1) ORDER BY created_at, id",
    )
    .bind(ids)
    .fetch_all(pool)
    .await
    .map_err(repository_error)?;
    let mut out: HashMap<Uuid, Vec<SourceIdentity>> = HashMap::new();
    for (tid, pid, scope, ext) in rows {
        out.entry(tid)
            .or_default()
            .push(decode_source(pid, scope, ext)?);
    }
    Ok(out)
}

#[derive(sqlx::FromRow)]
struct TrackAlbumRow {
    track_id: Uuid,
    id: Uuid,
    title: String,
    album_artist_id: Option<Uuid>,
    year: Option<i16>,
    release_type: Option<String>,
    label: Option<String>,
    musicbrainz_release_group_id: Option<String>,
    musicbrainz_release_id: Option<String>,
    disc_number: Option<i16>,
    track_number: Option<i16>,
    position: i32,
    disc_total: Option<i16>,
    track_total: Option<i16>,
    artist_name: Option<String>,
}

pub(crate) async fn albums_for_tracks(
    pool: &PgPool,
    ids: &[Uuid],
    requested_album: Option<&AlbumId>,
    library_ids: &[String],
) -> Result<HashMap<Uuid, (Album, AlbumTrack, Option<String>)>, TrackRepositoryError> {
    if ids.is_empty() {
        return Ok(HashMap::new());
    }
    let order = requested_album.map_or_else(
        || format!("mt.track_id, {}", primary_album_order("a", 3)),
        |_| "mt.track_id".to_owned(),
    );
    let sql = format!(
        "SELECT mt.track_id, a.id, a.title, a.album_artist_id, a.year, a.release_type, a.label, \
                a.musicbrainz_release_group_id, a.musicbrainz_release_id, \
                mt.disc_number, mt.track_number, mt.position, mt.disc_total, mt.track_total, \
                aa.name AS artist_name \
         FROM album_tracks AS mt JOIN albums AS a ON a.id = mt.album_id \
         LEFT JOIN artists AS aa ON aa.id = a.album_artist_id \
         WHERE mt.track_id = ANY($1) AND ($2::UUID IS NULL OR mt.album_id = $2) ORDER BY {order}"
    );
    let mut q = sqlx::query_as::<_, TrackAlbumRow>(&sql)
        .bind(ids)
        .bind(requested_album.map(|id| *id.as_uuid()));
    if requested_album.is_none() {
        q = q.bind(library_ids);
    }
    let mut out = HashMap::new();
    for r in q.fetch_all(pool).await.map_err(repository_error)? {
        let album = decode_album((
            r.id,
            r.title,
            r.album_artist_id,
            r.year,
            r.release_type,
            r.label,
            r.musicbrainz_release_group_id,
            r.musicbrainz_release_id,
        ))?;
        let membership = decode_membership(
            r.disc_number,
            r.track_number,
            r.position,
            r.disc_total,
            r.track_total,
        )?;
        out.entry(r.track_id)
            .or_insert((album, membership, r.artist_name));
    }
    Ok(out)
}
