use std::{collections::HashSet, sync::Arc, time::Duration};

use chrono::{DateTime, Utc};
use sqlx::PgPool;
use uuid::Uuid;

use crate::library::{
    PostgresTrackRepository,
    artwork::CoverArtTarget,
    catalogue::{ArtistDetail, CatalogueError, LibraryService, ProviderError},
    domain::{ArtistId, EnrichmentSubject, ProviderId, SourceIdentity},
};
use crate::metadata::{
    domain::{
        self, AbsenceReason, AttemptError, Attribution, Disagreement, EntityKey, FactSource,
        FieldEntry, FieldId, FieldOrder, FieldValue, ImageFact, LicenceAssertion, LicenceTerms,
        MUSICBRAINZ, MatchBasis, MetadataEntityKind, MetadataRecord, MetricFact, Presence,
        StoredAttempt, StoredFact, SubjectFacts, SubjectKey,
    },
    jobs::MetadataRefreshV1,
    providers::{CapabilitySnapshot, DocumentProviders, Snapshot},
    store,
};
use crate::platform::jobs::Enqueued;

pub const ARTIST_DISPLAY_PROFILE: &str = "artist-display.v1";
pub const METADATA_ADAPTER_VERSION: &str = "v1";
pub const ARTIST_DISPLAY_OPERATION: &str = "metadata.artist.display";
pub const MAX_DEFERRAL_HOURS: i64 = 24;
pub const MAX_TEXT_BYTES: usize = 65_536;
pub const MAX_SUMMARY_BYTES: usize = 4_096;
pub const MAX_TAG_BYTES: usize = 32 * 128;
pub const MAX_URL_BYTES: usize = 2_048;
pub const MAX_CANDIDATES: usize = 50;

pub const ARTIST_DISPLAY_FIELDS: [FieldId; 16] = [
    FieldId::IdentityName,
    FieldId::IdentityMbid,
    FieldId::IdentityDescription,
    FieldId::BiographySummary,
    FieldId::BiographyContent,
    FieldId::BiographyLanguage,
    FieldId::ImagePortrait,
    FieldId::ImageWide,
    FieldId::PageUrl,
    FieldId::Tag,
    FieldId::Similar,
    FieldId::TopTracks,
    FieldId::MetricListeners,
    FieldId::MetricPlays,
    FieldId::MetricListen,
    FieldId::MetricListener,
];

