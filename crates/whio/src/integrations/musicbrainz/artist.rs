use std::{collections::BTreeSet, sync::Arc};

use chrono::Utc;
use reqwest::Url;
use serde_json::{Map, Value};

use crate::integrations::document_http::{self, candidate, candidate_item, http_url, licence};
use crate::library::domain::SourceIdentity;
use crate::metadata::{
    domain::{Attribution, FieldId, FieldValue, ImageFact, MatchBasis},
    refresh::{
        CandidateSource, DocumentCandidate, DocumentError, DocumentFieldError, DocumentOutcome,
    },
};

use super::client::MusicBrainzClient;

const PAGE_TYPES: &[&str] = &[
    "official homepage",
    "wikipedia",
    "wikidata",
    "discogs",
    "last.fm",
];
const BIOGRAPHY_FIELDS: &[FieldId] = &[
    FieldId::BiographySummary,
    FieldId::BiographyContent,
    FieldId::BiographyLanguage,
];

pub struct MusicBrainzDocuments {
    client: Arc<MusicBrainzClient>,
    provider_id: String,
}

impl MusicBrainzDocuments {
    pub fn new(config: &super::config::Config) -> Result<Self, reqwest::Error> {
        Ok(Self::with_client(Arc::new(MusicBrainzClient::new(config)?)))
    }

    pub fn with_client(client: Arc<MusicBrainzClient>) -> Self {
        Self {
            client,
            provider_id: "musicbrainz".to_owned(),
        }
    }

    pub fn for_provider(&self, provider_id: &str) -> Self {
        Self {
            client: Arc::clone(&self.client),
            provider_id: provider_id.to_owned(),
        }
    }

    pub(crate) fn provider_id(&self) -> &str {
        &self.provider_id
    }

    pub async fn fetch(
        &self,
        source: &SourceIdentity,
        language: &str,
        fields: &[FieldId],
    ) -> Result<DocumentOutcome, DocumentError> {
        let raw = self.client.fetch_artist(source.external_id()).await?;
        let artist = raw.as_object().ok_or(DocumentError::ResolutionFailed)?;
        if artist.get("id").and_then(Value::as_str).map(str::trim) != Some(source.external_id()) {
            return Err(DocumentError::ResolutionFailed);
        }
        let relations = parse_relations(artist)?;
        let mut candidates = vec![candidate(
            FieldId::IdentityMbid,
            mb_source(
                source,
                format!(
                    "https://musicbrainz.org/artist/{}",
                    encode_path(source.external_id())
                ),
                MatchBasis::Identifier,
            ),
            FieldValue::Text(source.external_id().to_owned()),
            mb_core_licence(),
        )];
        candidates.extend(page_url_candidates(source, &relations));
        if let Some(tags) = tag_candidate(source, artist)? {
            candidates.push(tags);
        }
        let mut errors = Vec::new();
        if fields
            .iter()
            .any(|f| BIOGRAPHY_FIELDS.contains(f) || *f == FieldId::ImagePortrait)
        {
            self.fetch_chain(&relations, language, &mut candidates, &mut errors)
                .await;
        }
        candidates.retain(|c| fields.contains(&c.field));
        errors.retain(|e| fields.contains(&e.field));
        Ok(DocumentOutcome {
            address: source.clone(),
            source_revision: None,
            retrieved_at: Utc::now(),
            candidates,
            errors,
        })
    }

