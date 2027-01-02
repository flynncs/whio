use std::{sync::Arc, time::Duration};

use reqwest::{Url, header};
use serde_json::Value;

use crate::acquisition::ports::{ExpectedTrack, LookupError, MbId, MbRecording, MbRelease};
use crate::integrations::document_http::{self, NotFoundIs};
use crate::metadata::refresh::DocumentError;
use crate::platform::pacing::CallLimiter;

const RELEASE_CANDIDATES: u16 = 5;
const RECORDING_CANDIDATES: u16 = 10;

pub struct MusicBrainzClient {
    client: reqwest::Client,
    musicbrainz: Url,
    wikidata: Url,
    commons: Url,
    musicbrainz_agent: String,
    wikimedia_agent: String,
    limiter: Arc<CallLimiter>,
}

impl MusicBrainzClient {
    pub fn new(config: &super::config::Config) -> Result<Self, reqwest::Error> {
        Ok(Self {
            client: reqwest::Client::builder()
                .timeout(Duration::from_secs(20))
                .user_agent(crate::platform::http::USER_AGENT)
                .build()?,
            musicbrainz: Url::parse("https://musicbrainz.org/").expect("valid"),
            wikidata: Url::parse("https://www.wikidata.org/").expect("valid"),
            commons: Url::parse("https://commons.wikimedia.org/").expect("valid"),
            musicbrainz_agent: config.user_agent.clone(),
            wikimedia_agent: config.wikimedia_user_agent.clone(),
            limiter: Arc::new(CallLimiter::new(Duration::from_secs(1))),
        })
    }

    pub async fn fetch_artist(&self, mbid: &str) -> Result<Value, DocumentError> {
        self.lookup("artist", "url-rels+tags+genres", mbid).await
    }

    pub async fn release_candidates(
        &self,
        artist: &str,
        title: &str,
    ) -> Result<Vec<MbRelease>, LookupError> {
        let search = self
            .search("release", artist, title, RELEASE_CANDIDATES)
            .await
            .map_err(lookup_err)?;
        let entries = search
            .get("releases")
            .and_then(Value::as_array)
            .ok_or(LookupError::Malformed)?;
        let mut releases = Vec::new();
        for entry in entries.iter().take(usize::from(RELEASE_CANDIDATES)) {
            let id = mb_id(entry).ok_or(LookupError::Malformed)?;
            match self
                .lookup("release", "recordings+artist-credits", &id.to_string())
                .await
            {
                Ok(v) => releases.push(parse_release(&v)?),
                Err(DocumentError::NotFound) => {}
                Err(e) => return Err(lookup_err(e)),
            }
        }
        Ok(releases)
    }

    pub async fn release(&self, id: &MbId) -> Result<Option<MbRelease>, LookupError> {
        match self
            .lookup("release", "recordings+artist-credits", &id.to_string())
            .await
        {
            Ok(v) => parse_release(&v).map(Some),
            Err(DocumentError::NotFound) => Ok(None),
            Err(e) => Err(lookup_err(e)),
        }
    }

    pub async fn recording_candidates(
        &self,
        artist: &str,
        title: &str,
    ) -> Result<Vec<MbRecording>, LookupError> {
        let search = self
            .search("recording", artist, title, RECORDING_CANDIDATES)
            .await
            .map_err(lookup_err)?;
        search
            .get("recordings")
            .and_then(Value::as_array)
            .ok_or(LookupError::Malformed)?
            .iter()
            .take(usize::from(RECORDING_CANDIDATES))
            .map(parse_recording)
            .collect()
    }

    pub async fn recording(&self, id: &MbId) -> Result<Option<MbRecording>, LookupError> {
        match self
            .lookup("recording", "artist-credits", &id.to_string())
            .await
        {
            Ok(v) => parse_recording(&v).map(Some),
            Err(DocumentError::NotFound) => Ok(None),
            Err(e) => Err(lookup_err(e)),
        }
    }

    pub async fn fetch_wikidata_entity(&self, id: &str) -> Result<Value, DocumentError> {
        let url = self
            .wikidata
            .join("w/api.php")
            .map_err(|_| DocumentError::Malformed)?;
        self.get(
            url,
            &[
                ("action", "wbgetentities"),
                ("ids", id),
                ("props", "claims|sitelinks"),
                ("format", "json"),
                ("maxlag", "5"),
            ],
            &self.wikimedia_agent,
            NotFoundIs::ResolutionFailed,
            false,
        )
        .await
    }

    pub async fn fetch_commons_imageinfo(&self, file_name: &str) -> Result<Value, DocumentError> {
        let url = self
            .commons
            .join("w/api.php")
            .map_err(|_| DocumentError::Malformed)?;
        self.get(
            url,
            &[
                ("action", "query"),
                ("prop", "imageinfo"),
                ("iiprop", "extmetadata|url"),
                ("titles", &format!("File:{file_name}")),
                ("format", "json"),
                ("maxlag", "5"),
            ],
            &self.wikimedia_agent,
            NotFoundIs::ResolutionFailed,
            false,
        )
        .await
    }

    pub async fn fetch_wikipedia_summary(
        &self,
        host: &str,
        title: &str,
    ) -> Result<Value, DocumentError> {
        let mut url = Url::parse(&format!("https://{host}/api/rest_v1/page/summary/"))
            .map_err(|_| DocumentError::Malformed)?;
        url.path_segments_mut()
            .map_err(|_| DocumentError::Malformed)?
            .pop_if_empty()
            .push(&title.replace(' ', "_"));
        self.get(
            url,
            &[],
            &self.wikimedia_agent,
            NotFoundIs::ResolutionFailed,
            false,
        )
        .await
    }

