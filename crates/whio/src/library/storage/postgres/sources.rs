use std::path::PathBuf;

use sqlx::{PgConnection, Postgres, Transaction};
use uuid::Uuid;

use crate::library::{
    domain::{
        Album, AlbumId, Artist, ArtistId, ArtworkRef, EnrichmentSubject, LibraryState,
        PlaylistCoverSource, PlaylistId, ProviderEntityState, ProviderId, SourceIdentity,
        SourceScope, Starred, StateTarget, TrackId,
    },
    library::{Library, LibraryId},
    storage::{SourceFileFacts, TrackRepositoryError},
};

use super::PgStore;
use super::decode::{
    ScannedPathRow, SourceFileFactsRow, album_summaries_by_ids, artist_states,
    artist_summaries_by_ids, decode_file_facts, decode_scanned_path, decode_source,
    encode_source_scope, opt_cast, repository_error, track_states, tracks_by_ids,
};

impl PgStore {
    async fn query_sources(
        &self,
        table: &str,
        col: &str,
        id: &Uuid,
    ) -> Result<Vec<SourceIdentity>, TrackRepositoryError> {
        let rows = sqlx::query_as::<_, (String, String, String)>(&format!(
            "SELECT provider_id, source_scope, external_id FROM {table} WHERE {col} = $1 ORDER BY created_at, id"
        ))
        .bind(id)
        .fetch_all(&self.pool)
        .await
        .map_err(repository_error)?;
        rows.into_iter()
            .map(|(p, s, e)| decode_source(p, s, e))
            .collect()
    }

    pub async fn find_sources(
        &self,
        id: &TrackId,
    ) -> Result<Vec<SourceIdentity>, TrackRepositoryError> {
        self.query_sources("track_sources", "track_id", id.as_uuid())
            .await
    }

    pub async fn find_album_sources(
        &self,
        id: &AlbumId,
    ) -> Result<Vec<SourceIdentity>, TrackRepositoryError> {
        self.query_sources("album_sources", "album_id", id.as_uuid())
            .await
    }

    pub async fn find_artist_sources(
        &self,
        id: &ArtistId,
    ) -> Result<Vec<SourceIdentity>, TrackRepositoryError> {
        self.query_sources("artist_sources", "artist_id", id.as_uuid())
            .await
    }

    pub async fn find_artist_by_source(
        &self,
        source: &SourceIdentity,
    ) -> Result<Option<Artist>, TrackRepositoryError> {
        super::catalogue::find_artist_by_source(&self.pool, source).await
    }

    pub async fn find_album_by_source(
        &self,
        source: &SourceIdentity,
    ) -> Result<Option<Album>, TrackRepositoryError> {
        super::catalogue::find_album_by_source(&self.pool, source).await
    }

    pub async fn find_provider_entity_state(
        &self,
        source: &SourceIdentity,
    ) -> Result<Option<ProviderEntityState>, TrackRepositoryError> {
        let row =
            sqlx::query_as::<_, (chrono::DateTime<chrono::Utc>, Option<i32>, Option<String>)>(
                "SELECT fetched_at, reported_count, last_error FROM provider_entity_state \
             WHERE provider_id = $1 AND source_scope = $2 AND external_id = $3",
            )
            .bind(source.provider_id().as_str())
            .bind(encode_source_scope(source.source_scope()))
            .bind(source.external_id())
            .fetch_optional(&self.pool)
            .await
            .map_err(repository_error)?;
        row.map(|(fetched_at, count, err)| {
            ProviderEntityState::new(fetched_at, opt_cast(count)?, err)
                .map_err(|_| TrackRepositoryError::InvalidData)
        })
        .transpose()
    }