    async fn fetch_chain(
        &self,
        relations: &[(String, String)],
        language: &str,
        candidates: &mut Vec<DocumentCandidate>,
        errors: &mut Vec<DocumentFieldError>,
    ) {
        let wiki_rel = relations
            .iter()
            .filter(|(k, _)| k == "wikipedia")
            .find_map(|(_, r)| wikipedia_target(r));
        let mut entity = None;
        let mut files: Vec<String> = relations
            .iter()
            .filter(|(k, _)| k == "image")
            .filter_map(|(_, r)| commons_name_from_url(r))
            .collect();

        if let Some(id) = wikidata_entity_id(relations) {
            match self
                .client
                .fetch_wikidata_entity(&id)
                .await
                .and_then(|v| parse_wikidata_entity(&v, &id))
            {
                Ok(val) => {
                    match p18_file_names(&val) {
                        Ok(names) => {
                            for name in names {
                                if !files.contains(&name) {
                                    files.push(name);
                                }
                            }
                        }
                        Err(e) => {
                            errors.push(document_http::field_error(FieldId::ImagePortrait, &e))
                        }
                    }
                    entity = Some(val);
                }
                Err(e) => {
                    errors.push(document_http::field_error(FieldId::ImagePortrait, &e));
                    if wiki_rel.is_none() {
                        errors.extend(
                            BIOGRAPHY_FIELDS
                                .iter()
                                .map(|&f| document_http::field_error(f, &e)),
                        );
                    }
                }
            }
        }

        for (rank, name) in files.into_iter().enumerate() {
            match self
                .client
                .fetch_commons_imageinfo(&name)
                .await
                .and_then(|v| parse_commons_imageinfo(&v, &name))
            {
                Ok(Some(img)) => candidates.push(image_candidate(img, rank as u32)),
                Ok(None) => errors.push(document_http::resolution_error(FieldId::ImagePortrait)),
                Err(e) => errors.push(document_http::field_error(FieldId::ImagePortrait, &e)),
            }
        }

        let target = wiki_rel.or_else(|| {
            entity
                .as_ref()
                .and_then(|v| sitelink_wiki_target(v.get("sitelinks")?, language))
        });
        if let Some((host, title)) = target {
            self.fetch_biography(&host, &title, candidates, errors)
                .await;
        }
    }

    async fn fetch_biography(
        &self,
        host: &str,
        requested_title: &str,
        candidates: &mut Vec<DocumentCandidate>,
        errors: &mut Vec<DocumentFieldError>,
    ) {
        let summary = match self
            .client
            .fetch_wikipedia_summary(host, requested_title)
            .await
            .and_then(|v| parse_wiki_summary(&v))
        {
            Ok(s) => Some(s),
            Err(e) => {
                errors.push(document_http::field_error(FieldId::BiographySummary, &e));
                None
            }
        };
        if summary.as_ref().and_then(|s| s.0.as_deref()) == Some("disambiguation") {
            return;
        }
        let extract = match self
            .client
            .fetch_wikipedia_extract(host, requested_title)
            .await
            .and_then(|v| parse_wiki_extract(&v))
        {
            Ok(v) => v,
            Err(e) => {
                errors.push(document_http::field_error(FieldId::BiographyContent, &e));
                None
            }
        };
        let title = summary
            .as_ref()
            .and_then(|s| s.2.as_deref())
            .filter(|v| !v.trim().is_empty())
            .unwrap_or(requested_title);
        let page_url = summary
            .as_ref()
            .and_then(|s| s.3.clone())
            .unwrap_or_else(|| {
                format!(
                    "https://{host}/wiki/{}",
                    encode_path(&requested_title.replace(' ', "_"))
                )
            });

        let mut emitted = false;
        for (field, limit, text) in [
            (
                FieldId::BiographySummary,
                4_096usize,
                summary.as_ref().and_then(|s| s.1.as_deref()),
            ),
            (FieldId::BiographyContent, 65_536usize, extract.as_deref()),
        ] {
            if let Some(t) = text.filter(|t| !t.trim().is_empty()) {
                if t.len() > limit {
                    errors.push(document_http::resolution_error(field));
                } else {
                    candidates.push(wiki_candidate(field, title, &page_url, t, None));
                    emitted = true;
                }
            }
        }
        if emitted
            && let Some(lang) = host
                .strip_suffix(".wikipedia.org")
                .filter(|l| l.len() >= 2)
                .and_then(|l| l.split('.').next())
        {
            candidates.push(wiki_candidate(
                FieldId::BiographyLanguage,
                title,
                &page_url,
                lang,
                Some(lang.to_owned()),
            ));
        }
    }
}

struct CommonsImage {
    name: String,
    page: String,
    image: String,
    licence: String,
    licence_url: Option<String>,
    attribution: Option<String>,
    required: bool,
    share_alike: bool,
}

fn parse_relations(artist: &Map<String, Value>) -> Result<Vec<(String, String)>, DocumentError> {
    let Some(val) = artist.get("relations") else {
        return Ok(Vec::new());
    };
    val.as_array()
        .ok_or(DocumentError::ResolutionFailed)?
        .iter()
        .map(|entry| {
            let obj = entry.as_object().ok_or(DocumentError::ResolutionFailed)?;
            let kind = obj
                .get("type")
                .and_then(Value::as_str)
                .unwrap_or_default()
                .to_owned();
            let res = obj
                .get("url")
                .and_then(|u| u.get("resource"))
                .and_then(Value::as_str)
                .map(str::trim)
                .unwrap_or_default()
                .to_owned();
            Ok((kind, res))
        })
        .collect()
}

