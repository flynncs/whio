pub mod artist;
pub mod client;

use async_trait::async_trait;

use crate::library::domain::SourceIdentity;
use crate::metadata::{
    capabilities::CapabilityError,
    domain::FieldId,
    providers::DocumentProvider,
    refresh::{DocumentError, DocumentOutcome},
    service::MetadataProfile,
};

pub mod config {
    use crate::platform::{
        config::{ConfigError, Vars, invalid},
        http::USER_AGENT,
    };

    #[derive(Debug, Clone)]
    pub struct Config {
        pub user_agent: String,
        pub wikimedia_user_agent: String,
    }

    pub(crate) fn from_vars(vars: &Vars) -> Result<Option<Config>, ConfigError> {
        let enabled = match vars.get("WHIO_MUSICBRAINZ_ENABLED") {
            Some(raw) => raw
                .parse()
                .map_err(|_| invalid("WHIO_MUSICBRAINZ_ENABLED", raw, "must be true or false"))?,
            None => true,
        };
        if !enabled {
            return Ok(None);
        }
        let trim = |k: &str| vars.get(k).map(|v| v.trim()).filter(|v| !v.is_empty());
        let user_agent = trim("WHIO_MUSICBRAINZ_USER_AGENT")
            .unwrap_or(USER_AGENT)
            .to_owned();
        let wikimedia_user_agent = trim("WHIO_WIKIMEDIA_USER_AGENT")
            .unwrap_or(&user_agent)
            .to_owned();
        Ok(Some(Config {
            user_agent,
            wikimedia_user_agent,
        }))
    }
}

#[async_trait]
impl DocumentProvider for artist::MusicBrainzDocuments {
    fn provider_id(&self) -> &str {
        self.provider_id()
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
        artist::MusicBrainzDocuments::fetch(self, source, language, fields).await
    }
}