#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum MetadataError {
    #[error("metadata is disabled")]
    Disabled,
    #[error("metadata storage is unavailable")]
    Unavailable,
    #[error("metadata data is invalid")]
    InvalidData,
    #[error("the addressed metadata source is disabled")]
    DisabledSource,
    #[error("the metadata provider is unavailable")]
    ProviderUnavailable,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RefreshOutcome {
    Inserted,
    Coalesced,
    Deferred,
    Unavailable,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RefreshReason {
    Read,
    Discovery,
    Manual,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RefreshPhase {
    Idle,
    Pending,
    Running,
    Deferred,
    Unavailable,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RefreshState {
    pub phase: RefreshPhase,
    pub identity_revision: String,
    pub job_id: Option<i64>,
}

#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct MetadataProfile(String);

impl MetadataProfile {
    pub fn artist_display() -> Self {
        Self(ARTIST_DISPLAY_PROFILE.to_owned())
    }

    pub fn parse(value: &str) -> Option<Self> {
        (value == ARTIST_DISPLAY_PROFILE).then(|| Self(value.to_owned()))
    }

    pub fn as_str(&self) -> &str {
        &self.0
    }

    pub fn fields(&self) -> &'static [FieldId] {
        &ARTIST_DISPLAY_FIELDS
    }
}

#[derive(Debug, Clone, PartialEq)]
pub struct DocumentOutcome {
    pub address: SourceIdentity,
    pub source_revision: Option<String>,
    pub retrieved_at: DateTime<Utc>,
    pub candidates: Vec<DocumentCandidate>,
    pub errors: Vec<DocumentFieldError>,
}

#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum DocumentError {
    #[error("the addressed source does not serve this document")]
    Unsupported,
    #[error("the addressed identity does not exist at the source")]
    NotFound,
    #[error("the addressed source is unavailable")]
    Unavailable { retry_after: Option<Duration> },
    #[error("the addressed source answered a malformed document")]
    Malformed,
    #[error("the addressed source could not resolve the identity")]
    ResolutionFailed,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DocumentFieldError {
    pub field: FieldId,
    pub code: String,
    pub retryable: bool,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CandidateSource {
    pub provider_id: String,
    pub external_id: String,
    pub url: Option<String>,
    pub match_basis: MatchBasis,
}

#[derive(Debug, Clone, PartialEq)]
pub struct DocumentCandidate {
    pub field: FieldId,
    pub source: CandidateSource,
    pub value: FieldValue,
    pub language: Option<String>,
    pub licence: LicenceAssertion,
    pub attribution: Option<Attribution>,
    pub source_url: Option<String>,
    pub rank: Option<u32>,
    pub score: Option<f64>,
    pub image: Option<ImageFact>,
    pub metric: Option<MetricFact>,
}

pub(crate) enum RefreshResult {
    Applied,
    Deferred(Duration),
    IdentityUnestablished,
}

pub struct ArtistInformation {
    pub artist: ArtistDetail,
    pub metadata: MetadataRecord,
    pub cover_art: String,
    pub refresh: RefreshStatus,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RefreshStatus {
    pub state: RefreshState,
    pub outcome: Option<RefreshOutcome>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RefreshDemand {
    ReadOnly,
    RequestIfDue,
    Force,
}

pub struct MetadataService {
    pool: PgPool,
    guard: Arc<PostgresTrackRepository>,
    max_stored_bytes: u64,
    documents: Arc<DocumentProviders>,
    capabilities: Arc<CapabilitySnapshot>,
    order: FieldOrder,
    adapter_version: String,
    use_jitter: bool,
}

impl MetadataService {
    #[allow(clippy::too_many_arguments)]
    pub fn new(
        pool: PgPool,
        guard: Arc<PostgresTrackRepository>,
        max_stored_bytes: u64,
        documents: Arc<DocumentProviders>,
        capabilities: Arc<CapabilitySnapshot>,
        order: FieldOrder,
        adapter_version: String,
        use_jitter: bool,
    ) -> Self {
        Self {
            pool,
            guard,
            max_stored_bytes,
            documents,
            capabilities,
            order,
            adapter_version,
            use_jitter,
        }
    }

    pub async fn read_artist(
        &self,
        subject: &EnrichmentSubject,
        profile: &MetadataProfile,
        language: &str,
        now: DateTime<Utc>,
    ) -> Result<MetadataRecord, MetadataError> {
        let stored = store::read_subject(&self.pool, &self.subject_key(subject, language)).await?;
        let advertised = self.capabilities.held(now).unwrap_or_default();
        let established = established(subject);
        let mut fields = Vec::with_capacity(profile.fields().len());
        let mut disagreements = Vec::new();

        for &field in profile.fields() {
            let field_facts = facts_for(&stored, field);
            let field_attempts = attempts_for(&stored, field);
            let selection = domain::select(&field_facts, &self.order);
            let latest_attempt = field_attempts
                .iter()
                .max_by_key(|a| a.attempted_at)
                .cloned();
            let latest_fact_at = field_facts.iter().map(|f| f.fetched_at).max();
            let retrieved_at = latest_fact_at
                .into_iter()
                .chain(latest_attempt.as_ref().and_then(|a| a.fetched_at))
                .max();
            let winner = selection.winner;
            let absence = if !field_facts.is_empty() {
                None
            } else if !established {
                Some(AbsenceReason::IdentityUnestablished)
            } else {
                let configured = self.order.sources(field);
                if !configured.is_empty() && advertised.enabled_sources(configured).is_empty() {
                    Some(AbsenceReason::CapabilityAbsent)
                } else {
                    domain::absence(&field_facts, &field_attempts, field.ttl(), now)
                }
            };
            if !selection.disagreements.is_empty() {
                disagreements.push(Disagreement {
                    field,
                    sources: selection
                        .disagreements
                        .iter()
                        .map(|f| f.source.clone())
                        .collect(),
                });
            }
            fields.push(FieldEntry {
                field,
                presence: if field_facts.is_empty() {
                    Presence::Absent
                } else {
                    Presence::Present
                },
                value: winner.map(|w| w.value.clone()),
                source: winner.map(|w| w.source.clone()),
                licence: winner.map(|w| w.licence.clone()),
                attribution: winner.and_then(|w| w.attribution.clone()),
                bytes: winner.and_then(|w| w.bytes),
                facts: field_facts,
                freshness: domain::freshness(
                    latest_fact_at,
                    latest_attempt.as_ref(),
                    field.ttl(),
                    now,
                ),
                attempt: latest_attempt,
                retrieved_at,
                absence,
            });
        }

        Ok(MetadataRecord {
            entity: EntityKey::new(MetadataEntityKind::Artist, *subject.artist_id().as_uuid()),
            display_name: subject.name().to_owned(),
            identity: subject.musicbrainz_artist_id().map(|mbid| FactSource {
                provider_id: MUSICBRAINZ.to_owned(),
                external_id: mbid.to_owned(),
                url: None,
                match_basis: MatchBasis::Identifier,
            }),
            fields,
            contested: !disagreements.is_empty(),
            disagreements,
            generated_at: now,
        })
    }

    pub async fn request_refresh(
        &self,
        subject: &EnrichmentSubject,
        profile: &MetadataProfile,
        language: &str,
        reason: RefreshReason,
    ) -> Result<RefreshOutcome, MetadataError> {
        let now = Utc::now();
        let adv = self.capabilities.current(now).await.unwrap_or_default();
        let fields = profile.fields();
        if !fields.iter().any(|&f| self.has_source(subject, &adv, f)) {
            return Ok(RefreshOutcome::Unavailable);
        }
        let stored = store::read_subject(&self.pool, &self.subject_key(subject, language)).await?;
        let due = fields.iter().any(|&f| {
            self.has_source(subject, &adv, f)
                && domain::is_due(
                    &facts_for(&stored, f),
                    &attempts_for(&stored, f),
                    f.ttl(),
                    self.use_jitter,
                    now,
                )
        });
        tracing::debug!(?reason, artist_id = %subject.artist_id().as_uuid(), "metadata refresh requested");
        if !due {
            return Ok(RefreshOutcome::Deferred);
        }
        match crate::metadata::jobs::request(&self.pool, &payload(subject, profile, language)).await
        {
            Ok(Enqueued::Inserted { .. }) => Ok(RefreshOutcome::Inserted),
            Ok(Enqueued::Coalesced) => Ok(RefreshOutcome::Coalesced),
            Err(_) => Err(MetadataError::Unavailable),
        }
    }

    pub async fn refresh_state(
        &self,
        subject: &EnrichmentSubject,
        profile: &MetadataProfile,
        language: &str,
    ) -> Result<RefreshState, MetadataError> {
        let advertised = self.capabilities.held(Utc::now()).unwrap_or_default();
        let identity_revision = subject.identity_revision().to_owned();
        if !profile
            .fields()
            .iter()
            .any(|&f| self.has_source(subject, &advertised, f))
        {
            return Ok(RefreshState {
                phase: RefreshPhase::Unavailable,
                identity_revision,
                job_id: None,
            });
        }
        let observed = crate::metadata::jobs::phase(
            &self.pool,
            payload(subject, profile, language).operation_id,
        )
        .await
        .map_err(|_| MetadataError::Unavailable)?;
        Ok(match observed {
            Some(o) => RefreshState {
                phase: o.phase,
                identity_revision,
                job_id: Some(o.job_id),
            },
            None => RefreshState {
                phase: RefreshPhase::Idle,
                identity_revision,
                job_id: None,
            },
        })
    }

    pub(crate) async fn refresh(
        &self,
        subject: &EnrichmentSubject,
        profile: &MetadataProfile,
        language: &str,
        requested_at: DateTime<Utc>,
        now: DateTime<Utc>,
    ) -> Result<RefreshResult, MetadataError> {
        if !established(subject) {
            return Ok(RefreshResult::IdentityUnestablished);
        }
        let advertised = self.capabilities.current(now).await.unwrap_or_default();
        let stored = store::read_subject(&self.pool, &self.subject_key(subject, language)).await?;
        let pending: Vec<FieldId> = profile
            .fields()
            .iter()
            .copied()
            .filter(|&f| {
                domain::is_due(
                    &facts_for(&stored, f),
                    &attempts_for(&stored, f),
                    f.ttl(),
                    self.use_jitter,
                    now,
                ) && self.has_source(subject, &advertised, f)
            })
            .collect();
        if pending.is_empty() {
            return Ok(RefreshResult::Applied);
        }

        let mut sources: Vec<&SourceIdentity> = Vec::new();
        for &field in &pending {
            for id in self.eligible_sources(subject, &advertised, field) {
                if !sources.iter().any(|s| s.provider_id() == id.provider_id()) {
                    sources.push(id);
                }
            }
        }

        let mut written = HashSet::new();
        let mut connected = false;
        for identity in sources {
            let pid = identity.provider_id().as_str();
            let asked: Vec<FieldId> = pending
                .iter()
                .copied()
                .filter(|&f| {
                    !written.contains(&f)
                        && self
                            .eligible_sources(subject, &advertised, f)
                            .any(|id| id.provider_id().as_str() == pid)
                })
                .collect();
            if asked.is_empty() {
                continue;
            }
            match self
                .documents
                .fetch(identity, profile, language, &asked)
                .await
            {
                Err(DocumentError::Unsupported) => continue,
                Err(DocumentError::Unavailable { retry_after: None }) => {
                    return Err(MetadataError::ProviderUnavailable);
                }
                Err(DocumentError::Unavailable {
                    retry_after: Some(retry_after),
                }) => {
                    connected = true;
                    self.record_failures(&asked, subject, language, pid, "provider_unavailable")
                        .await?;
                    let deadline = requested_at + chrono::Duration::hours(MAX_DEFERRAL_HOURS);
                    if now < deadline {
                        let remaining = (deadline - now).to_std().unwrap_or_default();
                        return Ok(RefreshResult::Deferred(retry_after.min(remaining)));
                    }
                }
                Err(err) => {
                    connected = true;
                    let class = match err {
                        DocumentError::NotFound => "source_not_found",
                        DocumentError::Malformed | DocumentError::ResolutionFailed => {
                            "resolution_failed"
                        }
                        _ => "provider_unavailable",
                    };
                    self.record_failures(&asked, subject, language, pid, class)
                        .await?;
                }
                Ok(doc) if doc.address != *identity => {
                    connected = true;
                    self.record_failures(&asked, subject, language, pid, "address_mismatch")
                        .await?;
                }
                Ok(doc) => {
                    connected = true;
                    self.apply_document(subject, language, &advertised, &doc, &asked, &mut written)
                        .await?;
                }
            }
            if pending.iter().all(|f| written.contains(f)) {
                break;
            }
        }
        if !connected && pending.iter().any(|f| !written.contains(f)) {
            return Err(MetadataError::DisabledSource);
        }
        Ok(RefreshResult::Applied)
    }

    async fn apply_document(
        &self,
        subject: &EnrichmentSubject,
        language: &str,
        advertised: &Snapshot,
        doc: &DocumentOutcome,
        asked: &[FieldId],
        written: &mut HashSet<FieldId>,
    ) -> Result<(), MetadataError> {
        let pid = doc.address.provider_id().as_str();
        let mut handled = HashSet::new();
        for error in &doc.errors {
            if asked.contains(&error.field) && !written.contains(&error.field) {
                self.record_failures(&[error.field], subject, language, pid, &error.code)
                    .await?;
                handled.insert(error.field);
            }
        }
        for candidate in &doc.candidates {
            if !asked.contains(&candidate.field)
                || written.contains(&candidate.field)
                || handled.contains(&candidate.field)
            {
                continue;
            }
            let terms = match validate_candidate(advertised, candidate) {
                Ok(t) => t,
                Err(true) => {
                    let err = AttemptError {
                        class: AbsenceReason::FieldTooLarge.as_str().to_owned(),
                        message: "the value exceeds the field's size bound".to_owned(),
                    };
                    store::record_guarded_attempt(
                        &self.pool,
                        &self.guard,
                        subject,
                        candidate.field,
                        language,
                        pid,
                        Utc::now(),
                        Some(&err),
                    )
                    .await?;
                    handled.insert(candidate.field);
                    continue;
                }
                Err(false) => {
                    handled.insert(candidate.field);
                    continue;
                }
            };
            if store::commit_fact(
                &self.pool,
                &self.guard,
                self.max_stored_bytes,
                subject,
                &self.adapter_version,
                language,
                doc.retrieved_at,
                candidate,
                &terms,
            )
            .await?
            {
                written.insert(candidate.field);
            }
            handled.insert(candidate.field);
        }
        for &field in asked {
            if written.contains(&field) || handled.contains(&field) {
                continue;
            }
            store::record_guarded_attempt(
                &self.pool,
                &self.guard,
                subject,
                field,
                language,
                pid,
                doc.retrieved_at,
                None,
            )
            .await?;
        }
        Ok(())
    }

    async fn record_failures(
        &self,
        asked: &[FieldId],
        subject: &EnrichmentSubject,
        language: &str,
        provider_id: &str,
        class: &str,
    ) -> Result<(), MetadataError> {
        let err = AttemptError {
            class: class.to_owned(),
            message: class.to_owned(),
        };
        let now = Utc::now();
        for &field in asked {
            store::record_guarded_attempt(
                &self.pool,
                &self.guard,
                subject,
                field,
                language,
                provider_id,
                now,
                Some(&err),
            )
            .await?;
        }
        Ok(())
    }

    fn subject_key(&self, subject: &EnrichmentSubject, language: &str) -> SubjectKey {
        SubjectKey {
            entity_kind: MetadataEntityKind::Artist,
            entity_id: *subject.artist_id().as_uuid(),
            identity_revision: subject.identity_revision().to_owned(),
            language: language.to_owned(),
            adapter_version: self.adapter_version.clone(),
        }
    }

    fn has_source(
        &self,
        subject: &EnrichmentSubject,
        advertised: &Snapshot,
        field: FieldId,
    ) -> bool {
        self.eligible_sources(subject, advertised, field)
            .next()
            .is_some()
    }

    fn eligible_sources<'a>(
        &'a self,
        subject: &'a EnrichmentSubject,
        advertised: &'a Snapshot,
        field: FieldId,
    ) -> impl Iterator<Item = &'a SourceIdentity> {
        self.order.sources(field).iter().filter_map(move |pid| {
            advertised
                .advertised(pid)
                .then(|| {
                    subject
                        .identities()
                        .iter()
                        .find(|id| id.provider_id().as_str() == pid)
                })
                .flatten()
        })
    }
}

pub async fn artist_information(
    library: &LibraryService,
    metadata: Option<&MetadataService>,
    artist_id: &ArtistId,
    user: Option<&Uuid>,
    profile: &MetadataProfile,
    language: &str,
    refresh: RefreshDemand,
) -> Result<Option<ArtistInformation>, CatalogueError> {
    let Some(artist) = library.artist_detail(artist_id, user).await? else {
        return Ok(None);
    };
    let metadata = metadata.ok_or(CatalogueError::Provider(ProviderError::Disabled))?;
    let Some(subject) = library.enrichment_subject(artist_id).await? else {
        return Ok(None);
    };
    let map_err = |e: MetadataError| match e {
        MetadataError::Disabled => CatalogueError::Provider(ProviderError::Disabled),
        MetadataError::InvalidData => {
            CatalogueError::Provider(ProviderError::malformed(MetadataError::InvalidData))
        }
        _ => CatalogueError::Provider(ProviderError::ProviderUnavailable),
    };
    let record = metadata
        .read_artist(&subject, profile, language, Utc::now())
        .await
        .map_err(map_err)?;
    let outcome = match refresh {
        RefreshDemand::ReadOnly => None,
        RefreshDemand::RequestIfDue => Some(
            metadata
                .request_refresh(&subject, profile, language, RefreshReason::Read)
                .await
                .map_err(map_err)?,
        ),
        RefreshDemand::Force => Some(
            metadata
                .request_refresh(&subject, profile, language, RefreshReason::Manual)
                .await
                .map_err(map_err)?,
        ),
    };
    let state = metadata
        .refresh_state(&subject, profile, language)
        .await
        .map_err(map_err)?;
    Ok(Some(ArtistInformation {
        artist,
        metadata: record,
        cover_art: CoverArtTarget::artist(artist_id).encode(),
        refresh: RefreshStatus { state, outcome },
    }))
}

fn validate_candidate(advertised: &Snapshot, c: &DocumentCandidate) -> Result<LicenceTerms, bool> {
    if c.value.kind() != c.field.kind()
        || ProviderId::new(c.source.provider_id.clone()).is_err()
        || !advertised.advertised(&c.source.provider_id)
        || c.source.external_id.is_empty()
        || c.source.external_id.len() > 512
        || c.source
            .url
            .iter()
            .chain(c.source_url.iter())
            .any(|u| u.len() > MAX_URL_BYTES)
        || c.rank.is_some_and(|r| r >= MAX_CANDIDATES as u32)
        || c.score.is_some_and(|s| !s.is_finite() || s < 0.0)
    {
        return Err(false);
    }
    let too_large = match &c.value {
        FieldValue::Text(t) => {
            t.len()
                > match c.field {
                    FieldId::BiographySummary => MAX_SUMMARY_BYTES,
                    FieldId::Tag => MAX_TAG_BYTES,
                    _ => MAX_TEXT_BYTES,
                }
        }
        FieldValue::Reference(r) => r.len() > MAX_URL_BYTES,
        FieldValue::Count(_) | FieldValue::Candidates(_) => false,
    };
    if too_large {
        return Err(true);
    }
    domain::resolve_licence(&c.licence, domain::registry()).ok_or(false)
}

fn payload(
    subject: &EnrichmentSubject,
    profile: &MetadataProfile,
    language: &str,
) -> MetadataRefreshV1 {
    MetadataRefreshV1::for_artist(
        *subject.artist_id().as_uuid(),
        subject.identity_revision(),
        language,
        profile.as_str(),
    )
}

fn facts_for(stored: &SubjectFacts, field: FieldId) -> Vec<StoredFact> {
    stored
        .facts
        .iter()
        .filter(|f| f.field == field)
        .cloned()
        .collect()
}

fn attempts_for(stored: &SubjectFacts, field: FieldId) -> Vec<StoredAttempt> {
    stored
        .attempts
        .iter()
        .filter(|a| a.field == field)
        .cloned()
        .collect()
}

fn established(subject: &EnrichmentSubject) -> bool {
    subject.musicbrainz_artist_id().is_some() || !subject.identities().is_empty()
}