fn page_url_candidates(
    source: &SourceIdentity,
    relations: &[(String, String)],
) -> Vec<DocumentCandidate> {
    let mut seen = BTreeSet::new();
    relations
        .iter()
        .filter(|(k, r)| {
            PAGE_TYPES.contains(&k.as_str()) && !r.is_empty() && seen.insert(r.clone())
        })
        .enumerate()
        .map(|(rank, (_, r))| {
            let mut c = candidate(
                FieldId::PageUrl,
                mb_source(source, r.clone(), MatchBasis::EstablishedSource),
                FieldValue::Reference(r.clone()),
                mb_core_licence(),
            );
            c.source_url = Some(r.clone());
            c.rank = Some(rank as u32);
            c
        })
        .collect()
}

fn tag_candidate(
    source: &SourceIdentity,
    artist: &Map<String, Value>,
) -> Result<Option<DocumentCandidate>, DocumentError> {
    let mut names = Vec::new();
    for member in ["tags", "genres"] {
        let Some(val) = artist.get(member) else {
            continue;
        };
        for entry in val.as_array().ok_or(DocumentError::ResolutionFailed)? {
            let name = entry
                .as_object()
                .ok_or(DocumentError::ResolutionFailed)?
                .get("name")
                .and_then(Value::as_str)
                .ok_or(DocumentError::ResolutionFailed)?
                .trim();
            if !name.is_empty() && name.len() <= 128 {
                names.push(name.to_owned());
            }
        }
    }
    names.truncate(32);
    if names.is_empty() {
        return Ok(None);
    }
    let items = names
        .into_iter()
        .enumerate()
        .map(|(rank, name)| {
            candidate_item(
                name,
                Some(source.external_id().to_owned()),
                Some(rank as u32),
                None,
                None,
            )
        })
        .collect();
    let mut c = candidate(
        FieldId::Tag,
        mb_source(
            source,
            format!(
                "https://musicbrainz.org/artist/{}",
                encode_path(source.external_id())
            ),
            MatchBasis::Identifier,
        ),
        FieldValue::Candidates(items),
        licence(
            "musicbrainz.supplementary",
            Some("https://creativecommons.org/licenses/by-nc-sa/3.0/"),
            [true, true, true, true, true],
        ),
    );
    c.attribution = Some(Attribution {
        text: "MusicBrainz".to_owned(),
        url: Some("https://musicbrainz.org".to_owned()),
    });
    Ok(Some(c))
}

fn wikidata_entity_id(relations: &[(String, String)]) -> Option<String> {
    relations
        .iter()
        .filter(|(k, _)| k == "wikidata")
        .find_map(|(_, r)| {
            let url = Url::parse(r).ok()?;
            if !matches!(url.host_str()?, "www.wikidata.org" | "wikidata.org") {
                return None;
            }
            let id = url.path().strip_prefix("/wiki/")?;
            (id.strip_prefix('Q')?.chars().all(|c| c.is_ascii_digit()) && id.len() > 1)
                .then(|| id.to_owned())
        })
}

fn parse_wikidata_entity(payload: &Value, id: &str) -> Result<Map<String, Value>, DocumentError> {
    let entities = payload
        .get("entities")
        .and_then(Value::as_object)
        .ok_or(DocumentError::ResolutionFailed)?;
    match entities.get(id) {
        None | Some(Value::Null) => Ok(Map::new()),
        Some(v) => v
            .as_object()
            .cloned()
            .ok_or(DocumentError::ResolutionFailed),
    }
}

fn p18_file_names(entity: &Map<String, Value>) -> Result<Vec<String>, DocumentError> {
    let Some(claims) = entity.get("claims") else {
        return Ok(Vec::new());
    };
    let Some(items) = claims
        .as_object()
        .ok_or(DocumentError::ResolutionFailed)?
        .get("P18")
    else {
        return Ok(Vec::new());
    };
    let mut names = Vec::new();
    for item in items.as_array().ok_or(DocumentError::ResolutionFailed)? {
        let obj = item.as_object().ok_or(DocumentError::ResolutionFailed)?;
        if let Some(val) = obj
            .get("mainsnak")
            .and_then(|v| v.get("datavalue"))
            .and_then(|v| v.get("value"))
            .and_then(Value::as_str)
            && let Some(name) = commons_file_name(val)
        {
            names.push(name);
        }
    }
    Ok(names)
}

