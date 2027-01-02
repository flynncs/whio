use std::sync::Arc;

use async_trait::async_trait;
use chrono::Utc;
use whio_resolver_api::{
    apis::{Error as ApiError, configuration::Configuration, default_api},
    models,
};

use crate::library::domain::{ProviderId, SourceIdentity, SourceScope};
use crate::metadata::{
    domain::{
        Attribution, CandidateItem, FieldId, FieldKind, FieldValue, ImageFact, MatchBasis,
        MetricFact,
    },
    licences::LicenceAssertion,
    providers::DocumentProvider,
    refresh::{
        CandidateSource, DocumentCandidate, DocumentError, DocumentFieldError, DocumentOutcome,
    },
    selection::LOCAL,
    service::MetadataProfile,
};

pub struct ResolverDocuments {
    provider_id: String,
    transport: Arc<Configuration>,
}

impl ResolverDocuments {
    pub fn new(provider_id: String, transport: Arc<Configuration>) -> Self {
        Self {
            provider_id,
            transport,
        }
    }
}

#[async_trait]
impl DocumentProvider for ResolverDocuments {
    fn provider_id(&self) -> &str {
        &self.provider_id
    }

    async fn advertised(&self) -> Result<bool, crate::metadata::capabilities::CapabilityError> {
        let res = default_api::get_capabilities(&self.transport, None)
            .await
            .map_err(|_| crate::metadata::capabilities::CapabilityError::Unavailable)?;
        Ok(res.providers.iter().any(|p| {
            p.provider_id == self.provider_id
                && p.capabilities
                    .iter()
                    .any(|c| c == crate::metadata::refresh::ARTIST_DISPLAY_OPERATION)
        }))
    }

    async fn fetch(
        &self,
        source: &SourceIdentity,
        profile: &MetadataProfile,
        language: &str,
        fields: &[FieldId],
    ) -> Result<DocumentOutcome, DocumentError> {
        let profile = match profile.as_str() {
            "artist-display.v1" => models::MetadataProfile::ArtistDisplayV1,
            _ => return Err(DocumentError::Unsupported),
        };
        let req = models::MetadataArtistDocumentRequest {
            source: Box::new(models::SourceIdentity {
                provider_id: source.provider_id().as_str().to_owned(),
                external_id: source.external_id().to_owned(),
            }),
            language: Some(language.to_owned()),
            profile,
            fields: Some(fields.iter().map(|f| f.as_str().to_owned()).collect()),
        };
        default_api::fetch_artist_metadata(&self.transport, req, None)
            .await
            .map(map_document)
            .map_err(document_error)
    }
}

fn map_document(res: models::MetadataArtistDocumentResponse) -> DocumentOutcome {
    let models::SourceIdentity {
        provider_id,
        external_id,
    } = *res.address;
    let address = ProviderId::new(provider_id)
        .ok()
        .and_then(|p| SourceIdentity::new(p, SourceScope::Global, external_id).ok())
        .unwrap_or_else(|| {
            SourceIdentity::new(
                ProviderId::new(LOCAL.to_owned()).expect("valid"),
                SourceScope::Global,
                "_".to_owned(),
            )
            .expect("valid")
        });
    DocumentOutcome {
        address,
        source_revision: res.source_revision.flatten(),
        retrieved_at: res.retrieved_at.with_timezone(&Utc),
        candidates: res
            .candidates
            .into_iter()
            .filter_map(map_candidate)
            .collect(),
        errors: res
            .errors
            .into_iter()
            .filter_map(|e| {
                FieldId::parse(&e.field).map(|field| DocumentFieldError {
                    field,
                    code: e.code.to_string(),
                    retryable: e.retryable,
                })
            })
            .collect(),
    }
}

