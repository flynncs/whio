use std::time::Duration;

use reqwest::{Response, StatusCode};
use serde_json::Value;

use crate::metadata::{
    domain::{CandidateItem, FieldId, FieldValue},
    licences::LicenceAssertion,
    refresh::{CandidateSource, DocumentCandidate, DocumentError, DocumentFieldError},
};
use crate::platform::config::{ConfigError, Vars, invalid};

#[derive(Clone, Copy)]
pub(crate) enum NotFoundIs {
    SourceNotFound,
    ResolutionFailed,
}

pub(crate) async fn json(
    sent: Result<Response, reqwest::Error>,
    not_found: NotFoundIs,
) -> Result<Value, DocumentError> {
    prepare(sent, not_found)?
        .json::<Value>()
        .await
        .map_err(|_| DocumentError::ResolutionFailed)
}

pub(crate) fn prepare(
    sent: Result<Response, reqwest::Error>,
    not_found: NotFoundIs,
) -> Result<Response, DocumentError> {
    let response = sent.map_err(|_| DocumentError::Unavailable { retry_after: None })?;
    let status = response.status();
    if status == StatusCode::NOT_FOUND {
        return Err(match not_found {
            NotFoundIs::SourceNotFound => DocumentError::NotFound,
            NotFoundIs::ResolutionFailed => DocumentError::ResolutionFailed,
        });
    }
    if status == StatusCode::TOO_MANY_REQUESTS || status.is_server_error() {
        return Err(DocumentError::Unavailable {
            retry_after: retry_after(&response),
        });
    }
    if status.as_u16() >= 400 {
        return Err(DocumentError::ResolutionFailed);
    }
    Ok(response)
}

pub(crate) fn retry_after(response: &Response) -> Option<Duration> {
    response
        .headers()
        .get(reqwest::header::RETRY_AFTER)
        .and_then(|v| v.to_str().ok())
        .and_then(|v| v.trim().parse::<f64>().ok())
        .filter(|s| s.is_finite() && *s >= 0.0)
        .and_then(|s| Duration::try_from_secs_f64(s).ok())
}

pub(crate) fn field_error(field: FieldId, error: &DocumentError) -> DocumentFieldError {
    let (code, retryable) = match error {
        DocumentError::NotFound => ("source_not_found", false),
        DocumentError::Unavailable { .. } => ("provider_unavailable", true),
        _ => ("resolution_failed", false),
    };
    DocumentFieldError {
        field,
        code: code.to_owned(),
        retryable,
    }
}

pub(crate) fn resolution_error(field: FieldId) -> DocumentFieldError {
    DocumentFieldError {
        field,
        code: "resolution_failed".to_owned(),
        retryable: false,
    }
}

pub(crate) fn candidate(
    field: FieldId,
    source: CandidateSource,
    value: FieldValue,
    licence: LicenceAssertion,
) -> DocumentCandidate {
    DocumentCandidate {
        field,
        source,
        value,
        language: None,
        licence,
        attribution: None,
        source_url: None,
        rank: None,
        score: None,
        image: None,
        metric: None,
    }
}

pub(crate) fn licence(id: &str, url: Option<&str>, flags: [bool; 5]) -> LicenceAssertion {
    LicenceAssertion {
        id: id.to_owned(),
        url: url.map(str::to_owned),
        attribution_required: flags[0],
        redistribution_allowed: flags[1],
        cache_allowed: flags[2],
        share_alike: flags[3],
        non_commercial: flags[4],
        storage_cap_bytes: None,
    }
}

pub(crate) fn candidate_item(
    name: String,
    external_id: Option<String>,
    rank: Option<u32>,
    score: Option<f64>,
    ranking_scope: Option<String>,
) -> CandidateItem {
    CandidateItem {
        name,
        external_id,
        url: None,
        rank,
        score,
        artists: Vec::new(),
        release_name: None,
        duration_ms: None,
        isrc: None,
        recording_id: None,
        ranking_scope,
    }
}

pub(crate) fn http_url(value: Option<&Value>) -> Option<String> {
    value
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|u| u.starts_with("http://") || u.starts_with("https://"))
        .map(str::to_owned)
}

pub(crate) fn enabled_flag(vars: &Vars, name: &'static str) -> Result<bool, ConfigError> {
    match vars.get(name) {
        Some(raw) => raw
            .parse()
            .map_err(|_| invalid(name, raw, "must be true or false")),
        None => Ok(false),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use axum::{Router, http::StatusCode, response::IntoResponse, routing::get};
    use tokio::net::TcpListener;

    async fn serve(status: StatusCode, ra: Option<&'static str>, body: &'static str) -> String {
        let app = Router::new().route(
            "/",
            get(move || async move {
                let mut res = (status, body).into_response();
                if let Some(v) = ra {
                    res.headers_mut()
                        .insert(reqwest::header::RETRY_AFTER, v.parse().unwrap());
                }
                res
            }),
        );
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = listener.local_addr().unwrap();
        tokio::spawn(async move { axum::serve(listener, app).await.unwrap() });
        format!("http://{addr}/")
    }

    #[tokio::test]
    async fn status_and_retry_after_mapping() {
        let err = reqwest::Client::new()
            .get("http://127.0.0.1:0")
            .send()
            .await;
        assert_eq!(
            json(err, NotFoundIs::SourceNotFound).await,
            Err(DocumentError::Unavailable { retry_after: None })
        );
        let nf = serve(StatusCode::NOT_FOUND, None, "{}").await;
        let sent = reqwest::Client::new().get(&nf).send().await;
        assert_eq!(
            json(sent, NotFoundIs::SourceNotFound).await,
            Err(DocumentError::NotFound)
        );
        let rl = serve(StatusCode::TOO_MANY_REQUESTS, Some("12"), "{}").await;
        let sent = reqwest::Client::new().get(&rl).send().await;
        assert_eq!(
            json(sent, NotFoundIs::SourceNotFound).await,
            Err(DocumentError::Unavailable {
                retry_after: Some(Duration::from_secs(12))
            })
        );
    }
}
