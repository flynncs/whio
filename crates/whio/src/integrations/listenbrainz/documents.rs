use std::{sync::Arc, time::Duration};

use chrono::Utc;
use reqwest::{Url, header};
use serde_json::Value;

use crate::integrations::document_http::{self, NotFoundIs};
use crate::library::domain::SourceIdentity;
use crate::metadata::{
    domain::{Attribution, CandidateItem, FieldId, FieldValue, MatchBasis, MetricFact},
    refresh::{CandidateSource, DocumentCandidate, DocumentError, DocumentOutcome},
};
use crate::platform::{
    config::{ConfigError, Vars, secret},
    pacing::CallLimiter,
};

const PROVIDER: &str = "listenbrainz";
const API: &str = "https://api.listenbrainz.org/";
const LABS: &str = "https://labs.api.listenbrainz.org/";
const TOP_TRACKS_SCOPE: &str = "listenbrainz.popularity.top-recordings-for-artist";
const LICENSE: &str = "https://listenbrainz.readthedocs.io/en/latest/users/api/index.html";
const LIMIT: usize = 50;

pub const DEFAULT_ALGORITHM: &str =
    "session_based_days_7500_session_300_contribution_5_threshold_10_limit_100_filter_True_skip_30";

#[derive(Debug, Clone)]
pub struct Config {
    pub token: String,
    pub algorithm: String,
}

pub(crate) fn from_vars(vars: &Vars) -> Result<Option<Config>, ConfigError> {
    if !document_http::enabled_flag(vars, "WHIO_LISTENBRAINZ_METADATA_ENABLED")? {
        return Ok(None);
    }
    let token = secret(
        vars,
        "WHIO_LISTENBRAINZ_TOKEN",
        "WHIO_LISTENBRAINZ_TOKEN_FILE",
    )?
    .ok_or(ConfigError::Missing {
        name: "WHIO_LISTENBRAINZ_TOKEN",
    })?;
    let algorithm = vars
        .get("WHIO_LISTENBRAINZ_ALGORITHM")
        .map(|v| v.trim())
        .filter(|v| !v.is_empty())
        .unwrap_or(DEFAULT_ALGORITHM)
        .to_owned();
    Ok(Some(Config { token, algorithm }))
}

pub struct ListenBrainzDocuments {
    client: reqwest::Client,
    api: Url,
    labs: Url,
    token: String,
    algorithm: String,
    limiter: Arc<CallLimiter>,
}

impl ListenBrainzDocuments {
    pub fn new(config: &Config, limiter: Arc<CallLimiter>) -> Result<Self, reqwest::Error> {
        Ok(Self {
            client: reqwest::Client::builder()
                .timeout(Duration::from_secs(20))
                .user_agent(crate::platform::http::USER_AGENT)
                .build()?,
            api: Url::parse(API).expect("valid"),
            labs: Url::parse(LABS).expect("valid"),
            token: config.token.clone(),
            algorithm: config.algorithm.clone(),
            limiter,
        })
    }