    async fn set_artwork(
        &self,
        table: &str,
        source: &SourceIdentity,
        artwork: &ArtworkRef,
    ) -> Result<(), TrackRepositoryError> {
        sqlx::query(&format!(
            "UPDATE {table} SET artwork_ref = $1 WHERE provider_id = $2 AND source_scope = $3 AND external_id = $4"
        ))
        .bind(artwork.reference())
        .bind(source.provider_id().as_str())
        .bind(encode_source_scope(source.source_scope()))
        .bind(source.external_id())
        .execute(&self.pool)
        .await
        .map(|_| ())
        .map_err(repository_error)
    }

    async fn query_artwork(
        &self,
        table: &str,
        col: &str,
        id: &Uuid,
    ) -> Result<Option<(SourceIdentity, ArtworkRef)>, TrackRepositoryError> {
        let rows = sqlx::query_as::<_, (String, String, String, String)>(&format!(
            "SELECT provider_id, source_scope, external_id, artwork_ref FROM {table} \
             WHERE {col} = $1 AND artwork_ref IS NOT NULL ORDER BY created_at, id"
        ))
        .bind(id)
        .fetch_all(&self.pool)
        .await
        .map_err(repository_error)?;
        let mut best: Option<(SourceIdentity, ArtworkRef)> = None;
        for (pid, scope, ext, reference) in rows {
            let source = decode_source(pid, scope, ext)?;
            let art = ArtworkRef::from_stored(reference)
                .map_err(|_| TrackRepositoryError::InvalidData)?;
            if best.as_ref().is_none_or(|(cur, _)| {
                source.provider_id().precedence() < cur.provider_id().precedence()
            }) {
                best = Some((source, art));
            }
        }
        Ok(best)
    }

    pub async fn set_source_artwork(
        &self,
        s: &SourceIdentity,
        a: &ArtworkRef,
    ) -> Result<(), TrackRepositoryError> {
        self.set_artwork("track_sources", s, a).await
    }

    pub async fn find_artwork(
        &self,
        id: &TrackId,
    ) -> Result<Option<(SourceIdentity, ArtworkRef)>, TrackRepositoryError> {
        self.query_artwork("track_sources", "track_id", id.as_uuid())
            .await
    }

    pub async fn set_album_source_artwork(
        &self,
        s: &SourceIdentity,
        a: &ArtworkRef,
    ) -> Result<(), TrackRepositoryError> {
        self.set_artwork("album_sources", s, a).await
    }

    pub async fn find_album_artwork(
        &self,
        id: &AlbumId,
    ) -> Result<Option<(SourceIdentity, ArtworkRef)>, TrackRepositoryError> {
        self.query_artwork("album_sources", "album_id", id.as_uuid())
            .await
    }

    pub async fn find_source_file_facts(
        &self,
        source: &SourceIdentity,
    ) -> Result<Option<SourceFileFacts>, TrackRepositoryError> {
        let row = sqlx::query_as::<_, SourceFileFactsRow>(
            "SELECT path, size_bytes, modified_at, missing_at, content_type, suffix, \
                    container, codec, bitrate_kbps, sample_rate_hz, bit_depth, channels, \
                    facts_version, acoustid_fingerprint \
             FROM track_sources WHERE provider_id = $1 AND source_scope = $2 AND external_id = $3",
        )
        .bind(source.provider_id().as_str())
        .bind(encode_source_scope(source.source_scope()))
        .bind(source.external_id())
        .fetch_optional(&self.pool)
        .await
        .map_err(repository_error)?;
        row.map(decode_file_facts).transpose()
    }

    pub async fn list_scanned_paths(
        &self,
        provider_id: &ProviderId,
        source_scope: &SourceScope,
    ) -> Result<Vec<(SourceIdentity, SourceFileFacts)>, TrackRepositoryError> {
        let rows = sqlx::query_as::<_, ScannedPathRow>(
            "SELECT provider_id, source_scope, external_id, path, size_bytes, modified_at, \
                    missing_at, content_type, suffix, container, codec, bitrate_kbps, \
                    sample_rate_hz, bit_depth, channels, facts_version, acoustid_fingerprint \
             FROM track_sources WHERE provider_id = $1 AND source_scope = $2 AND path IS NOT NULL",
        )
        .bind(provider_id.as_str())
        .bind(encode_source_scope(source_scope))
        .fetch_all(&self.pool)
        .await
        .map_err(repository_error)?;
        rows.into_iter().map(decode_scanned_path).collect()
    }