    pub async fn fetch_wikipedia_extract(
        &self,
        host: &str,
        title: &str,
    ) -> Result<Value, DocumentError> {
        let url = Url::parse(&format!("https://{host}/w/api.php"))
            .map_err(|_| DocumentError::Malformed)?;
        self.get(
            url,
            &[
                ("action", "query"),
                ("prop", "extracts"),
                ("explaintext", "1"),
                ("titles", title),
                ("format", "json"),
                ("maxlag", "5"),
            ],
            &self.wikimedia_agent,
            NotFoundIs::ResolutionFailed,
            false,
        )
        .await
    }

    async fn search(
        &self,
        entity: &str,
        artist: &str,
        title: &str,
        limit: u16,
    ) -> Result<Value, DocumentError> {
        let esc = |s: &str| s.replace('\\', "\\\\").replace('"', "\\\"");
        let url = self
            .musicbrainz
            .join(&format!("ws/2/{entity}"))
            .map_err(|_| DocumentError::Malformed)?;
        let query = format!("{entity}:\"{}\" AND artist:\"{}\"", esc(title), esc(artist));
        let limit = limit.to_string();
        self.get(
            url,
            &[("query", &query), ("limit", &limit), ("fmt", "json")],
            &self.musicbrainz_agent,
            NotFoundIs::ResolutionFailed,
            true,
        )
        .await
    }

    async fn lookup(&self, entity: &str, includes: &str, id: &str) -> Result<Value, DocumentError> {
        let mut url = self
            .musicbrainz
            .join(&format!("ws/2/{entity}/"))
            .map_err(|_| DocumentError::Malformed)?;
        url.path_segments_mut()
            .map_err(|_| DocumentError::Malformed)?
            .pop_if_empty()
            .push(id);
        self.get(
            url,
            &[("inc", includes), ("fmt", "json")],
            &self.musicbrainz_agent,
            NotFoundIs::SourceNotFound,
            true,
        )
        .await
    }

    async fn get(
        &self,
        url: Url,
        params: &[(&str, &str)],
        user_agent: &str,
        not_found: NotFoundIs,
        paced: bool,
    ) -> Result<Value, DocumentError> {
        if paced {
            self.limiter.acquire().await;
        }
        let sent = self
            .client
            .get(url)
            .header(header::USER_AGENT, user_agent)
            .query(params)
            .send()
            .await
            .map_err(|e| e.without_url());
        document_http::json(sent, not_found).await
    }
}

fn lookup_err(e: DocumentError) -> LookupError {
    match e {
        DocumentError::Unavailable { .. } => LookupError::Unavailable,
        _ => LookupError::Malformed,
    }
}

fn mb_id(v: &Value) -> Option<MbId> {
    v.get("id").and_then(Value::as_str).and_then(MbId::parse)
}

fn artist_credit(v: &Value) -> String {
    v.get("artist-credit")
        .and_then(Value::as_array)
        .and_then(|c| c.first())
        .and_then(|c| c.get("name").and_then(Value::as_str))
        .unwrap_or_default()
        .to_owned()
}

fn length_ms(v: &Value) -> Option<u32> {
    v.get("length")
        .and_then(Value::as_u64)
        .and_then(|l| u32::try_from(l).ok())
}

fn parse_release(v: &Value) -> Result<MbRelease, LookupError> {
    let id = mb_id(v).ok_or(LookupError::Malformed)?;
    let title = v
        .get("title")
        .and_then(Value::as_str)
        .ok_or(LookupError::Malformed)?
        .to_owned();
    let media = v
        .get("media")
        .and_then(Value::as_array)
        .ok_or(LookupError::Malformed)?;
    let mut tracks = Vec::new();
    for medium in media {
        let disc = u16::try_from(medium.get("position").and_then(Value::as_u64).unwrap_or(0))
            .map_err(|_| LookupError::Malformed)?;
        for track in medium
            .get("tracks")
            .and_then(Value::as_array)
            .into_iter()
            .flatten()
        {
            let pos = track
                .get("position")
                .and_then(Value::as_u64)
                .or_else(|| track.get("number").and_then(Value::as_u64))
                .ok_or(LookupError::Malformed)?;
            tracks.push(ExpectedTrack {
                disc,
                position: u16::try_from(pos).map_err(|_| LookupError::Malformed)?,
                title: track
                    .get("title")
                    .and_then(Value::as_str)
                    .ok_or(LookupError::Malformed)?
                    .to_owned(),
                length_ms: length_ms(track),
            });
        }
    }
    tracks.sort_by_key(|t| (t.disc, t.position));
    Ok(MbRelease {
        id,
        artist: artist_credit(v),
        title,
        tracks,
    })
}

fn parse_recording(v: &Value) -> Result<MbRecording, LookupError> {
    Ok(MbRecording {
        id: mb_id(v).ok_or(LookupError::Malformed)?,
        artist: artist_credit(v),
        title: v
            .get("title")
            .and_then(Value::as_str)
            .ok_or(LookupError::Malformed)?
            .to_owned(),
        length_ms: length_ms(v),
    })
}
