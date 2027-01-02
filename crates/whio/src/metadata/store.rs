use std::sync::Arc;

use chrono::{DateTime, Utc};
use sqlx::{PgConnection, PgPool};
use uuid::Uuid;

use crate::library::PostgresTrackRepository;
use crate::library::domain::EnrichmentSubject;
use crate::metadata::{
    domain::{
        AbsenceReason, AttemptError, Attribution, CandidateItem, FactSource, FieldId, FieldValue,
        LicenceTerms, MatchBasis, MetadataEntityKind, MetricFact, StoredAttempt, StoredFact,
        SubjectFacts, SubjectKey, bytes_state, licence_terms,
    },
    service::{ARTIST_DISPLAY_OPERATION, DocumentCandidate, MAX_CANDIDATES, MetadataError},
};

const FACT_COLS: &str = "field, source_provider_id, source_external_id, \
    value_kind, value_text, value_count, value_json, unit, population, period, as_of, \
    licence_id, licence_revision, attribution_text, attribution_url, source_url, match_basis, \
    operation, rank, score, fetched_at";

const ATTEMPT_COLS: &str =
    "field, source_provider_id, fetched_at, attempted_at, last_error, last_error_class";

#[derive(sqlx::FromRow)]
struct FactRow {
    field: String,
    source_provider_id: String,
    source_external_id: String,
    value_kind: String,
    value_text: Option<String>,
    value_count: Option<i64>,
    value_json: Option<String>,
    unit: Option<String>,
    population: Option<String>,
    period: Option<String>,
    as_of: Option<DateTime<Utc>>,
    licence_id: String,
    licence_revision: i32,
    attribution_text: Option<String>,
    attribution_url: Option<String>,
    source_url: Option<String>,
    match_basis: String,
    operation: String,
    rank: Option<i32>,
    score: Option<f64>,
    fetched_at: DateTime<Utc>,
}

#[derive(sqlx::FromRow)]
struct AttemptRow {
    field: String,
    source_provider_id: String,
    fetched_at: Option<DateTime<Utc>>,
    attempted_at: DateTime<Utc>,
    last_error: Option<String>,
    last_error_class: Option<String>,
}

pub(crate) async fn read_subject(
    pool: &PgPool,
    key: &SubjectKey,
) -> Result<SubjectFacts, MetadataError> {
    let mut tx = pool.begin().await.map_err(db_err)?;
    let facts = sqlx::query_as::<_, FactRow>(&format!(
        "SELECT {FACT_COLS} FROM metadata_facts \
         WHERE entity_kind = $1 AND entity_id = $2 AND identity_revision = $3 AND language = $4 \
           AND adapter_version = $5 ORDER BY field, source_provider_id, source_external_id"
    ))
    .bind(key.entity_kind.as_str())
    .bind(key.entity_id)
    .bind(&key.identity_revision)
    .bind(&key.language)
    .bind(&key.adapter_version)
    .fetch_all(&mut *tx)
    .await
    .map_err(db_err)?;

    let attempts = sqlx::query_as::<_, AttemptRow>(&format!(
        "SELECT {ATTEMPT_COLS} FROM metadata_attempts \
         WHERE entity_kind = $1 AND entity_id = $2 AND identity_revision = $3 AND language = $4 \
         ORDER BY field, source_provider_id"
    ))
    .bind(key.entity_kind.as_str())
    .bind(key.entity_id)
    .bind(&key.identity_revision)
    .bind(&key.language)
    .fetch_all(&mut *tx)
    .await
    .map_err(db_err)?;
    tx.commit().await.map_err(db_err)?;

    Ok(SubjectFacts {
        facts: facts
            .into_iter()
            .map(decode_fact)
            .collect::<Result<_, _>>()?,
        attempts: attempts
            .into_iter()
            .map(decode_attempt)
            .collect::<Result<_, _>>()?,
    })
}