fn parse_commons_imageinfo(
    payload: &Value,
    name: &str,
) -> Result<Option<CommonsImage>, DocumentError> {
    let Some(pages) = payload
        .as_object()
        .ok_or(DocumentError::ResolutionFailed)?
        .get("query")
        .and_then(|q| q.as_object())
        .and_then(|q| q.get("pages"))
    else {
        return Ok(None);
    };
    for page in pages
        .as_object()
        .ok_or(DocumentError::ResolutionFailed)?
        .values()
    {
        let page = page.as_object().ok_or(DocumentError::ResolutionFailed)?;
        if page
            .get("title")
            .and_then(Value::as_str)
            .is_some_and(|t| commons_file_name(t).as_deref() != Some(name))
        {
            continue;
        }
        if page.contains_key("missing") {
            return Err(DocumentError::ResolutionFailed);
        }
        let Some(info) = page
            .get("imageinfo")
            .and_then(Value::as_array)
            .and_then(|a| a.first())
            .and_then(Value::as_object)
        else {
            continue;
        };
        let Some(meta) = info.get("extmetadata").and_then(Value::as_object) else {
            continue;
        };
        let text = |key: &str| {
            meta.get(key)
                .and_then(|v| v.get("value").or(Some(v)))
                .and_then(Value::as_str)
                .map(str::trim)
                .filter(|v| !v.is_empty())
                .map(str::to_owned)
        };
        let Some(lic) = text("LicenseShortName").filter(|l| l.len() + 8 <= 200) else {
            continue;
        };
        let attribution = ["Artist", "Credit"].into_iter().find_map(|k| {
            text(k)
                .map(|v| strip_markup(&v))
                .filter(|v| !v.is_empty() && v.len() <= 1000)
        });
        let required = meta
            .get("AttributionRequired")
            .and_then(|v| v.get("value").or(Some(v)))
            .map(|v| match v {
                Value::Bool(b) => *b,
                Value::String(s) => {
                    matches!(s.trim().to_ascii_lowercase().as_str(), "true" | "yes" | "1")
                }
                _ => true,
            })
            .unwrap_or(true);
        let page_url = http_url(info.get("descriptionurl")).unwrap_or_else(|| {
            format!(
                "https://commons.wikimedia.org/wiki/File:{}",
                encode_path(&name.replace(' ', "_"))
            )
        });
        let image = http_url(info.get("url")).unwrap_or_else(|| page_url.clone());
        let share_alike = lic
            .to_ascii_lowercase()
            .split(|c: char| !c.is_ascii_alphanumeric())
            .any(|t| t == "sa");
        return Ok(Some(CommonsImage {
            name: name.to_owned(),
            page: page_url,
            image,
            licence: lic,
            licence_url: text("LicenseUrl"),
            attribution,
            required,
            share_alike,
        }));
    }
    Ok(None)
}

fn image_candidate(img: CommonsImage, rank: u32) -> DocumentCandidate {
    let lic_url = img.licence_url.unwrap_or_else(|| img.page.clone());
    let mut c = candidate(
        FieldId::ImagePortrait,
        CandidateSource {
            provider_id: "commons".to_owned(),
            external_id: img.name,
            url: Some(img.page),
            match_basis: MatchBasis::EstablishedSource,
        },
        FieldValue::Reference(img.image),
        licence(
            &format!("commons:{}", img.licence),
            Some(&lic_url),
            [img.required, true, true, img.share_alike, false],
        ),
    );
    c.attribution = img.attribution.map(|text| Attribution { text, url: None });
    c.rank = Some(rank);
    c.image = Some(ImageFact {
        role: "portrait".to_owned(),
        width: None,
        height: None,
        content_type: "application/octet-stream".to_owned(),
    });
    c
}

fn wiki_candidate(
    field: FieldId,
    title: &str,
    url: &str,
    text: &str,
    language: Option<String>,
) -> DocumentCandidate {
    let mut c = candidate(
        field,
        CandidateSource {
            provider_id: "wikipedia".to_owned(),
            external_id: title.to_owned(),
            url: Some(url.to_owned()),
            match_basis: MatchBasis::EstablishedSource,
        },
        FieldValue::Text(text.to_owned()),
        licence(
            "wikipedia",
            Some("https://creativecommons.org/licenses/by-sa/4.0/"),
            [true, true, true, true, false],
        ),
    );
    c.language = language;
    c.attribution = Some(Attribution {
        text: title.to_owned(),
        url: Some(url.to_owned()),
    });
    c.source_url = Some(url.to_owned());
    c
}

