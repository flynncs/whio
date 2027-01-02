use std::{
    str::FromStr,
    sync::OnceLock,
    time::{Duration, SystemTime, UNIX_EPOCH},
};

use chrono::{DateTime, Utc};
use uuid::Uuid;

pub const DESCRIPTIVE_TTL: Duration = Duration::from_secs(14 * 86_400);
pub const RELATIONSHIP_TTL: Duration = Duration::from_secs(90 * 86_400);
pub const DISCOVERY_TTL: Duration = Duration::from_secs(86_400);
pub const NEGATIVE_TTL: Duration = Duration::from_secs(7 * 86_400);
pub const FAILURE_FLOOR: Duration = Duration::from_secs(3_600);
pub const JITTER_PERCENT: u32 = 20;

pub const YOUTUBE_MUSIC: &str = "youtube_music";
pub const THEAUDIODB: &str = "theaudiodb";
pub const MUSICBRAINZ: &str = "musicbrainz";
pub const WIKIPEDIA: &str = "wikipedia";
pub const COMMONS: &str = "commons";
pub const LISTENBRAINZ: &str = "listenbrainz";
pub const LASTFM: &str = "lastfm";
pub const LOCAL: &str = "local";

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum MetadataEntityKind {
    Artist,
    Album,
}

impl MetadataEntityKind {
    pub fn as_str(&self) -> &'static str {
        match self {
            Self::Artist => "artist",
            Self::Album => "album",
        }
    }

    pub fn parse(value: &str) -> Option<Self> {
        match value {
            "artist" => Some(Self::Artist),
            "album" => Some(Self::Album),
            _ => None,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum FieldKind {
    Text,
    Count,
    Reference,
    CandidateList,
}

impl FieldKind {
    pub fn as_str(&self) -> &'static str {
        match self {
            Self::Text => "text",
            Self::Count => "count",
            Self::Reference => "reference",
            Self::CandidateList => "candidate_list",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum FieldId {
    IdentityName,
    IdentityMbid,
    IdentityDescription,
    BiographySummary,
    BiographyContent,
    BiographyLanguage,
    ImagePortrait,
    ImageWide,
    PageUrl,
    Tag,
    Similar,
    TopTracks,
    MetricListeners,
    MetricPlays,
    MetricListen,
    MetricListener,
}

impl FieldId {
    pub fn as_str(&self) -> &'static str {
        match self {
            Self::IdentityName => "identity.name",
            Self::IdentityMbid => "identity.mbid",
            Self::IdentityDescription => "identity.description",
            Self::BiographySummary => "biography.summary",
            Self::BiographyContent => "biography.content",
            Self::BiographyLanguage => "biography.language",
            Self::ImagePortrait => "image.portrait",
            Self::ImageWide => "image.wide",
            Self::PageUrl => "page.url",
            Self::Tag => "tag",
            Self::Similar => "similar",
            Self::TopTracks => "top_tracks",
            Self::MetricListeners => "metric.listeners",
            Self::MetricPlays => "metric.plays",
            Self::MetricListen => "metric.listen",
            Self::MetricListener => "metric.listener",
        }
    }

    pub fn parse(value: &str) -> Option<Self> {
        match value {
            "identity.name" => Some(Self::IdentityName),
            "identity.mbid" => Some(Self::IdentityMbid),
            "identity.description" => Some(Self::IdentityDescription),
            "biography.summary" => Some(Self::BiographySummary),
            "biography.content" => Some(Self::BiographyContent),
            "biography.language" => Some(Self::BiographyLanguage),
            "image.portrait" => Some(Self::ImagePortrait),
            "image.wide" => Some(Self::ImageWide),
            "page.url" => Some(Self::PageUrl),
            "tag" => Some(Self::Tag),
            "similar" => Some(Self::Similar),
            "top_tracks" => Some(Self::TopTracks),
            "metric.listeners" => Some(Self::MetricListeners),
            "metric.plays" => Some(Self::MetricPlays),
            "metric.listen" => Some(Self::MetricListen),
            "metric.listener" => Some(Self::MetricListener),
            _ => None,
        }
    }

    pub fn kind(&self) -> FieldKind {
        match self {
            Self::ImagePortrait | Self::ImageWide | Self::PageUrl => FieldKind::Reference,
            Self::Similar | Self::TopTracks => FieldKind::CandidateList,
            Self::MetricListeners
            | Self::MetricPlays
            | Self::MetricListen
            | Self::MetricListener => FieldKind::Count,
            _ => FieldKind::Text,
        }
    }

    pub fn ttl(&self) -> Duration {
        match self {
            Self::IdentityName | Self::IdentityMbid => RELATIONSHIP_TTL,
            Self::Similar
            | Self::TopTracks
            | Self::MetricListeners
            | Self::MetricPlays
            | Self::MetricListen
            | Self::MetricListener => DISCOVERY_TTL,
            _ => DESCRIPTIVE_TTL,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
#[error("unknown metadata field `{0}`")]
pub struct UnknownField(String);

impl FromStr for FieldId {
    type Err = UnknownField;

    fn from_str(value: &str) -> Result<Self, Self::Err> {
        Self::parse(value).ok_or_else(|| UnknownField(value.to_owned()))
    }
}

#[derive(Debug, Clone, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct CandidateItem {
    pub name: String,
    pub external_id: Option<String>,
    pub url: Option<String>,
    pub rank: Option<u32>,
    pub score: Option<f64>,
    #[serde(default)]
    pub artists: Vec<String>,
    #[serde(default)]
    pub release_name: Option<String>,
    #[serde(default)]
    pub duration_ms: Option<u64>,
    #[serde(default)]
    pub isrc: Option<String>,
    #[serde(default)]
    pub recording_id: Option<String>,
    #[serde(default)]
    pub ranking_scope: Option<String>,
}

#[derive(Debug, Clone, PartialEq)]
pub enum FieldValue {
    Text(String),
    Count(u64),
    Reference(String),
    Candidates(Vec<CandidateItem>),
}

impl FieldValue {
    pub fn kind(&self) -> FieldKind {
        match self {
            Self::Text(_) => FieldKind::Text,
            Self::Count(_) => FieldKind::Count,
            Self::Reference(_) => FieldKind::Reference,
            Self::Candidates(_) => FieldKind::CandidateList,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Presence {
    Present,
    Absent,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Freshness {
    Fresh,
    Stale,
    Failed(String),
    Unrequested,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AbsenceReason {
    Unrequested,
    ProviderReportedNone,
    StaleAbsent,
    NotLicensed,
    CapabilityAbsent,
    IdentityUnestablished,
    FieldTooLarge,
    StoreBudgetExceeded,
    CredentialMissing,
}

impl AbsenceReason {
    pub fn as_str(&self) -> &'static str {
        match self {
            Self::Unrequested => "unrequested",
            Self::ProviderReportedNone => "provider_reported_none",
            Self::StaleAbsent => "stale_absent",
            Self::NotLicensed => "not_licensed",
            Self::CapabilityAbsent => "capability_absent",
            Self::IdentityUnestablished => "identity_unestablished",
            Self::FieldTooLarge => "field_too_large",
            Self::StoreBudgetExceeded => "store_budget_exceeded",
            Self::CredentialMissing => "credential_missing",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BytesState {
    Servable,
    ReferenceOnly,
    Unavailable,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Attribution {
    pub text: String,
    pub url: Option<String>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum MatchBasis {
    Identifier,
    EstablishedSource,
}

impl MatchBasis {
    pub fn as_str(&self) -> &'static str {
        match self {
            Self::Identifier => "identifier",
            Self::EstablishedSource => "established_source",
        }
    }

    pub fn parse(value: &str) -> Option<Self> {
        match value {
            "identifier" => Some(Self::Identifier),
            "established_source" => Some(Self::EstablishedSource),
            _ => None,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FactSource {
    pub provider_id: String,
    pub external_id: String,
    pub url: Option<String>,
    pub match_basis: MatchBasis,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ImageFact {
    pub role: String,
    pub width: Option<u32>,
    pub height: Option<u32>,
    pub content_type: String,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MetricFact {
    pub unit: String,
    pub population: Option<String>,
    pub period: Option<String>,
    pub as_of: Option<DateTime<Utc>>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AttemptError {
    pub class: String,
    pub message: String,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SubjectKey {
    pub entity_kind: MetadataEntityKind,
    pub entity_id: Uuid,
    pub identity_revision: String,
    pub language: String,
    pub adapter_version: String,
}

#[derive(Debug, Clone, PartialEq)]
pub struct StoredFact {
    pub field: FieldId,
    pub source: FactSource,
    pub value: FieldValue,
    pub licence: LicenceTerms,
    pub attribution: Option<Attribution>,
    pub operation: String,
    pub metric: Option<MetricFact>,
    pub rank: Option<u32>,
    pub score: Option<f64>,
    pub bytes: Option<BytesState>,
    pub fetched_at: DateTime<Utc>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct StoredAttempt {
    pub field: FieldId,
    pub source_provider_id: String,
    pub fetched_at: Option<DateTime<Utc>>,
    pub attempted_at: DateTime<Utc>,
    pub error: Option<AttemptError>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct EntityKey {
    pub kind: MetadataEntityKind,
    pub id: Uuid,
}

impl EntityKey {
    pub fn new(kind: MetadataEntityKind, id: Uuid) -> Self {
        Self { kind, id }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Disagreement {
    pub field: FieldId,
    pub sources: Vec<FactSource>,
}

#[derive(Debug, Clone, PartialEq)]
pub struct FieldEntry {
    pub field: FieldId,
    pub presence: Presence,
    pub value: Option<FieldValue>,
    pub source: Option<FactSource>,
    pub licence: Option<LicenceTerms>,
    pub attribution: Option<Attribution>,
    pub bytes: Option<BytesState>,
    pub facts: Vec<StoredFact>,
    pub attempt: Option<StoredAttempt>,
    pub retrieved_at: Option<DateTime<Utc>>,
    pub freshness: Freshness,
    pub absence: Option<AbsenceReason>,
}

#[derive(Debug, Clone, PartialEq)]
pub struct MetadataRecord {
    pub entity: EntityKey,
    pub display_name: String,
    pub identity: Option<FactSource>,
    pub fields: Vec<FieldEntry>,
    pub disagreements: Vec<Disagreement>,
    pub contested: bool,
    pub generated_at: DateTime<Utc>,
}

#[derive(Debug, Clone, PartialEq)]
pub struct SubjectFacts {
    pub facts: Vec<StoredFact>,
    pub attempts: Vec<StoredAttempt>,
}

pub fn bytes_state(field: FieldId, licence: &LicenceTerms) -> Option<BytesState> {
    matches!(field, FieldId::ImagePortrait | FieldId::ImageWide).then_some(
        if licence.redistribution_allowed {
            BytesState::Servable
        } else if licence.cache_allowed {
            BytesState::ReferenceOnly
        } else {
            BytesState::Unavailable
        },
    )
}

#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct FieldOrder {
    orders: Vec<(FieldId, Vec<String>)>,
}

impl FieldOrder {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn set(&mut self, field: FieldId, sources: Vec<String>) {
        match self.orders.iter_mut().find(|(entry, _)| *entry == field) {
            Some((_, current)) => *current = sources,
            None => self.orders.push((field, sources)),
        }
    }

    pub fn sources(&self, field: FieldId) -> &[String] {
        self.orders
            .iter()
            .find(|(entry, _)| *entry == field)
            .map(|(_, s)| s.as_slice())
            .unwrap_or(&[])
    }

    pub fn defaults() -> Self {
        let s = |list: &[&str]| list.iter().map(|v| (*v).to_owned()).collect();
        Self {
            orders: vec![
                (FieldId::IdentityName, s(&[MUSICBRAINZ, LOCAL])),
                (FieldId::IdentityMbid, s(&[LOCAL, MUSICBRAINZ])),
                (FieldId::IdentityDescription, s(&[WIKIPEDIA])),
                (
                    FieldId::BiographyContent,
                    s(&[YOUTUBE_MUSIC, THEAUDIODB, WIKIPEDIA, LASTFM]),
                ),
                (FieldId::BiographySummary, s(&[WIKIPEDIA])),
                (FieldId::BiographyLanguage, s(&[])),
                (FieldId::ImagePortrait, s(&[THEAUDIODB, COMMONS])),
                (FieldId::ImageWide, s(&[THEAUDIODB, YOUTUBE_MUSIC, COMMONS])),
                (FieldId::PageUrl, s(&[MUSICBRAINZ])),
                (FieldId::Tag, s(&[MUSICBRAINZ, LISTENBRAINZ])),
                (FieldId::Similar, s(&[YOUTUBE_MUSIC, LISTENBRAINZ, LOCAL])),
                (FieldId::TopTracks, s(&[YOUTUBE_MUSIC, LISTENBRAINZ, LOCAL])),
                (FieldId::MetricListeners, s(&[LASTFM])),
                (FieldId::MetricPlays, s(&[LASTFM])),
                (FieldId::MetricListen, s(&[LISTENBRAINZ])),
                (FieldId::MetricListener, s(&[LISTENBRAINZ])),
            ],
        }
    }
}

#[derive(Debug, Clone, PartialEq)]
pub struct Selection<'a> {
    pub winner: Option<&'a StoredFact>,
    pub disagreements: Vec<&'a StoredFact>,
}

pub fn select<'a>(facts: &'a [StoredFact], order: &FieldOrder) -> Selection<'a> {
    let Some(field) = facts.first().map(|f| f.field) else {
        return Selection {
            winner: None,
            disagreements: Vec::new(),
        };
    };
    let configured = order.sources(field);
    if configured.is_empty() {
        return Selection {
            winner: None,
            disagreements: Vec::new(),
        };
    }
    let mut ranked = configured
        .iter()
        .flat_map(|pid| facts.iter().filter(move |f| f.source.provider_id == *pid));
    Selection {
        winner: ranked.next(),
        disagreements: ranked.collect(),
    }
}

fn jittered(ttl: Duration, use_jitter: bool) -> Duration {
    if !use_jitter {
        return ttl;
    }
    let nanos = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |d| d.subsec_nanos());
    let factor = (f64::from(nanos) / 1_000_000_000.0) * 2.0 - 1.0;
    let bound = ttl.as_secs_f64() * f64::from(JITTER_PERCENT) / 100.0;
    Duration::from_millis(((ttl.as_secs_f64() + bound * factor).max(0.0) * 1000.0).round() as u64)
}

fn success_and_failure(
    latest_fact_at: Option<DateTime<Utc>>,
    latest_attempt: Option<&StoredAttempt>,
) -> (Option<DateTime<Utc>>, Option<String>) {
    let success = latest_fact_at
        .into_iter()
        .chain(latest_attempt.and_then(|a| a.fetched_at))
        .max();
    let failure = latest_attempt
        .filter(|a| a.error.is_some() && success.is_none_or(|s| a.attempted_at > s))
        .and_then(|a| a.error.as_ref())
        .map(|e| e.message.clone());
    (success, failure)
}

pub fn freshness(
    latest_fact_at: Option<DateTime<Utc>>,
    latest_attempt: Option<&StoredAttempt>,
    ttl: Duration,
    now: DateTime<Utc>,
) -> Freshness {
    let (success, failure) = success_and_failure(latest_fact_at, latest_attempt);
    if let Some(msg) = failure {
        return Freshness::Failed(msg);
    }
    let Some(s) = success else {
        return Freshness::Unrequested;
    };
    let eff = if latest_fact_at.is_none() {
        NEGATIVE_TTL
    } else {
        ttl
    };
    if now < s || now.signed_duration_since(s).num_seconds() < eff.as_secs() as i64 {
        Freshness::Fresh
    } else {
        Freshness::Stale
    }
}

pub fn absence(
    facts: &[StoredFact],
    attempts: &[StoredAttempt],
    ttl: Duration,
    now: DateTime<Utc>,
) -> Option<AbsenceReason> {
    let latest = attempts.iter().max_by_key(|a| a.attempted_at);
    let (success, failure) = success_and_failure(facts.iter().map(|f| f.fetched_at).max(), latest);
    if failure.is_some() {
        return None;
    }
    let Some(s) = success else {
        return Some(AbsenceReason::Unrequested);
    };
    let eff = if facts.is_empty() { NEGATIVE_TTL } else { ttl };
    if now.signed_duration_since(s).num_seconds() >= eff.as_secs() as i64 {
        Some(AbsenceReason::StaleAbsent)
    } else {
        Some(AbsenceReason::ProviderReportedNone)
    }
}

pub fn is_due(
    facts: &[StoredFact],
    attempts: &[StoredAttempt],
    ttl: Duration,
    use_jitter: bool,
    now: DateTime<Utc>,
) -> bool {
    let latest = attempts.iter().max_by_key(|a| a.attempted_at);
    let (success, failure) = success_and_failure(facts.iter().map(|f| f.fetched_at).max(), latest);
    if failure.is_some()
        && let Some(at) = latest.map(|a| a.attempted_at)
    {
        let floor = at + chrono::Duration::from_std(FAILURE_FLOOR).unwrap_or_default();
        let win = at
            + chrono::Duration::from_std(jittered(FAILURE_FLOOR, use_jitter)).unwrap_or_default();
        return now >= floor.max(win);
    }
    let eff = jittered(
        if facts.is_empty() { NEGATIVE_TTL } else { ttl },
        use_jitter,
    );
    success.is_none_or(|s| now.signed_duration_since(s).num_seconds() >= eff.as_secs() as i64)
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LicenceTerms {
    pub id: String,
    pub revision: u32,
    pub name: String,
    pub url: Option<String>,
    pub attribution_required: bool,
    pub redistribution_allowed: bool,
    pub cache_allowed: bool,
    pub share_alike: bool,
    pub non_commercial: bool,
    pub storage_cap_bytes: Option<u64>,
    pub terms_basis: Option<String>,
    pub uncertainty: bool,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LicenceAssertion {
    pub id: String,
    pub url: Option<String>,
    pub attribution_required: bool,
    pub redistribution_allowed: bool,
    pub cache_allowed: bool,
    pub share_alike: bool,
    pub non_commercial: bool,
    pub storage_cap_bytes: Option<u64>,
}

pub fn registry() -> &'static [LicenceTerms] {
    static REGISTRY: OnceLock<Vec<LicenceTerms>> = OnceLock::new();
    REGISTRY.get_or_init(builtin).as_slice()
}

pub fn commons_short_name(id: &str) -> Option<&str> {
    id.strip_prefix("commons:").filter(|s| !s.is_empty())
}

pub fn licence_terms(id: &str, revision: u32) -> Option<LicenceTerms> {
    if let Some(short) = commons_short_name(id) {
        if revision != 0 {
            return None;
        }
        let u = short.to_ascii_uppercase();
        let pd = u == "CC0"
            || u.starts_with("CC0 ")
            || u.starts_with("PD")
            || u.starts_with("PUBLIC DOMAIN");
        return Some(LicenceTerms {
            id: id.to_owned(),
            revision: 0,
            name: short.to_owned(),
            url: None,
            attribution_required: !pd,
            redistribution_allowed: true,
            cache_allowed: true,
            share_alike: u.contains("SA"),
            non_commercial: false,
            storage_cap_bytes: None,
            terms_basis: Some(format!(
                "commons {short}: per-file licence from extmetadata"
            )),
            uncertainty: false,
        });
    }
    registry()
        .iter()
        .find(|t| t.id == id && t.revision == revision)
        .cloned()
}

pub fn resolve_licence(
    assertion: &LicenceAssertion,
    registry: &[LicenceTerms],
) -> Option<LicenceTerms> {
    if let Some(short) = commons_short_name(&assertion.id) {
        let base = registry.iter().find(|t| t.id == COMMONS)?;
        if !assertion.redistribution_allowed
            || assertion.cache_allowed != base.cache_allowed
            || assertion.non_commercial != base.non_commercial
            || assertion.storage_cap_bytes != base.storage_cap_bytes
        {
            return None;
        }
        return Some(LicenceTerms {
            id: assertion.id.clone(),
            revision: 0,
            name: short.to_owned(),
            url: assertion.url.clone(),
            attribution_required: assertion.attribution_required,
            redistribution_allowed: true,
            cache_allowed: base.cache_allowed,
            share_alike: assertion.share_alike,
            non_commercial: base.non_commercial,
            storage_cap_bytes: base.storage_cap_bytes,
            terms_basis: Some(format!(
                "commons {short}: per-file licence from extmetadata"
            )),
            uncertainty: false,
        });
    }
    let t = registry.iter().find(|t| t.id == assertion.id)?;
    let matches = assertion.attribution_required == t.attribution_required
        && assertion.redistribution_allowed == t.redistribution_allowed
        && assertion.cache_allowed == t.cache_allowed
        && assertion.share_alike == t.share_alike
        && assertion.non_commercial == t.non_commercial
        && assertion.storage_cap_bytes == t.storage_cap_bytes;
    matches.then(|| t.clone())
}

type BuiltinLicence = (
    &'static str,
    &'static str,
    &'static str,
    [bool; 5],
    Option<u64>,
    &'static str,
    bool,
);

fn builtin() -> Vec<LicenceTerms> {
    let entries: &[BuiltinLicence] = &[
        (
            COMMONS,
            "Wikimedia Commons",
            "https://commons.wikimedia.org/",
            [true, true, true, false, false],
            None,
            "commons extmetadata: attribution and share-alike per file",
            false,
        ),
        (
            MUSICBRAINZ,
            "CC0 1.0 Universal",
            "https://creativecommons.org/publicdomain/zero/1.0/",
            [false, true, true, false, false],
            None,
            "CC0 1.0 Universal: core data, released into the public domain",
            false,
        ),
        (
            "musicbrainz.supplementary",
            "CC BY-NC-SA 3.0",
            "https://creativecommons.org/licenses/by-nc-sa/3.0/",
            [true, true, true, true, true],
            None,
            "CC BY-NC-SA 3.0: supplementary data, attributed and non-commercial",
            false,
        ),
        (
            WIKIPEDIA,
            "CC BY-SA 4.0",
            "https://creativecommons.org/licenses/by-sa/4.0/",
            [true, true, true, true, false],
            None,
            "CC BY-SA 4.0 and GFDL: attribution and a link back required",
            false,
        ),
        (
            YOUTUBE_MUSIC,
            "YouTube Terms of Service",
            "https://www.youtube.com/t/terms",
            [false, true, true, false, false],
            None,
            "YouTube Terms of Service: no redistribution granted",
            true,
        ),
        (
            THEAUDIODB,
            "TheAudioDB Terms",
            "https://www.theaudiodb.com/terms",
            [true, false, true, false, false],
            None,
            "TheAudioDB terms grant copying of API content but not the photographs",
            false,
        ),
        (
            LISTENBRAINZ,
            "ListenBrainz Terms",
            "https://listenbrainz.org/terms/",
            [true, false, true, false, false],
            None,
            "ListenBrainz output licence is not stated on a primary page",
            true,
        ),
        (
            LASTFM,
            "Last.fm API Terms of Service",
            "https://www.last.fm/api/tos",
            [true, true, true, false, true],
            Some(100 * 1024 * 1024),
            "Last.fm API ToS 4.1 with 3.1 non-commercial and 4.3.4 100 MB cap",
            false,
        ),
    ];
    entries
        .iter()
        .map(
            |&(id, name, url, flags, cap, basis, uncertainty)| LicenceTerms {
                id: id.to_owned(),
                revision: 1,
                name: name.to_owned(),
                url: Some(url.to_owned()),
                attribution_required: flags[0],
                redistribution_allowed: flags[1],
                cache_allowed: flags[2],
                share_alike: flags[3],
                non_commercial: flags[4],
                storage_cap_bytes: cap,
                terms_basis: Some(basis.to_owned()),
                uncertainty,
            },
        )
        .collect()
}
