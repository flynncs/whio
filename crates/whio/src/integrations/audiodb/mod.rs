use std::{sync::Arc, time::Duration};

use async_trait::async_trait;
use chrono::{DateTime, Utc};
use reqwest::{Url, header};
use serde_json::{Map, Value};

use crate::integrations::document_http::{self, NotFoundIs};
use crate::library::domain::SourceIdentity;
use crate::metadata::{
    capabilities::CapabilityError,
    domain::{Attribution, FieldId, FieldValue, ImageFact, MatchBasis},
    providers::DocumentProvider,
    refresh::{CandidateSource, DocumentError, DocumentOutcome},
    service::MetadataProfile,
};
use crate::platform::pacing::CallLimiter;

const PROVIDER: &str = "theaudiodb";
const BASE_URL: &str = "https://www.theaudiodb.com/";
const TERMS: &str = "https://www.theaudiodb.com/docs_terms_of_use.php";
const BIO_LANGS: &[(&str, &str)] = &[
    ("en", "strBiographyEN"),
    ("de", "strBiographyDE"),
    ("fr", "strBiographyFR"),
    ("zh", "strBiographyCN"),
    ("it", "strBiographyIT"),
    ("ja", "strBiographyJP"),
    ("ru", "strBiographyRU"),
    ("es", "strBiographyES"),
    ("pt", "strBiographyPT"),
    ("sv", "strBiographySE"),
    ("nl", "strBiographyNL"),
    ("hu", "strBiographyHU"),
    ("no", "strBiographyNO"),
    ("he", "strBiographyIL"),
    ("pl", "strBiographyPL"),
];
const WIDE: &[&str] = &[
    "strArtistWideThumb",
    "strArtistFanart",
    "strArtistFanart2",
    "strArtistFanart3",
    "strArtistFanart4",
];

pub mod config {
    use crate::integrations::document_http::enabled_flag;
    use crate::platform::config::{ConfigError, Vars, secret};

    const ENABLED: &str = "WHIO_AUDIODB_ENABLED";
    const KEY: &str = "WHIO_AUDIODB_KEY";

    #[derive(Debug, Clone)]
    pub struct Config {
        pub key: String,
    }

    pub(crate) fn from_vars(vars: &Vars) -> Result<Option<Config>, ConfigError> {
        if !enabled_flag(vars, ENABLED)? {
            return Ok(None);
        }
        let key = secret(vars, KEY, "WHIO_AUDIODB_KEY_FILE")?
            .ok_or(ConfigError::Missing { name: KEY })?;
        Ok(Some(Config { key }))
    }
}

pub(crate) mod client {
    use super::*;

    pub struct AudioDbClient {
        client: reqwest::Client,
        base_url: Url,
        key: String,
        limiter: Arc<CallLimiter>,
    }

    impl AudioDbClient {
        pub fn new(key: String) -> Result<Self, reqwest::Error> {
            Self::with_config(
                Url::parse(BASE_URL).expect("valid"),
                key,
                Arc::new(CallLimiter::new(Duration::from_secs(3))),
            )
        }

        pub(crate) fn with_config(
            base_url: Url,
            key: String,
            limiter: Arc<CallLimiter>,
        ) -> Result<Self, reqwest::Error> {
            let client = reqwest::Client::builder()
                .connect_timeout(Duration::from_secs(5))
                .timeout(Duration::from_secs(20))
                .user_agent(crate::platform::http::USER_AGENT)
                .build()?;
            Ok(Self {
                client,
                base_url,
                key,
                limiter,
            })
        }

        pub async fn fetch_artist_by_mbid(&self, mbid: &str) -> Result<Value, DocumentError> {
            self.limiter.acquire().await;
            let mut url = self.base_url.clone();
            url.path_segments_mut()
                .map_err(|_| DocumentError::Malformed)?
                .pop_if_empty()
                .extend(["api", "v1", "json", &self.key, "artist-mb.php"]);
            let sent = self
                .client
                .get(url)
                .header(header::USER_AGENT, crate::platform::http::USER_AGENT)
                .query(&[("i", mbid)])
                .send()
                .await
                .map_err(|e| e.without_url());
            document_http::json(sent, NotFoundIs::ResolutionFailed).await
        }
    }
}

pub(crate) mod artist {
    use super::*;

    pub(crate) fn parse_artist(payload: &Value) -> Result<&Map<String, Value>, DocumentError> {
        let artists = payload
            .as_object()
            .and_then(|o| o.get("artists"))
            .ok_or(DocumentError::ResolutionFailed)?;
        if artists.is_null() {
            return Err(DocumentError::NotFound);
        }
        artists
            .as_array()
            .ok_or(DocumentError::ResolutionFailed)?
            .first()
            .ok_or(DocumentError::NotFound)?
            .as_object()
            .ok_or(DocumentError::ResolutionFailed)
    }