    pub async fn fetch_document(
        &self,
        source: &SourceIdentity,
        fields: &[FieldId],
    ) -> Result<DocumentOutcome, DocumentError> {
        let mbid = source.external_id();
        let mut candidates = Vec::new();
        let mut errors = Vec::new();

        if fields.contains(&FieldId::Similar) {
            let url = self
                .labs
                .join("similar-artists/json")
                .map_err(|_| DocumentError::Malformed)?;
            let res = self
                .send_json(
                    self.client
                        .get(url)
                        .query(&[("artist_mbids", mbid), ("algorithm", &self.algorithm)]),
                    false,
                )
                .await
                .and_then(|v| parse_similar_artists(&v, mbid));
            match res {
                Ok(items) if !items.is_empty() => {
                    candidates.push(list_candidate(
                        FieldId::Similar,
                        mbid,
                        items,
                        &self.algorithm,
                    ));
                }
                Ok(_) => {}
                Err(e) => errors.push(document_http::field_error(FieldId::Similar, &e)),
            }
        }

        if fields.contains(&FieldId::TopTracks) {
            let url = self
                .api
                .join(&format!("1/popularity/top-recordings-for-artist/{mbid}"))
                .map_err(|_| DocumentError::Malformed)?;
            let res = self
                .send_json(self.client.get(url), true)
                .await
                .and_then(|v| {
                    let arr = v.as_array().ok_or(DocumentError::ResolutionFailed)?;
                    parse_recordings(&arr[..arr.len().min(LIMIT)])
                });
            match res {
                Ok(items) if !items.is_empty() => {
                    candidates.push(list_candidate(
                        FieldId::TopTracks,
                        mbid,
                        items,
                        TOP_TRACKS_SCOPE,
                    ));
                }
                Ok(_) => {}
                Err(e) => errors.push(document_http::field_error(FieldId::TopTracks, &e)),
            }
        }

        if fields.contains(&FieldId::MetricListen) || fields.contains(&FieldId::MetricListener) {
            let url = self
                .api
                .join("1/popularity/artist")
                .map_err(|_| DocumentError::Malformed)?;
            let res = self
                .send_json(
                    self.client
                        .post(url)
                        .json(&serde_json::json!({ "artist_mbids": [mbid] })),
                    true,
                )
                .await
                .and_then(|v| parse_artist_popularity(&v, mbid));
            match res {
                Ok(Some((listens, users))) => {
                    if fields.contains(&FieldId::MetricListen)
                        && let Some(c) = listens
                    {
                        candidates.push(metric_candidate(
                            FieldId::MetricListen,
                            mbid,
                            c,
                            "listens",
                        ));
                    }
                    if fields.contains(&FieldId::MetricListener)
                        && let Some(c) = users
                    {
                        candidates.push(metric_candidate(
                            FieldId::MetricListener,
                            mbid,
                            c,
                            "listeners",
                        ));
                    }
                }
                Ok(None) => {}
                Err(e) => {
                    for f in [FieldId::MetricListen, FieldId::MetricListener] {
                        if fields.contains(&f) {
                            errors.push(document_http::field_error(f, &e));
                        }
                    }
                }
            }
        }

        Ok(DocumentOutcome {
            address: source.clone(),
            source_revision: None,
            retrieved_at: Utc::now(),
            candidates,
            errors,
        })
    }

    async fn send_json(
        &self,
        mut req: reqwest::RequestBuilder,
        authorized: bool,
    ) -> Result<Value, DocumentError> {
        self.limiter.acquire().await;
        if authorized {
            req = req.header(header::AUTHORIZATION, format!("Token {}", self.token));
        }
        let sent = req.send().await.map_err(|e| e.without_url());
        document_http::json(sent, NotFoundIs::SourceNotFound).await
    }
}

fn lb_source(external_id: &str) -> CandidateSource {
    CandidateSource {
        provider_id: PROVIDER.to_owned(),
        external_id: external_id.to_owned(),
        url: None,
        match_basis: MatchBasis::Identifier,
    }
}

fn lb_licence() -> crate::metadata::licences::LicenceAssertion {
    document_http::licence(PROVIDER, Some(LICENSE), [true, false, true, false, false])
}

fn list_candidate(
    field: FieldId,
    external_id: &str,
    mut items: Vec<CandidateItem>,
    scope: &str,
) -> DocumentCandidate {
    for item in &mut items {
        item.ranking_scope = Some(scope.to_owned());
    }
    let mut c = document_http::candidate(
        field,
        lb_source(external_id),
        FieldValue::Candidates(items),
        lb_licence(),
    );
    c.attribution = Some(Attribution {
        text: "ListenBrainz".to_owned(),
        url: Some("https://listenbrainz.org".to_owned()),
    });
    c
}

