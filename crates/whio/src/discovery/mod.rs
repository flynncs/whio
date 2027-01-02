//! Discovery: similar artists and top tracks built from Postgres library/listen
//! tables and enrichment metadata.

use std::collections::{BTreeSet, HashSet};
use std::sync::Arc;

use chrono::{DateTime, Utc};
use sqlx::PgPool;
use uuid::Uuid;

use crate::library::domain::{
    ArtistId, EnrichmentSubject, MatchRecord, MatchStatus, PageLimit, ProviderId, RecordingIndex,
    SourceIdentity, SourceScope, TrackHit, TrackId,
};
use crate::library::{PostgresTrackRepository, TrackRepositoryError};
use crate::listens::{ListenExtent, ListenWindow};
use crate::metadata::domain::{
    AbsenceReason, CandidateItem, FieldId, FieldValue, Freshness, Presence,
};
use crate::metadata::{MetadataError, MetadataProfile, MetadataService};

const LISTENBRAINZ_PROVIDER: &str = "listenbrainz";
const SCAN_LIMIT: u32 = 500;
const METADATA_LANGUAGE: &str = "en";
const PERSONAL_WINDOW_SCOPE: &str = "personal listen window";
const LIBRARY_SCOPE: &str = "shared server facts, no time dimension";
const TRACK_CREDIT_PEERS_SCOPE: &str = "shared track artist credits, no time dimension";
const LIBRARY_TITLE_ORDER_SCOPE: &str = "owned tracks in title order";
const SIMILAR_TRACKS_SCOPE: &str =
    "related artists in basis rank order, local top tracks per artist";
const ALL_TIME_SCOPE: &str = "all-time play counter";

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DiscoveryBasis {
    Personal,
    Library,
    External,
}