    pub(crate) fn document(
        source: &SourceIdentity,
        artist: &Map<String, Value>,
        language: &str,
        fields: &[FieldId],
        retrieved_at: DateTime<Utc>,
    ) -> Result<DocumentOutcome, DocumentError> {
        let external_id = artist
            .get("strMusicBrainzID")
            .and_then(Value::as_str)
            .map(str::trim)
            .filter(|v| !v.is_empty())
            .ok_or(DocumentError::ResolutionFailed)?
            .to_owned();
        let id_url = artist
            .get("idArtist")
            .and_then(Value::as_str)
            .map(str::trim)
            .filter(|v| !v.is_empty())
            .map(|id| format!("https://www.theaudiodb.com/artist/{id}"));
        let producing = CandidateSource {
            provider_id: PROVIDER.to_owned(),
            external_id,
            url: id_url.clone(),
            match_basis: MatchBasis::EstablishedSource,
        };
        let cc = matches!(artist.get("strCreativeCommons"), Some(Value::Bool(true)))
            || artist
                .get("strCreativeCommons")
                .and_then(Value::as_str)
                .is_some_and(|s| matches!(s.trim().to_ascii_lowercase().as_str(), "true" | "yes"));
        let terms =
            document_http::licence(PROVIDER, Some(TERMS), [true, false, true, false, false]);
        let art_terms = if cc {
            document_http::licence(
                "commons:CC BY 4.0",
                Some("https://creativecommons.org/licenses/by/4.0/"),
                [true, true, true, false, false],
            )
        } else {
            terms.clone()
        };
        let attribution = Some(Attribution {
            text: "Data provided by TheAudioDB".to_owned(),
            url: id_url,
        });
        let mut candidates = Vec::new();
        let mut errors = Vec::new();

        if let Some((member, text)) = select_biography(artist, language) {
            if text.len() > 65_536 {
                errors.push(document_http::resolution_error(FieldId::BiographyContent));
            } else {
                let mut c = document_http::candidate(
                    FieldId::BiographyContent,
                    producing.clone(),
                    FieldValue::Text(text),
                    terms.clone(),
                );
                c.attribution = attribution.clone();
                candidates.push(c);
            }
            if let Some((lang, _)) = BIO_LANGS.iter().find(|(_, m)| *m == member) {
                let mut c = document_http::candidate(
                    FieldId::BiographyLanguage,
                    producing.clone(),
                    FieldValue::Text((*lang).to_owned()),
                    terms.clone(),
                );
                c.language = Some((*lang).to_owned());
                c.attribution = attribution.clone();
                candidates.push(c);
            }
        }
        for (field, members, role) in [
            (FieldId::ImagePortrait, &["strArtistThumb"][..], "portrait"),
            (FieldId::ImageWide, WIDE, "wide"),
        ] {
            match parse_image_field(artist, members) {
                Ok(Some(reference)) => {
                    let mut c = document_http::candidate(
                        field,
                        producing.clone(),
                        FieldValue::Reference(reference),
                        art_terms.clone(),
                    );
                    c.attribution = attribution.clone();
                    c.image = Some(ImageFact {
                        role: role.to_owned(),
                        width: None,
                        height: None,
                        content_type: "application/octet-stream".to_owned(),
                    });
                    candidates.push(c);
                }
                Ok(None) => {}
                Err(()) => errors.push(document_http::resolution_error(field)),
            }
        }
        candidates.retain(|c| fields.contains(&c.field));
        errors.retain(|e| fields.contains(&e.field));
        Ok(DocumentOutcome {
            address: source.clone(),
            source_revision: None,
            retrieved_at,
            candidates,
            errors,
        })
    }

    pub(crate) fn select_biography(
        artist: &Map<String, Value>,
        language: &str,
    ) -> Option<(&'static str, String)> {
        let first = BIO_LANGS
            .iter()
            .find(|(code, _)| *code == language && *code != "en")
            .map(|(_, m)| *m);
        let fallback = ["strBiographyEN", "strBiography"]
            .into_iter()
            .chain(BIO_LANGS.iter().skip(1).map(|(_, m)| *m));
        for member in first.into_iter().chain(fallback) {
            if let Some(text) = artist
                .get(member)
                .and_then(Value::as_str)
                .map(str::trim)
                .filter(|t| !t.is_empty())
            {
                return Some((member, text.to_owned()));
            }
        }
        None
    }

    fn parse_image_field(
        artist: &Map<String, Value>,
        members: &[&str],
    ) -> Result<Option<String>, ()> {
        for member in members {
            match artist.get(*member) {
                None | Some(Value::Null) => continue,
                Some(v @ Value::String(_)) => {
                    if let Some(url) = document_http::http_url(Some(v)) {
                        return Ok(Some(url));
                    }
                }
                Some(_) => return Err(()),
            }
        }
        Ok(None)
    }
}

pub struct AudioDbDocuments {
    client: client::AudioDbClient,
}

impl AudioDbDocuments {
    pub fn new(config: &config::Config) -> Result<Self, reqwest::Error> {
        Ok(Self {
            client: client::AudioDbClient::new(config.key.clone())?,
        })
    }

    #[cfg(test)]
    pub(crate) fn with_config(
        base_url: Url,
        key: String,
        limiter: Arc<CallLimiter>,
    ) -> Result<Self, reqwest::Error> {
        Ok(Self {
            client: client::AudioDbClient::with_config(base_url, key, limiter)?,
        })
    }
}

#[async_trait]
impl DocumentProvider for AudioDbDocuments {
    fn provider_id(&self) -> &str {
        PROVIDER
    }

    async fn advertised(&self) -> Result<bool, CapabilityError> {
        Ok(true)
    }

    async fn fetch(
        &self,
        source: &SourceIdentity,
        _profile: &MetadataProfile,
        language: &str,
        fields: &[FieldId],
    ) -> Result<DocumentOutcome, DocumentError> {
        let payload = self
            .client
            .fetch_artist_by_mbid(source.external_id())
            .await?;
        let artist = artist::parse_artist(&payload)?;
        artist::document(source, artist, language, fields, Utc::now())
    }
}

#[cfg(test)]
#[path = "tests.rs"]
mod ported_tests;