    pub async fn playlist_cover_source(
        &self,
        playlist_id: &PlaylistId,
        max_tracks: u32,
    ) -> Result<Option<PlaylistCoverSource>, TrackRepositoryError> {
        let Some((revision, reference, artwork_revision)) =
            sqlx::query_as::<_, (i64, Option<String>, i64)>(
                "SELECT p.revision, m.artwork_source_url, COALESCE(m.artwork_revision, 0) \
                 FROM playlists AS p LEFT JOIN managed_playlists AS m ON m.playlist_id = p.id \
                 WHERE p.id = $1",
            )
            .bind(playlist_id.as_uuid())
            .fetch_optional(&self.pool)
            .await
            .map_err(repository_error)?
        else {
            return Ok(None);
        };
        let tracks = sqlx::query_scalar::<_, Uuid>(
            "SELECT track_id FROM ( \
                 SELECT e.track_id, e.position, row_number() OVER ( \
                     PARTITION BY COALESCE(album.album_id, e.track_id) ORDER BY e.position) AS r \
                 FROM playlist_entries AS e \
                 LEFT JOIN LATERAL (SELECT at.album_id FROM album_tracks AS at \
                     WHERE at.track_id = e.track_id ORDER BY at.album_id LIMIT 1) AS album ON TRUE \
                 WHERE e.playlist_id = $1 \
             ) AS ranked WHERE r = 1 ORDER BY position LIMIT $2",
        )
        .bind(playlist_id.as_uuid())
        .bind(i64::from(max_tracks))
        .fetch_all(&self.pool)
        .await
        .map_err(repository_error)?;
        Ok(Some(PlaylistCoverSource {
            cover_revision: revision.saturating_add(artwork_revision),
            reference,
            tracks: tracks.into_iter().map(TrackId::from_uuid).collect(),
        }))
    }

    // --- User state (favorites & ratings) ---

    pub async fn find_track_state(
        &self,
        id: &TrackId,
        user: Uuid,
    ) -> Result<LibraryState, TrackRepositoryError> {
        let states =
            track_states(&self.pool, Some(user), std::slice::from_ref(id.as_uuid())).await?;
        Ok(states.get(id.as_uuid()).copied().unwrap_or_default())
    }

    pub async fn find_artist_state(
        &self,
        id: &ArtistId,
        user: Uuid,
    ) -> Result<LibraryState, TrackRepositoryError> {
        let states =
            artist_states(&self.pool, Some(user), std::slice::from_ref(id.as_uuid())).await?;
        Ok(states.get(id.as_uuid()).copied().unwrap_or_default())
    }

    pub async fn starred(&self, user: Uuid) -> Result<Starred, TrackRepositoryError> {
        let fetch = |table: &'static str, col: &'static str| {
            let pool = &self.pool;
            async move {
                sqlx::query_scalar::<_, Uuid>(&format!(
                    "SELECT {col} FROM {table} WHERE user_id = $1 ORDER BY starred_at DESC, {col}"
                ))
                .bind(user)
                .fetch_all(pool)
                .await
                .map_err(repository_error)
            }
        };
        let track_ids = fetch("track_favorites", "track_id").await?;
        let album_ids = fetch("album_favorites", "album_id").await?;
        let artist_ids = fetch("artist_favorites", "artist_id").await?;
        let libs = self.library_provider_ids();
        Ok(Starred::new(
            tracks_by_ids(&self.pool, &track_ids, user, &libs).await?,
            album_summaries_by_ids(&self.pool, &album_ids, Some(user), &libs).await?,
            artist_summaries_by_ids(&self.pool, &artist_ids, Some(user)).await?,
        ))
    }