#[allow(clippy::too_many_arguments)]
pub(crate) async fn commit_fact(
    pool: &PgPool,
    guard: &Arc<PostgresTrackRepository>,
    max_stored_bytes: u64,
    subject: &EnrichmentSubject,
    adapter_version: &str,
    default_lang: &str,
    fetched_at: DateTime<Utc>,
    c: &DocumentCandidate,
    terms: &LicenceTerms,
) -> Result<bool, MetadataError> {
    let mut tx = pool.begin().await.map_err(db_err)?;
    let guarded = guard
        .enrichment_subject(&mut tx, subject.artist_id())
        .await
        .map_err(|_| MetadataError::Unavailable)?;
    if guarded.is_none_or(|g| g.identity_revision() != subject.identity_revision()) {
        return Ok(false);
    }

    let entity_id = *subject.artist_id().as_uuid();
    let rev = subject.identity_revision();
    let lang = c.language.as_deref().unwrap_or(default_lang);
    let source_url = c.source_url.as_deref().or(c.source.url.as_deref());

    let (v_text, v_count, v_json, v_bytes) = match &c.value {
        FieldValue::Text(t) | FieldValue::Reference(t) => (Some(t.as_str()), None, None, t.len()),
        FieldValue::Count(n) => (
            None,
            Some(i64::try_from(*n).map_err(|_| MetadataError::InvalidData)?),
            None,
            std::mem::size_of::<i64>(),
        ),
        FieldValue::Candidates(items) => {
            let slice = &items[..items.len().min(MAX_CANDIDATES)];
            let j = serde_json::to_string(slice).map_err(|_| MetadataError::InvalidData)?;
            let len = j.len();
            (None, None, Some(j), len)
        }
    };

    let stored_bytes = v_bytes
        + c.source.provider_id.len()
        + c.source.external_id.len()
        + adapter_version.len()
        + lang.len()
        + ARTIST_DISPLAY_OPERATION.len()
        + terms.id.len()
        + source_url.map_or(0, str::len)
        + terms.terms_basis.as_deref().map_or(0, str::len)
        + c.attribution
            .as_ref()
            .map_or(0, |a| a.text.len() + a.url.as_deref().map_or(0, str::len))
        + c.image
            .as_ref()
            .map_or(0, |i| i.role.len() + i.content_type.len())
        + c.metric.as_ref().map_or(0, |m| {
            m.unit.len()
                + m.population.as_deref().map_or(0, str::len)
                + m.period.as_deref().map_or(0, str::len)
        });

    let (total, replaced): (i64, i64) = sqlx::query_as(
        "SELECT COALESCE(SUM(stored_bytes), 0)::BIGINT, \
                COALESCE(SUM(stored_bytes) FILTER (WHERE entity_kind = $1 AND entity_id = $2 \
                    AND field = $3 AND source_provider_id = $4 AND source_external_id = $5 \
                    AND identity_revision = $6 AND language = $7 AND adapter_version = $8), 0)::BIGINT \
         FROM metadata_facts",
    )
    .bind(MetadataEntityKind::Artist.as_str())
    .bind(entity_id)
    .bind(c.field.as_str())
    .bind(&c.source.provider_id)
    .bind(&c.source.external_id)
    .bind(rev)
    .bind(lang)
    .bind(adapter_version)
    .fetch_one(&mut *tx)
    .await
    .map_err(db_err)?;

    let (total, replaced) = (total.max(0) as u64, replaced.max(0) as u64);
    if total
        .saturating_sub(replaced)
        .saturating_add((stored_bytes as u64).saturating_sub(replaced))
        > max_stored_bytes
    {
        let err = AttemptError {
            class: AbsenceReason::StoreBudgetExceeded.as_str().to_owned(),
            message: "the metadata store budget was exceeded".to_owned(),
        };
        record_attempt(
            &mut tx,
            entity_id,
            c.field,
            &c.source.provider_id,
            rev,
            lang,
            fetched_at,
            Some(&err),
        )
        .await?;
    } else {
        let to_i32 = |v: Option<u32>| {
            v.map(i32::try_from)
                .transpose()
                .map_err(|_| MetadataError::InvalidData)
        };
        sqlx::query(
            "INSERT INTO metadata_facts (\
                 entity_kind, entity_id, field, source_provider_id, source_external_id, \
                 identity_revision, language, adapter_version, value_kind, value_text, value_count, \
                 value_json, unit, population, period, as_of, licence_id, licence_revision, \
                 attribution_text, attribution_url, source_url, match_basis, operation, terms_basis, \
                 uncertainty, image_role, image_width, image_height, image_content_type, rank, score, \
                 stored_bytes, fetched_at\
             ) VALUES ($1,$2,$3,$4,$5,$6,$7,$8,$9,$10,$11,$12,$13,$14,$15,$16,$17,$18,$19,$20,$21,$22,$23,$24,$25,$26,$27,$28,$29,$30,$31,$32,$33) \
             ON CONFLICT (entity_kind, entity_id, field, source_provider_id, source_external_id, identity_revision, language, adapter_version) \
             DO UPDATE SET value_kind=EXCLUDED.value_kind, value_text=EXCLUDED.value_text, value_count=EXCLUDED.value_count, \
                 value_json=EXCLUDED.value_json, unit=EXCLUDED.unit, population=EXCLUDED.population, period=EXCLUDED.period, \
                 as_of=EXCLUDED.as_of, licence_id=EXCLUDED.licence_id, licence_revision=EXCLUDED.licence_revision, \
                 attribution_text=EXCLUDED.attribution_text, attribution_url=EXCLUDED.attribution_url, source_url=EXCLUDED.source_url, \
                 match_basis=EXCLUDED.match_basis, operation=EXCLUDED.operation, terms_basis=EXCLUDED.terms_basis, \
                 uncertainty=EXCLUDED.uncertainty, image_role=EXCLUDED.image_role, image_width=EXCLUDED.image_width, \
                 image_height=EXCLUDED.image_height, image_content_type=EXCLUDED.image_content_type, rank=EXCLUDED.rank, \
                 score=EXCLUDED.score, stored_bytes=EXCLUDED.stored_bytes, fetched_at=EXCLUDED.fetched_at",
        )
        .bind(MetadataEntityKind::Artist.as_str())
        .bind(entity_id)
        .bind(c.field.as_str())
        .bind(&c.source.provider_id)
        .bind(&c.source.external_id)
        .bind(rev)
        .bind(lang)
        .bind(adapter_version)
        .bind(c.value.kind().as_str())
        .bind(v_text)
        .bind(v_count)
        .bind(v_json.as_deref())
        .bind(c.metric.as_ref().map(|m| m.unit.as_str()))
        .bind(c.metric.as_ref().and_then(|m| m.population.as_deref()))
        .bind(c.metric.as_ref().and_then(|m| m.period.as_deref()))
        .bind(c.metric.as_ref().and_then(|m| m.as_of))
        .bind(&terms.id)
        .bind(i32::try_from(terms.revision).map_err(|_| MetadataError::InvalidData)?)
        .bind(c.attribution.as_ref().map(|a| a.text.as_str()))
        .bind(c.attribution.as_ref().and_then(|a| a.url.as_deref()))
        .bind(source_url)
        .bind(c.source.match_basis.as_str())
        .bind(ARTIST_DISPLAY_OPERATION)
        .bind(terms.terms_basis.as_deref())
        .bind(terms.uncertainty)
        .bind(c.image.as_ref().map(|i| i.role.as_str()))
        .bind(to_i32(c.image.as_ref().and_then(|i| i.width))?)
        .bind(to_i32(c.image.as_ref().and_then(|i| i.height))?)
        .bind(c.image.as_ref().map(|i| i.content_type.as_str()))
        .bind(to_i32(c.rank)?)
        .bind(c.score)
        .bind(i64::try_from(stored_bytes).map_err(|_| MetadataError::InvalidData)?)
        .bind(fetched_at)
        .execute(&mut *tx)
        .await
        .map_err(db_err)?;

        record_attempt(
            &mut tx,
            entity_id,
            c.field,
            &c.source.provider_id,
            rev,
            lang,
            fetched_at,
            None,
        )
        .await?;
    }

    tx.commit().await.map_err(db_err)?;
    Ok(true)
}