fn metric_candidate(
    field: FieldId,
    external_id: &str,
    count: u64,
    unit: &str,
) -> DocumentCandidate {
    let mut c = document_http::candidate(
        field,
        lb_source(external_id),
        FieldValue::Count(count),
        lb_licence(),
    );
    c.metric = Some(MetricFact {
        unit: unit.to_owned(),
        population: Some("ListenBrainz users".to_owned()),
        period: None,
        as_of: None,
    });
    c
}

fn req_str(v: Option<&Value>) -> Result<String, DocumentError> {
    v.and_then(Value::as_str)
        .map(str::trim)
        .filter(|t| !t.is_empty())
        .map(str::to_owned)
        .ok_or(DocumentError::ResolutionFailed)
}

fn opt_u64(v: Option<&Value>) -> Result<Option<u64>, DocumentError> {
    match v {
        None | Some(Value::Null) => Ok(None),
        Some(Value::Number(n)) => n.as_u64().map(Some).ok_or(DocumentError::ResolutionFailed),
        Some(_) => Err(DocumentError::ResolutionFailed),
    }
}

fn parse_similar_artists(payload: &Value, mbid: &str) -> Result<Vec<CandidateItem>, DocumentError> {
    let entries = payload.as_array().ok_or(DocumentError::ResolutionFailed)?;
    let mut result = Vec::new();
    for entry in entries.iter().take(LIMIT) {
        let obj = entry.as_object().ok_or(DocumentError::ResolutionFailed)?;
        if let Some(r) = obj.get("reference_mbid")
            && !r.is_null()
            && r.as_str() != Some(mbid)
        {
            return Err(DocumentError::ResolutionFailed);
        }
        let score = match obj.get("score") {
            None | Some(Value::Null) => None,
            Some(Value::Number(n)) => Some(n.as_f64().ok_or(DocumentError::ResolutionFailed)?),
            Some(_) => return Err(DocumentError::ResolutionFailed),
        };
        result.push(document_http::candidate_item(
            req_str(obj.get("name"))?,
            Some(req_str(obj.get("artist_mbid"))?),
            Some(result.len() as u32),
            score,
            None,
        ));
    }
    Ok(result)
}

fn parse_recordings(payload: &[Value]) -> Result<Vec<CandidateItem>, DocumentError> {
    let mut result = Vec::new();
    for entry in payload {
        let obj = entry.as_object().ok_or(DocumentError::ResolutionFailed)?;
        let id = req_str(obj.get("recording_mbid"))?;
        let name = match obj.get("recording_name") {
            None | Some(Value::Null) => continue,
            Some(Value::String(s)) if s.trim().is_empty() => continue,
            Some(Value::String(s)) => s.trim().to_owned(),
            Some(_) => return Err(DocumentError::ResolutionFailed),
        };
        let listens = opt_u64(obj.get("total_listen_count"))?;
        let users = opt_u64(obj.get("total_user_count"))?;
        result.push(document_http::candidate_item(
            name,
            Some(id),
            listens.and_then(|c| u32::try_from(c).ok()),
            users.map(|c| c as f64),
            Some(TOP_TRACKS_SCOPE.to_owned()),
        ));
        if result.len() == LIMIT {
            break;
        }
    }
    Ok(result)
}

type ArtistPopularity = Option<(Option<u64>, Option<u64>)>;

fn parse_artist_popularity(payload: &Value, mbid: &str) -> Result<ArtistPopularity, DocumentError> {
    let Some(first) = payload
        .as_array()
        .ok_or(DocumentError::ResolutionFailed)?
        .first()
    else {
        return Ok(None);
    };
    let obj = first.as_object().ok_or(DocumentError::ResolutionFailed)?;
    if req_str(obj.get("artist_mbid"))? != mbid {
        return Err(DocumentError::ResolutionFailed);
    }
    Ok(Some((
        opt_u64(obj.get("total_listen_count"))?,
        opt_u64(obj.get("total_user_count"))?,
    )))
}