    pub async fn set_starred(
        &self,
        user: Uuid,
        target: StateTarget<'_>,
        starred: bool,
    ) -> Result<(), TrackRepositoryError> {
        let (prefix, col, id) = target_parts(target);
        let sql = if starred {
            format!(
                "INSERT INTO {prefix}_favorites (user_id, {col}) VALUES ($1, $2) ON CONFLICT DO NOTHING"
            )
        } else {
            format!("DELETE FROM {prefix}_favorites WHERE user_id = $1 AND {col} = $2")
        };
        sqlx::query(&sql)
            .bind(user)
            .bind(id)
            .execute(&self.pool)
            .await
            .map(|_| ())
            .map_err(repository_error)
    }

    pub async fn set_rating(
        &self,
        user: Uuid,
        target: StateTarget<'_>,
        rating: Option<u8>,
    ) -> Result<(), TrackRepositoryError> {
        let rating = crate::library::domain::checked_rating(rating)
            .map_err(|_| TrackRepositoryError::InvalidData)?
            .map(i16::from);
        let (prefix, col, id) = target_parts(target);
        match rating {
            Some(r) => sqlx::query(&format!(
                "INSERT INTO {prefix}_ratings (user_id, {col}, rating) VALUES ($1, $2, $3) \
                 ON CONFLICT (user_id, {col}) DO UPDATE SET rating = EXCLUDED.rating, updated_at = CURRENT_TIMESTAMP"
            ))
            .bind(user)
            .bind(id)
            .bind(r)
            .execute(&self.pool)
            .await,
            None => sqlx::query(&format!(
                "DELETE FROM {prefix}_ratings WHERE user_id = $1 AND {col} = $2"
            ))
            .bind(user)
            .bind(id)
            .execute(&self.pool)
            .await,
        }
        .map(|_| ())
        .map_err(repository_error)
    }

    // --- Enrichment guard ---

    pub async fn enrichment_subject(
        &self,
        tx: &mut PgConnection,
        artist_id: &ArtistId,
    ) -> Result<Option<EnrichmentSubject>, TrackRepositoryError> {
        let Some((id, name, mbid)) = sqlx::query_as::<_, (Uuid, String, Option<String>)>(
            "SELECT id, name, musicbrainz_artist_id FROM artists WHERE id = $1 FOR SHARE",
        )
        .bind(artist_id.as_uuid())
        .fetch_optional(&mut *tx)
        .await
        .map_err(repository_error)?
        else {
            return Ok(None);
        };
        let identities = sqlx::query_as::<_, (String, String, String)>(
            "SELECT provider_id, source_scope, external_id FROM artist_sources \
             WHERE artist_id = $1 ORDER BY provider_id, source_scope, external_id",
        )
        .bind(id)
        .fetch_all(&mut *tx)
        .await
        .map_err(repository_error)?
        .into_iter()
        .map(|(p, s, e)| decode_source(p, s, e))
        .collect::<Result<Vec<_>, _>>()?;
        Ok(Some(EnrichmentSubject::new(
            ArtistId::from_uuid(id),
            name,
            mbid,
            identities,
        )))
    }

    // --- Library registry ---

    pub async fn find_by_label(
        &self,
        label: &str,
    ) -> Result<Option<Library>, TrackRepositoryError> {
        let row = sqlx::query_as::<_, (Uuid, i32, String)>(
            "SELECT id, numeric_id, label FROM libraries WHERE label = $1",
        )
        .bind(label)
        .fetch_optional(&self.pool)
        .await
        .map_err(repository_error)?;
        Ok(row.map(|(id, n, l)| Library::new(LibraryId::from_uuid(id), n, l)))
    }