#[allow(clippy::too_many_arguments)]
pub(crate) async fn record_guarded_attempt(
    pool: &PgPool,
    guard: &Arc<PostgresTrackRepository>,
    subject: &EnrichmentSubject,
    field: FieldId,
    language: &str,
    provider_id: &str,
    at: DateTime<Utc>,
    error: Option<&AttemptError>,
) -> Result<(), MetadataError> {
    let mut tx = pool.begin().await.map_err(db_err)?;
    let guarded = guard
        .enrichment_subject(&mut tx, subject.artist_id())
        .await
        .map_err(|_| MetadataError::Unavailable)?;
    if guarded
        .is_none_or(|g| error.is_none() && g.identity_revision() != subject.identity_revision())
    {
        return Ok(());
    }
    record_attempt(
        &mut tx,
        *subject.artist_id().as_uuid(),
        field,
        provider_id,
        subject.identity_revision(),
        language,
        at,
        error,
    )
    .await?;
    tx.commit().await.map_err(db_err)
}

#[allow(clippy::too_many_arguments)]
async fn record_attempt(
    tx: &mut PgConnection,
    entity_id: Uuid,
    field: FieldId,
    provider_id: &str,
    rev: &str,
    language: &str,
    at: DateTime<Utc>,
    error: Option<&AttemptError>,
) -> Result<(), MetadataError> {
    sqlx::query(
        "INSERT INTO metadata_attempts (\
             entity_kind, entity_id, field, source_provider_id, identity_revision, language, \
             fetched_at, attempted_at, last_error, last_error_class\
         ) VALUES ($1, $2, $3, $4, $5, $6, $7, $8, $9, $10) \
         ON CONFLICT (entity_kind, entity_id, field, source_provider_id, identity_revision, language) \
         DO UPDATE SET \
             fetched_at = COALESCE(EXCLUDED.fetched_at, metadata_attempts.fetched_at), \
             attempted_at = EXCLUDED.attempted_at, \
             last_error = EXCLUDED.last_error, \
             last_error_class = EXCLUDED.last_error_class",
    )
    .bind(MetadataEntityKind::Artist.as_str())
    .bind(entity_id)
    .bind(field.as_str())
    .bind(provider_id)
    .bind(rev)
    .bind(language)
    .bind(error.is_none().then_some(at))
    .bind(at)
    .bind(error.map(|e| e.message.as_str()))
    .bind(error.map(|e| e.class.as_str()))
    .execute(&mut *tx)
    .await
    .map_err(db_err)?;
    Ok(())
}