fn map_candidate(c: models::MetadataFieldCandidate) -> Option<DocumentCandidate> {
    let field = FieldId::parse(&c.field)?;
    let reference = c.reference.clone().flatten().or_else(|| {
        c.image
            .as_ref()
            .and_then(|i| i.as_ref())
            .map(|i| i.reference.clone())
    });
    let value = match field.kind() {
        FieldKind::Text => c.text.flatten().or(reference).map(FieldValue::Text),
        FieldKind::Count => c
            .count
            .flatten()
            .and_then(|n| u64::try_from(n).ok())
            .map(FieldValue::Count),
        FieldKind::Reference => reference.map(FieldValue::Reference),
        FieldKind::CandidateList => c.candidates.flatten().map(|items| {
            let scope = c.ranking_scope.flatten();
            FieldValue::Candidates(
                items
                    .into_iter()
                    .map(|item| CandidateItem {
                        name: item.name,
                        external_id: Some(item.source.external_id),
                        url: item.source.url.flatten(),
                        rank: item.rank.flatten().and_then(|r| u32::try_from(r).ok()),
                        score: item.score.flatten(),
                        artists: item.artists.flatten().unwrap_or_default(),
                        release_name: item.release_name.flatten(),
                        duration_ms: item
                            .duration_ms
                            .flatten()
                            .and_then(|d| u64::try_from(d).ok()),
                        isrc: None,
                        recording_id: None,
                        ranking_scope: scope.clone(),
                    })
                    .collect(),
            )
        }),
    }?;

    Some(DocumentCandidate {
        field,
        source: CandidateSource {
            provider_id: c.source.provider_id,
            external_id: c.source.external_id,
            url: c.source.url.flatten(),
            match_basis: match c.source.match_basis {
                models::candidate_source::MatchBasis::Identifier => MatchBasis::Identifier,
                models::candidate_source::MatchBasis::EstablishedSource => {
                    MatchBasis::EstablishedSource
                }
            },
        },
        value,
        language: c.language.flatten(),
        licence: LicenceAssertion {
            id: c.licence.id,
            url: Some(c.licence.url),
            attribution_required: c.licence.attribution_required,
            redistribution_allowed: c.licence.redistribution_allowed,
            cache_allowed: c.licence.cache_allowed,
            share_alike: c.licence.share_alike,
            non_commercial: c.licence.non_commercial,
            storage_cap_bytes: c
                .licence
                .storage_cap_bytes
                .flatten()
                .and_then(|b| u64::try_from(b).ok()),
        },
        attribution: c.attribution.flatten().map(|a| Attribution {
            text: a.text,
            url: a.url.flatten(),
        }),
        source_url: c.reference.flatten(),
        rank: c.rank.flatten().and_then(|r| u32::try_from(r).ok()),
        score: c.score.flatten(),
        image: c.image.flatten().map(|i| ImageFact {
            role: i.role,
            width: i.width.flatten().and_then(|w| u32::try_from(w).ok()),
            height: i.height.flatten().and_then(|h| u32::try_from(h).ok()),
            content_type: i
                .content_type
                .flatten()
                .unwrap_or_else(|| "application/octet-stream".to_owned()),
        }),
        metric: c.metric.flatten().map(|m| MetricFact {
            unit: m.unit,
            population: m.population.flatten(),
            period: m.period.flatten(),
            as_of: m.as_of.flatten().map(|t| t.with_timezone(&Utc)),
        }),
    })
}

pub(crate) fn document_error(
    error: ApiError<default_api::FetchArtistMetadataError>,
) -> DocumentError {
    match error {
        ApiError::ResponseError(res) => {
            let code = res.entity.as_ref().and_then(|e| match e {
                default_api::FetchArtistMetadataError::Status400(r)
                | default_api::FetchArtistMetadataError::Status404(r)
                | default_api::FetchArtistMetadataError::Status422(r)
                | default_api::FetchArtistMetadataError::Status500(r)
                | default_api::FetchArtistMetadataError::Status503(r) => Some(r.code),
                default_api::FetchArtistMetadataError::UnknownValue(v) => v
                    .get("code")
                    .cloned()
                    .and_then(|v| serde_json::from_value(v).ok()),
            });
            match code {
                Some(models::ErrorCode::SourceNotFound) => DocumentError::NotFound,
                Some(models::ErrorCode::UnsupportedProvider) => DocumentError::Unsupported,
                Some(models::ErrorCode::ResolutionFailed) => DocumentError::ResolutionFailed,
                Some(models::ErrorCode::ProviderUnavailable) => {
                    DocumentError::Unavailable { retry_after: None }
                }
                Some(models::ErrorCode::InvalidRequest | models::ErrorCode::InternalError) => {
                    DocumentError::Malformed
                }
                None => match res.status.as_u16() {
                    404 => DocumentError::NotFound,
                    422 => DocumentError::Unsupported,
                    429 | 500..=599 => DocumentError::Unavailable { retry_after: None },
                    _ => DocumentError::Malformed,
                },
            }
        }
        ApiError::Reqwest(_) => DocumentError::Unavailable { retry_after: None },
        _ => DocumentError::Malformed,
    }
}