    pub async fn insert_library(
        &self,
        label: &str,
        roots: &[PathBuf],
    ) -> Result<Library, TrackRepositoryError> {
        let mut tx = self.pool.begin().await.map_err(repository_error)?;
        let row = match sqlx::query_as::<_, (Uuid, i32, String)>(
            "INSERT INTO libraries (id, label) VALUES ($1, $2) \
             ON CONFLICT (label) DO NOTHING RETURNING id, numeric_id, label",
        )
        .bind(Uuid::now_v7())
        .bind(label)
        .fetch_optional(&mut *tx)
        .await
        .map_err(repository_error)?
        {
            Some(row) => row,
            None => sqlx::query_as::<_, (Uuid, i32, String)>(
                "SELECT id, numeric_id, label FROM libraries WHERE label = $1",
            )
            .bind(label)
            .fetch_one(&mut *tx)
            .await
            .map_err(repository_error)?,
        };
        write_roots(&mut tx, row.0, roots).await?;
        tx.commit().await.map_err(repository_error)?;
        Ok(Library::new(LibraryId::from_uuid(row.0), row.1, row.2))
    }

    pub async fn replace_roots(
        &self,
        library_id: &LibraryId,
        roots: &[PathBuf],
    ) -> Result<(), TrackRepositoryError> {
        let mut tx = self.pool.begin().await.map_err(repository_error)?;
        sqlx::query("DELETE FROM library_roots WHERE library_id = $1")
            .bind(library_id.as_uuid())
            .execute(&mut *tx)
            .await
            .map_err(repository_error)?;
        write_roots(&mut tx, *library_id.as_uuid(), roots).await?;
        tx.commit().await.map_err(repository_error)?;
        Ok(())
    }

    pub async fn list_libraries(&self) -> Result<Vec<Library>, TrackRepositoryError> {
        let rows = sqlx::query_as::<_, (Uuid, i32, String)>(
            "SELECT id, numeric_id, label FROM libraries ORDER BY numeric_id",
        )
        .fetch_all(&self.pool)
        .await
        .map_err(repository_error)?;
        Ok(rows
            .into_iter()
            .map(|(id, n, l)| Library::new(LibraryId::from_uuid(id), n, l))
            .collect())
    }

    pub async fn scopes_for_ids(
        &self,
        ids: &[LibraryId],
    ) -> Result<Vec<String>, TrackRepositoryError> {
        let ids: Vec<Uuid> = ids.iter().map(|id| *id.as_uuid()).collect();
        let rows = sqlx::query_scalar::<_, String>(
            "SELECT r.root FROM library_roots AS r JOIN libraries AS l ON l.id = r.library_id \
             WHERE r.library_id = ANY($1) ORDER BY l.numeric_id, r.root",
        )
        .bind(ids.as_slice())
        .fetch_all(&self.pool)
        .await
        .map_err(repository_error)?;
        Ok(rows
            .into_iter()
            .map(|r| encode_source_scope(&SourceScope::Named(r)))
            .collect())
    }
}

fn target_parts(target: StateTarget<'_>) -> (&'static str, &'static str, &Uuid) {
    match target {
        StateTarget::Track(id) => ("track", "track_id", id.as_uuid()),
        StateTarget::Album(id) => ("album", "album_id", id.as_uuid()),
        StateTarget::Artist(id) => ("artist", "artist_id", id.as_uuid()),
    }
}

async fn write_roots(
    tx: &mut Transaction<'_, Postgres>,
    library_id: Uuid,
    roots: &[PathBuf],
) -> Result<(), TrackRepositoryError> {
    for root in roots {
        sqlx::query(
            "INSERT INTO library_roots (library_id, root) VALUES ($1, $2) ON CONFLICT DO NOTHING",
        )
        .bind(library_id)
        .bind(root.display().to_string())
        .execute(&mut **tx)
        .await
        .map_err(repository_error)?;
    }
    Ok(())
}