fn mb_source(source: &SourceIdentity, url: String, match_basis: MatchBasis) -> CandidateSource {
    CandidateSource {
        provider_id: "musicbrainz".to_owned(),
        external_id: source.external_id().to_owned(),
        url: Some(url),
        match_basis,
    }
}

fn mb_core_licence() -> crate::metadata::licences::LicenceAssertion {
    licence(
        "musicbrainz",
        Some("https://creativecommons.org/publicdomain/zero/1.0/"),
        [false, true, true, false, false],
    )
}

fn wikipedia_target(raw: &str) -> Option<(String, String)> {
    let url = Url::parse(raw).ok()?;
    let host = url.host_str()?.to_ascii_lowercase();
    let rest = url.path().strip_prefix("/wiki/")?;
    if !host.ends_with(".wikipedia.org") {
        return None;
    }
    let title = url::form_urlencoded::parse(format!("t={rest}").as_bytes())
        .next()?
        .1
        .replace('_', " ")
        .trim()
        .to_owned();
    (!title.is_empty()).then_some((host, title))
}

fn sitelink_wiki_target(sitelinks: &Value, language: &str) -> Option<(String, String)> {
    let links = sitelinks.as_object()?;
    let primary = if language == "en" { "en" } else { language };
    for code in [Some(primary), (primary != "en").then_some("en")]
        .into_iter()
        .flatten()
    {
        if let Some(title) = links
            .get(&format!("{code}wiki"))
            .and_then(|e| e.get("title"))
            .and_then(Value::as_str)
            .map(str::trim)
            .filter(|t| !t.is_empty())
        {
            return Some((format!("{code}.wikipedia.org"), title.to_owned()));
        }
    }
    None
}

type WikiSummary = (
    Option<String>,
    Option<String>,
    Option<String>,
    Option<String>,
);

fn parse_wiki_summary(payload: &Value) -> Result<WikiSummary, DocumentError> {
    let obj = payload.as_object().ok_or(DocumentError::ResolutionFailed)?;
    let opt = |k: &str| match obj.get(k) {
        None | Some(Value::Null) => Ok(None),
        Some(Value::String(v)) => Ok(Some(v.clone())),
        Some(_) => Err(DocumentError::ResolutionFailed),
    };
    let page_url = http_url(
        obj.get("content_urls")
            .and_then(|v| v.get("desktop"))
            .and_then(|v| v.get("page")),
    );
    Ok((opt("type")?, opt("extract")?, opt("title")?, page_url))
}

fn parse_wiki_extract(payload: &Value) -> Result<Option<String>, DocumentError> {
    let Some(pages) = payload
        .get("query")
        .and_then(Value::as_object)
        .and_then(|q| q.get("pages"))
    else {
        return Ok(None);
    };
    for page in pages
        .as_object()
        .ok_or(DocumentError::ResolutionFailed)?
        .values()
    {
        match page
            .as_object()
            .ok_or(DocumentError::ResolutionFailed)?
            .get("extract")
        {
            None | Some(Value::Null) => {}
            Some(Value::String(s)) if !s.trim().is_empty() => return Ok(Some(s.clone())),
            Some(Value::String(_)) => {}
            Some(_) => return Err(DocumentError::ResolutionFailed),
        }
    }
    Ok(None)
}

fn commons_name_from_url(raw: &str) -> Option<String> {
    let url = Url::parse(raw).ok()?;
    (url.host_str()? == "commons.wikimedia.org")
        .then(|| url.path().strip_prefix("/wiki/"))
        .flatten()
        .and_then(commons_file_name)
}

fn commons_file_name(raw: &str) -> Option<String> {
    let mut name = raw.trim().replace('_', " ");
    if name.to_ascii_lowercase().starts_with("file:") {
        name = name[5..].trim().to_owned();
    }
    (!name.is_empty()).then_some(name)
}

fn encode_path(value: &str) -> String {
    value
        .bytes()
        .map(|b| {
            if b.is_ascii_alphanumeric() || b"-_.~".contains(&b) {
                (b as char).to_string()
            } else {
                format!("%{b:02X}")
            }
        })
        .collect()
}

fn strip_markup(text: &str) -> String {
    let mut out = String::new();
    let mut inside = false;
    for ch in text.chars() {
        match ch {
            '<' => inside = true,
            '>' => inside = false,
            _ if !inside => out.push(ch),
            _ => {}
        }
    }
    out.replace("&amp;", "&")
        .replace("&lt;", "<")
        .replace("&gt;", ">")
        .replace("&quot;", "\"")
        .replace("&#39;", "'")
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ")
}