impl DiscoveryBasis {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Personal => "personal",
            Self::Library => "library",
            Self::External => "external",
        }
    }

    pub fn parse(value: &str) -> Option<Self> {
        match value {
            "personal" => Some(Self::Personal),
            "library" => Some(Self::Library),
            "external" => Some(Self::External),
            _ => None,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum DiscoverySeed {
    Artist(ArtistId),
    Track(TrackId),
}

impl DiscoverySeed {
    pub fn track_id(&self) -> Option<&TrackId> {
        match self {
            Self::Track(id) => Some(id),
            Self::Artist(_) => None,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DiscoveryRequest {
    pub seed: DiscoverySeed,
    pub basis: DiscoveryBasis,
    pub window: Option<ListenWindow>,
    pub limit: PageLimit,
    pub user: Option<Uuid>,
}

pub type RelatedRequest = DiscoveryRequest;
pub type TopRequest = DiscoveryRequest;
pub type SimilarTracksRequest = DiscoveryRequest;

#[derive(Debug, Clone, PartialEq)]
pub struct RelatedItem {
    pub canonical: Option<ArtistId>,
    pub name: String,
    pub provider: Option<String>,
    pub external_id: Option<String>,
    pub retrieved_at: Option<DateTime<Utc>>,
    pub score: Option<f64>,
    pub rank_in_basis: u32,
    pub ranking_scope: Option<String>,
}

#[derive(Debug, Clone, PartialEq)]
pub struct TopItem {
    pub canonical: Option<TrackId>,
    pub title: String,
    pub artist: String,
    pub provider: Option<String>,
    pub external_id: Option<String>,
    pub retrieved_at: Option<DateTime<Utc>>,
    pub score: Option<f64>,
    pub rank_in_basis: u32,
    pub ranking_scope: Option<String>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FallbackReason {
    NoProviderFacts,
    ProviderStale,
    ProviderFailed,
    ProviderNotLicensed,
    ProviderCapabilityAbsent,
    ProviderIdentityUnestablished,
    ProviderCredentialMissing,
    ProviderConfigurationDisabled,
    ProviderScopeUnnamed,
    NoLocalBasis,
}

impl FallbackReason {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::NoProviderFacts => "no_provider_facts",
            Self::ProviderStale => "provider_stale",
            Self::ProviderFailed => "provider_failed",
            Self::ProviderNotLicensed => "provider_not_licensed",
            Self::ProviderCapabilityAbsent => "provider_capability_absent",
            Self::ProviderIdentityUnestablished => "provider_identity_unestablished",
            Self::ProviderCredentialMissing => "provider_credential_missing",
            Self::ProviderConfigurationDisabled => "provider_configuration_disabled",
            Self::ProviderScopeUnnamed => "provider_scope_unnamed",
            Self::NoLocalBasis => "no_local_basis",
        }
    }
}

#[derive(Debug, Clone, PartialEq)]
pub struct DiscoveryResult<T> {
    pub basis: DiscoveryBasis,
    pub window: Option<ListenExtent>,
    pub coverage_since: Option<DateTime<Utc>>,
    pub ranking_scope: Option<String>,
    pub fallback: bool,
    pub fallback_reason: Option<FallbackReason>,
    pub items: Vec<T>,
}

impl<T> DiscoveryResult<T> {
    fn build(
        basis: DiscoveryBasis,
        window: Option<ListenExtent>,
        coverage_since: Option<DateTime<Utc>>,
        scope: &str,
        items: Vec<T>,
        empty_reason: FallbackReason,
    ) -> Self {
        let fallback = items.is_empty();
        Self {
            basis,
            window,
            coverage_since,
            ranking_scope: Some(scope.to_owned()),
            fallback,
            fallback_reason: fallback.then_some(empty_reason),
            items,
        }
    }

    fn external(scope: String, items: Vec<T>) -> Self {
        Self {
            basis: DiscoveryBasis::External,
            window: None,
            coverage_since: None,
            ranking_scope: Some(scope),
            fallback: false,
            fallback_reason: None,
            items,
        }
    }

    fn fallback_to_library(reason: FallbackReason, items: Vec<T>) -> Self {
        Self {
            basis: DiscoveryBasis::Library,
            window: None,
            coverage_since: None,
            ranking_scope: Some(LIBRARY_SCOPE.to_owned()),
            fallback: true,
            fallback_reason: Some(reason),
            items,
        }
    }
}

#[derive(Debug, thiserror::Error)]
pub enum DiscoveryError {
    #[error("basis `{basis}` is not offered")]
    UnsupportedBasis { basis: &'static str },
    #[error("the discovery seed does not exist")]
    UnknownSeed,
    #[error("discovery storage is unavailable")]
    Unavailable,
    #[error("discovery repository failed")]
    Repository(#[source] TrackRepositoryError),
}

pub struct DiscoveryService {
    pool: PgPool,
    library: Arc<PostgresTrackRepository>,
    metadata: Option<Arc<MetadataService>>,
    now: DateTime<Utc>,
}

impl DiscoveryService {
    pub fn new(pool: PgPool, library: Arc<PostgresTrackRepository>) -> Self {
        Self {
            pool,
            library,
            metadata: None,
            now: Utc::now(),
        }
    }

    pub fn with_metadata(mut self, metadata: Arc<MetadataService>) -> Self {
        self.metadata = Some(metadata);
        self
    }

    pub fn at(mut self, now: DateTime<Utc>) -> Self {
        self.now = now;
        self
    }

    pub async fn related(
        &self,
        req: RelatedRequest,
    ) -> Result<DiscoveryResult<RelatedItem>, DiscoveryError> {
        let seed = self.seed_artist(&req.seed).await?;
        match req.basis {
            DiscoveryBasis::Library => {
                let items = self.query_library_related(seed.0, req.limit.get()).await?;
                Ok(DiscoveryResult::build(
                    DiscoveryBasis::Library,
                    None,
                    None,
                    TRACK_CREDIT_PEERS_SCOPE,
                    items,
                    FallbackReason::NoLocalBasis,
                ))
            }
            DiscoveryBasis::Personal => self.personal_related(seed.0, &req).await,
            DiscoveryBasis::External => self.external_related(&seed, &req).await,
        }
    }

    pub async fn top(&self, req: TopRequest) -> Result<DiscoveryResult<TopItem>, DiscoveryError> {
        let seed = self.seed_artist(&req.seed).await?;
        match req.basis {
            DiscoveryBasis::Library => {
                let items = self
                    .query_library_top(
                        seed.0,
                        req.seed.track_id().map(|t| *t.as_uuid()),
                        req.limit.get(),
                    )
                    .await?;
                Ok(DiscoveryResult::build(
                    DiscoveryBasis::Library,
                    None,
                    None,
                    LIBRARY_TITLE_ORDER_SCOPE,
                    items,
                    FallbackReason::NoLocalBasis,
                ))
            }
            DiscoveryBasis::Personal => self.personal_top(seed.0, &req).await,
            DiscoveryBasis::External => self.external_top(&seed, &req).await,
        }
    }

    pub async fn similar_tracks(
        &self,
        req: SimilarTracksRequest,
    ) -> Result<DiscoveryResult<TopItem>, DiscoveryError> {
        let seed = self.seed_artist(&req.seed).await?;
        let related = match req.basis {
            DiscoveryBasis::Library => DiscoveryResult::build(
                DiscoveryBasis::Library,
                None,
                None,
                TRACK_CREDIT_PEERS_SCOPE,
                self.query_library_related(seed.0, req.limit.get()).await?,
                FallbackReason::NoLocalBasis,
            ),
            DiscoveryBasis::Personal => self.personal_related(seed.0, &req).await?,
            DiscoveryBasis::External => {
                return Err(DiscoveryError::UnsupportedBasis {
                    basis: req.basis.as_str(),
                });
            }
        };

        let limit = req.limit.get() as usize;
        let excluded = req.seed.track_id().map(|t| *t.as_uuid());
        let mut items = Vec::new();
        let mut seen = HashSet::new();
        for cand in related.items {
            if items.len() >= limit {
                break;
            }
            let Some(artist_id) = cand.canonical else {
                continue;
            };
            for mut item in self
                .query_library_top(*artist_id.as_uuid(), excluded, req.limit.get())
                .await?
            {
                if items.len() >= limit {
                    break;
                }
                if item.canonical.clone().is_none_or(|id| !seen.insert(id)) {
                    continue;
                }
                item.rank_in_basis = items.len() as u32;
                item.ranking_scope = Some(SIMILAR_TRACKS_SCOPE.to_owned());
                items.push(item);
            }
        }
        Ok(DiscoveryResult::build(
            related.basis,
            related.window,
            related.coverage_since,
            SIMILAR_TRACKS_SCOPE,
            items,
            related
                .fallback_reason
                .unwrap_or(FallbackReason::NoLocalBasis),
        ))
    }

    async fn seed_artist(
        &self,
        seed: &DiscoverySeed,
    ) -> Result<(Uuid, String, Option<String>), DiscoveryError> {
        let row: Option<(Uuid, String, Option<String>)> = match seed {
            DiscoverySeed::Artist(id) => {
                sqlx::query_as("SELECT id, name, musicbrainz_artist_id FROM artists WHERE id = $1")
                    .bind(*id.as_uuid())
                    .fetch_optional(&self.pool)
                    .await
                    .map_err(|_| DiscoveryError::Unavailable)?
            }
            DiscoverySeed::Track(track_id) => sqlx::query_as(
                "SELECT a.id, a.name, a.musicbrainz_artist_id \
                 FROM track_artist_credits c \
                 JOIN artists a ON a.id = c.artist_id \
                 WHERE c.track_id = $1 \
                 ORDER BY c.position ASC LIMIT 1",
            )
            .bind(*track_id.as_uuid())
            .fetch_optional(&self.pool)
            .await
            .map_err(|_| DiscoveryError::Unavailable)?,
        };
        row.ok_or(DiscoveryError::UnknownSeed)
    }

    async fn query_library_related(
        &self,
        artist_id: Uuid,
        limit: u32,
    ) -> Result<Vec<RelatedItem>, DiscoveryError> {
        let rows: Vec<(Uuid, String)> = sqlx::query_as(
            "SELECT a.id, a.name \
             FROM track_artist_credits c1 \
             JOIN track_artist_credits c2 ON c2.track_id = c1.track_id \
               AND c2.artist_id IS NOT NULL AND c2.artist_id <> $1 \
             JOIN artists a ON a.id = c2.artist_id \
             WHERE c1.artist_id = $1 \
             GROUP BY a.id, a.name \
             ORDER BY COUNT(DISTINCT c1.track_id) DESC, a.id::text ASC \
             LIMIT $2",
        )
        .bind(artist_id)
        .bind(i64::from(limit))
        .fetch_all(&self.pool)
        .await
        .map_err(|_| DiscoveryError::Unavailable)?;
        Ok(related_rows(rows, TRACK_CREDIT_PEERS_SCOPE))
    }

    async fn personal_related(
        &self,
        artist_id: Uuid,
        req: &RelatedRequest,
    ) -> Result<DiscoveryResult<RelatedItem>, DiscoveryError> {
        let extent = listening_window(req.window, self.now);
        let Some(user) = req.user else {
            return Ok(DiscoveryResult::build(
                DiscoveryBasis::Personal,
                extent,
                None,
                PERSONAL_WINDOW_SCOPE,
                Vec::new(),
                FallbackReason::NoLocalBasis,
            ));
        };
        let window = req.window.unwrap_or_else(ListenWindow::unbounded);
        let rows: Vec<(Uuid, String)> = sqlx::query_as(
            "SELECT a.id, a.name \
             FROM listens l \
             JOIN track_artist_credits c1 ON c1.track_id = l.track_id AND c1.artist_id = $2 \
             JOIN track_artist_credits c2 ON c2.track_id = l.track_id \
               AND c2.artist_id IS NOT NULL AND c2.artist_id <> $2 \
             JOIN artists a ON a.id = c2.artist_id \
             WHERE l.user_id = $1 \
               AND ($3::timestamptz IS NULL OR l.listen_at >= $3) \
               AND ($4::timestamptz IS NULL OR l.listen_at <= $4) \
             GROUP BY a.id, a.name \
             ORDER BY COUNT(DISTINCT l.track_id) DESC, a.id::text ASC \
             LIMIT $5",
        )
        .bind(user)
        .bind(artist_id)
        .bind(window.since())
        .bind(window.until())
        .bind(i64::from(req.limit.get()))
        .fetch_all(&self.pool)
        .await
        .map_err(|_| DiscoveryError::Unavailable)?;

        let items = related_rows(rows, PERSONAL_WINDOW_SCOPE);
        let cov = if items.is_empty() {
            None
        } else {
            self.coverage(user, req.window).await?
        };
        Ok(DiscoveryResult::build(
            DiscoveryBasis::Personal,
            extent,
            cov,
            PERSONAL_WINDOW_SCOPE,
            items,
            FallbackReason::NoLocalBasis,
        ))
    }

    async fn query_library_top(
        &self,
        artist_id: Uuid,
        excluded: Option<Uuid>,
        limit: u32,
    ) -> Result<Vec<TopItem>, DiscoveryError> {
        let rows: Vec<(Uuid, String, String)> = sqlx::query_as(
            "SELECT t.id, t.title, COALESCE(STRING_AGG(c.name, ', ' ORDER BY c.position), '') \
             FROM tracks t \
             JOIN track_artist_credits c ON c.track_id = t.id \
             WHERE EXISTS (SELECT 1 FROM track_artist_credits mc WHERE mc.track_id = t.id AND mc.artist_id = $1) \
               AND EXISTS (SELECT 1 FROM track_sources s WHERE s.track_id = t.id AND s.provider_id = 'local') \
               AND ($2::uuid IS NULL OR t.id <> $2) \
             GROUP BY t.id, t.title \
             ORDER BY lower(t.title) ASC, t.id ASC \
             LIMIT $3",
        )
        .bind(artist_id)
        .bind(excluded)
        .bind(i64::from(limit))
        .fetch_all(&self.pool)
        .await
        .map_err(|_| DiscoveryError::Unavailable)?;

        Ok(top_rows(
            rows.into_iter().map(|(id, t, a)| (id, t, a, None)),
            LIBRARY_TITLE_ORDER_SCOPE,
        ))
    }

    async fn personal_top(
        &self,
        artist_id: Uuid,
        req: &TopRequest,
    ) -> Result<DiscoveryResult<TopItem>, DiscoveryError> {
        let Some(user) = req.user else {
            return Ok(DiscoveryResult::build(
                DiscoveryBasis::Personal,
                listening_window(req.window, self.now),
                None,
                PERSONAL_WINDOW_SCOPE,
                Vec::new(),
                FallbackReason::NoLocalBasis,
            ));
        };
        let window = req.window.unwrap_or_else(ListenWindow::unbounded);
        let excluded = req.seed.track_id().map(|t| *t.as_uuid());
        let (rows, scope, extent): (Vec<ScoredTrackRow>, &str, Option<ListenExtent>) = if window
            .is_unbounded()
        {
            let rows = sqlx::query_as(
                    "SELECT t.id, t.title, COALESCE(STRING_AGG(c.name, ', ' ORDER BY c.position), ''), p.play_count::bigint \
                     FROM track_play_stats p \
                     JOIN tracks t ON t.id = p.track_id \
                     JOIN track_artist_credits c ON c.track_id = t.id \
                     WHERE p.user_id = $1 AND p.play_count > 0 \
                       AND EXISTS (SELECT 1 FROM track_artist_credits mc WHERE mc.track_id = t.id AND mc.artist_id = $2) \
                       AND EXISTS (SELECT 1 FROM track_sources s WHERE s.track_id = t.id AND s.provider_id = 'local') \
                       AND ($3::uuid IS NULL OR t.id <> $3) \
                     GROUP BY t.id, t.title, p.play_count \
                     ORDER BY p.play_count DESC, t.id::text ASC \
                     LIMIT $4",
                )
                .bind(user)
                .bind(artist_id)
                .bind(excluded)
                .bind(i64::from(req.limit.get()))
                .fetch_all(&self.pool)
                .await
                .map_err(|_| DiscoveryError::Unavailable)?;
            (rows, ALL_TIME_SCOPE, None)
        } else {
            let rows = sqlx::query_as(
                    "SELECT t.id, t.title, COALESCE(STRING_AGG(c.name, ', ' ORDER BY c.position), ''), COUNT(*)::bigint AS cnt \
                     FROM listens l \
                     JOIN tracks t ON t.id = l.track_id \
                     JOIN track_artist_credits c ON c.track_id = t.id \
                     WHERE l.user_id = $1 \
                       AND ($4::timestamptz IS NULL OR l.listen_at >= $4) \
                       AND ($5::timestamptz IS NULL OR l.listen_at <= $5) \
                       AND EXISTS (SELECT 1 FROM track_artist_credits mc WHERE mc.track_id = t.id AND mc.artist_id = $2) \
                       AND EXISTS (SELECT 1 FROM track_sources s WHERE s.track_id = t.id AND s.provider_id = 'local') \
                       AND ($3::uuid IS NULL OR t.id <> $3) \
                     GROUP BY t.id, t.title \
                     ORDER BY cnt DESC, t.id::text ASC \
                     LIMIT $6",
                )
                .bind(user)
                .bind(artist_id)
                .bind(excluded)
                .bind(window.since())
                .bind(window.until())
                .bind(i64::from(req.limit.get()))
                .fetch_all(&self.pool)
                .await
                .map_err(|_| DiscoveryError::Unavailable)?;
            (
                rows,
                PERSONAL_WINDOW_SCOPE,
                listening_window(req.window, self.now),
            )
        };

        let items = top_rows(
            rows.into_iter()
                .map(|(id, t, a, s)| (id, t, a, Some(s as f64))),
            scope,
        );
        Ok(DiscoveryResult::build(
            DiscoveryBasis::Personal,
            extent,
            self.coverage(user, req.window).await?,
            scope,
            items,
            FallbackReason::NoLocalBasis,
        ))
    }

    async fn coverage(
        &self,
        user: Uuid,
        window: Option<ListenWindow>,
    ) -> Result<Option<DateTime<Utc>>, DiscoveryError> {
        let marker: Option<DateTime<Utc>> =
            sqlx::query_scalar("SELECT started_at FROM listen_marks WHERE user_id = $1")
                .bind(user)
                .fetch_optional(&self.pool)
                .await
                .map_err(|_| DiscoveryError::Unavailable)?;
        Ok(window
            .unwrap_or_else(ListenWindow::unbounded)
            .covered_start(marker))
    }

    async fn external_related(
        &self,
        artist: &(Uuid, String, Option<String>),
        req: &RelatedRequest,
    ) -> Result<DiscoveryResult<RelatedItem>, DiscoveryError> {
        let facts = match self.provider_candidates(artist, FieldId::Similar).await? {
            Ok(facts) => facts,
            Err(reason) => {
                let items = self
                    .query_library_related(artist.0, req.limit.get())
                    .await?;
                return Ok(DiscoveryResult::fallback_to_library(reason, items));
            }
        };

        let mut items = Vec::new();
        for (rank, cand) in facts.candidates.into_iter().enumerate() {
            let found: Option<Uuid> = match cand.external_id.as_deref() {
                Some(ext) => sqlx::query_scalar(
                    "SELECT artist_id FROM artist_sources \
                     WHERE provider_id = $1 AND source_scope = 'global' AND external_id = $2",
                )
                .bind(&facts.provider)
                .bind(ext)
                .fetch_optional(&self.pool)
                .await
                .map_err(|_| DiscoveryError::Unavailable)?,
                None => None,
            };
            let canonical = match found {
                Some(id) if id != artist.0 => Some(ArtistId::from_uuid(id)),
                Some(_) => continue,
                None => None,
            };
            items.push(RelatedItem {
                canonical,
                name: cand.name,
                provider: Some(facts.provider.clone()),
                external_id: cand.external_id,
                retrieved_at: Some(facts.retrieved_at),
                score: cand.score,
                rank_in_basis: rank as u32,
                ranking_scope: Some(facts.scope.clone()),
            });
        }
        items.truncate(req.limit.get() as usize);

        Ok(DiscoveryResult::external(facts.scope, items))
    }

    async fn external_top(
        &self,
        artist: &(Uuid, String, Option<String>),
        req: &TopRequest,
    ) -> Result<DiscoveryResult<TopItem>, DiscoveryError> {
        let facts = match self.provider_candidates(artist, FieldId::TopTracks).await? {
            Ok(facts) => facts,
            Err(reason) => {
                let items = self
                    .query_library_top(
                        artist.0,
                        req.seed.track_id().map(|t| *t.as_uuid()),
                        req.limit.get(),
                    )
                    .await?;
                return Ok(DiscoveryResult::fallback_to_library(reason, items));
            }
        };

        let records: Vec<MatchRecord> = facts.candidates.iter().filter_map(remote_record).collect();
        let keys: Vec<String> = records
            .iter()
            .map(MatchRecord::retrieval_key)
            .collect::<BTreeSet<_>>()
            .into_iter()
            .collect();
        let local = self
            .library
            .dedup_candidates(&keys, SCAN_LIMIT)
            .await
            .map_err(map_error)?;
        let index = RecordingIndex::new(local.iter().map(local_record).collect());
        let now = self.now.timestamp();
        let mut items = Vec::new();
        for (rank, cand) in facts.candidates.into_iter().enumerate() {
            let ext = cand.external_id.clone();
            let canonical = ext
                .as_deref()
                .and_then(|id| records.iter().find(|r| r.id() == id))
                .map(|r| index.match_record(r, now))
                .filter(|d| d.status() == MatchStatus::Verified)
                .and_then(|d| d.target().and_then(|t| t.parse::<TrackId>().ok()));
            if canonical.is_some() && canonical.as_ref() == req.seed.track_id() {
                continue;
            }
            items.push(TopItem {
                canonical,
                title: cand.name,
                artist: cand.artists.join(", "),
                provider: Some(facts.provider.clone()),
                external_id: ext,
                retrieved_at: Some(facts.retrieved_at),
                score: cand.score,
                rank_in_basis: rank as u32,
                ranking_scope: Some(facts.scope.clone()),
            });
        }
        items.truncate(req.limit.get() as usize);

        Ok(DiscoveryResult::external(facts.scope, items))
    }

    async fn provider_candidates(
        &self,
        artist: &(Uuid, String, Option<String>),
        field: FieldId,
    ) -> Result<Result<ProviderFacts, FallbackReason>, DiscoveryError> {
        let Some(metadata) = self.metadata.as_ref() else {
            return Ok(Err(FallbackReason::NoProviderFacts));
        };
        let src_rows: Vec<(String, String, String)> = sqlx::query_as(
            "SELECT provider_id, source_scope, external_id FROM artist_sources WHERE artist_id = $1",
        )
        .bind(artist.0)
        .fetch_all(&self.pool)
        .await
        .map_err(|_| DiscoveryError::Unavailable)?;
        let identities = src_rows
            .into_iter()
            .filter_map(|(p, s, e)| {
                let pid = ProviderId::new(p).ok()?;
                let scope = if s == "global" {
                    SourceScope::Global
                } else {
                    SourceScope::Named(s)
                };
                SourceIdentity::new(pid, scope, e).ok()
            })
            .collect();
        let subject = EnrichmentSubject::new(
            ArtistId::from_uuid(artist.0),
            artist.1.clone(),
            artist.2.clone(),
            identities,
        );
        let record = match metadata
            .read_artist(
                &subject,
                &MetadataProfile::artist_display(),
                METADATA_LANGUAGE,
                self.now,
            )
            .await
        {
            Ok(record) => record,
            Err(MetadataError::Disabled | MetadataError::DisabledSource) => {
                return Ok(Err(FallbackReason::ProviderNotLicensed));
            }
            Err(MetadataError::ProviderUnavailable) => {
                return Ok(Err(FallbackReason::ProviderFailed));
            }
            Err(MetadataError::Unavailable | MetadataError::InvalidData) => {
                return Err(DiscoveryError::Unavailable);
            }
        };
        let Some(entry) = record.fields.iter().find(|e| e.field == field) else {
            return Ok(Err(FallbackReason::NoProviderFacts));
        };
        if entry.presence == Presence::Absent {
            return Ok(Err(absence_reason(entry.absence)));
        }
        match entry.freshness {
            Freshness::Failed(_) => return Ok(Err(FallbackReason::ProviderFailed)),
            Freshness::Stale => return Ok(Err(FallbackReason::ProviderStale)),
            Freshness::Fresh | Freshness::Unrequested => {}
        }
        let candidates = match entry.value.as_ref() {
            Some(FieldValue::Candidates(c)) if !c.is_empty() => c.clone(),
            _ => return Ok(Err(FallbackReason::NoProviderFacts)),
        };
        let provider = entry
            .source
            .as_ref()
            .map(|s| s.provider_id.clone())
            .unwrap_or_default();
        if provider.is_empty() {
            return Ok(Err(FallbackReason::NoProviderFacts));
        }
        if provider == LISTENBRAINZ_PROVIDER
            && !entry
                .licence
                .as_ref()
                .is_some_and(|t| t.redistribution_allowed)
        {
            return Ok(Err(FallbackReason::ProviderNotLicensed));
        }
        let Some(scope) = candidates
            .iter()
            .filter_map(|c| c.ranking_scope.as_deref())
            .find(|s| !s.is_empty())
            .map(str::to_owned)
        else {
            return Ok(Err(FallbackReason::ProviderScopeUnnamed));
        };
        Ok(Ok(ProviderFacts {
            candidates,
            provider,
            scope,
            retrieved_at: entry.retrieved_at.unwrap_or(self.now),
        }))
    }
}

type ScoredTrackRow = (Uuid, String, String, i64);

struct ProviderFacts {
    candidates: Vec<CandidateItem>,
    provider: String,
    scope: String,
    retrieved_at: DateTime<Utc>,
}

fn top_rows(
    rows: impl Iterator<Item = (Uuid, String, String, Option<f64>)>,
    scope: &str,
) -> Vec<TopItem> {
    rows.enumerate()
        .map(|(rank, (id, title, artist, score))| TopItem {
            canonical: Some(TrackId::from_uuid(id)),
            title,
            artist,
            provider: None,
            external_id: None,
            retrieved_at: None,
            score,
            rank_in_basis: rank as u32,
            ranking_scope: Some(scope.to_owned()),
        })
        .collect()
}

fn related_rows(rows: Vec<(Uuid, String)>, scope: &str) -> Vec<RelatedItem> {
    rows.into_iter()
        .enumerate()
        .map(|(rank, (id, name))| RelatedItem {
            canonical: Some(ArtistId::from_uuid(id)),
            name,
            provider: None,
            external_id: None,
            retrieved_at: None,
            score: None,
            rank_in_basis: rank as u32,
            ranking_scope: Some(scope.to_owned()),
        })
        .collect()
}

fn remote_record(c: &CandidateItem) -> Option<MatchRecord> {
    let ext = c.external_id.as_ref()?;
    Some(MatchRecord::new(
        ext.clone(),
        c.name.clone(),
        c.artists.clone(),
        c.duration_ms,
        c.release_name.clone().unwrap_or_default(),
        c.recording_id.clone().or_else(|| c.external_id.clone()),
        c.isrc.clone(),
        None,
        true,
    ))
}

fn local_record(hit: &TrackHit) -> MatchRecord {
    MatchRecord::new(
        hit.track().id().to_string(),
        hit.track().title(),
        hit.track()
            .artists()
            .iter()
            .map(|a| a.name().to_owned())
            .collect(),
        hit.track().duration_ms(),
        hit.album()
            .map(|a| a.title().to_owned())
            .unwrap_or_default(),
        hit.track().musicbrainz_recording_id().map(str::to_owned),
        hit.track().isrc().map(str::to_owned),
        None,
        true,
    )
}

pub fn absence_reason(absence: Option<AbsenceReason>) -> FallbackReason {
    match absence {
        Some(AbsenceReason::NotLicensed) => FallbackReason::ProviderNotLicensed,
        Some(AbsenceReason::CapabilityAbsent) => FallbackReason::ProviderCapabilityAbsent,
        Some(AbsenceReason::IdentityUnestablished) => FallbackReason::ProviderIdentityUnestablished,
        Some(AbsenceReason::CredentialMissing) => FallbackReason::ProviderCredentialMissing,
        Some(AbsenceReason::StaleAbsent) => FallbackReason::ProviderStale,
        _ => FallbackReason::NoProviderFacts,
    }
}

fn listening_window(window: Option<ListenWindow>, now: DateTime<Utc>) -> Option<ListenExtent> {
    let window = window?;
    if window.is_unbounded() {
        return None;
    }
    let span = window
        .until()
        .unwrap_or(now)
        .signed_duration_since(window.since().unwrap_or(now))
        .num_milliseconds()
        .max(0);
    Some(ListenExtent::new(
        0,
        u64::try_from(span).unwrap_or_default(),
        true,
    ))
}

fn map_error(error: TrackRepositoryError) -> DiscoveryError {
    match error {
        TrackRepositoryError::Unavailable => DiscoveryError::Unavailable,
        error => DiscoveryError::Repository(error),
    }
}