fn decode_fact(row: FactRow) -> Result<StoredFact, MetadataError> {
    let field = FieldId::parse(&row.field).ok_or(MetadataError::InvalidData)?;
    let value = match row.value_kind.as_str() {
        "text" => FieldValue::Text(row.value_text.ok_or(MetadataError::InvalidData)?),
        "reference" => FieldValue::Reference(row.value_text.ok_or(MetadataError::InvalidData)?),
        "count" => FieldValue::Count(
            u64::try_from(row.value_count.ok_or(MetadataError::InvalidData)?)
                .map_err(|_| MetadataError::InvalidData)?,
        ),
        "candidate_list" => FieldValue::Candidates(
            serde_json::from_str::<Vec<CandidateItem>>(
                &row.value_json.ok_or(MetadataError::InvalidData)?,
            )
            .map_err(|_| MetadataError::InvalidData)?,
        ),
        _ => return Err(MetadataError::InvalidData),
    };
    let match_basis = MatchBasis::parse(&row.match_basis).ok_or(MetadataError::InvalidData)?;
    let licence_rev =
        u32::try_from(row.licence_revision).map_err(|_| MetadataError::InvalidData)?;
    let licence = licence_terms(&row.licence_id, licence_rev).ok_or(MetadataError::InvalidData)?;
    let opt_u32 = |v: Option<i32>| {
        v.map(u32::try_from)
            .transpose()
            .map_err(|_| MetadataError::InvalidData)
    };
    let attribution = match (row.attribution_text, row.attribution_url) {
        (Some(text), url) => Some(Attribution { text, url }),
        (None, None) => None,
        (None, Some(_)) => return Err(MetadataError::InvalidData),
    };
    let bytes = bytes_state(field, &licence);
    Ok(StoredFact {
        field,
        source: FactSource {
            provider_id: row.source_provider_id,
            external_id: row.source_external_id,
            url: row.source_url,
            match_basis,
        },
        value,
        licence,
        attribution,
        operation: row.operation,
        metric: row.unit.map(|unit| MetricFact {
            unit,
            population: row.population,
            period: row.period,
            as_of: row.as_of,
        }),
        rank: opt_u32(row.rank)?,
        score: row.score,
        bytes,
        fetched_at: row.fetched_at,
    })
}

fn decode_attempt(row: AttemptRow) -> Result<StoredAttempt, MetadataError> {
    let field = FieldId::parse(&row.field).ok_or(MetadataError::InvalidData)?;
    let error = match (row.last_error, row.last_error_class) {
        (Some(message), Some(class)) => Some(AttemptError { class, message }),
        (None, None) => None,
        _ => return Err(MetadataError::InvalidData),
    };
    Ok(StoredAttempt {
        field,
        source_provider_id: row.source_provider_id,
        fetched_at: row.fetched_at,
        attempted_at: row.attempted_at,
        error,
    })
}

fn db_err(error: sqlx::Error) -> MetadataError {
    if let sqlx::Error::Database(db) = &error
        && (db.is_unique_violation() || db.is_check_violation() || db.is_foreign_key_violation())
    {
        return MetadataError::InvalidData;
    }
    MetadataError::Unavailable
}
