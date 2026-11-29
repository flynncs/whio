use crate::facades::SourceTags;
use crate::features::playback::{ClientFormat, ClientFormats};

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub(crate) struct PayloadContext {
    tags: SourceTags,
    client_format: Option<ClientFormat>,
}

impl PayloadContext {
    pub(crate) fn new(tags: SourceTags, client: Option<&str>, formats: &ClientFormats) -> Self {
        Self {
            tags,
            client_format: client.and_then(|client| formats.transcoded_format_for(client)),
        }
    }

    pub(crate) fn tags(self) -> SourceTags {
        self.tags
    }

    pub(crate) fn transcoded_suffix(self) -> Option<&'static str> {
        self.client_format.and_then(ClientFormat::suffix)
    }

    pub(crate) fn transcoded_content_type(self) -> Option<&'static str> {
        self.client_format.and_then(ClientFormat::content_type)
    }
}

impl From<SourceTags> for PayloadContext {
    fn from(tags: SourceTags) -> Self {
        Self {
            tags,
            client_format: None,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_client_format_rule_sets_the_transcoded_fields() {
        let formats = ClientFormats::parse(
            "Arpeggi=aac,NaviBeat=m4a,Web=opus,Legacy=mp3,HiFi=alac,Studio=flac,Feishin=raw",
        )
        .unwrap();

        let arpeggi = PayloadContext::new(SourceTags::Off, Some("arpeggi"), &formats);
        assert_eq!(arpeggi.transcoded_suffix(), Some("aac"));
        assert_eq!(arpeggi.transcoded_content_type(), Some("audio/aac"));

        let navibeat = PayloadContext::new(SourceTags::Off, Some("NaviBeat"), &formats);
        assert_eq!(navibeat.transcoded_suffix(), Some("m4a"));
        assert_eq!(navibeat.transcoded_content_type(), Some("audio/mp4"));

        let web = PayloadContext::new(SourceTags::Off, Some("Web"), &formats);
        assert_eq!(web.transcoded_suffix(), Some("ogg"));
        assert_eq!(web.transcoded_content_type(), Some("audio/ogg"));

        let legacy = PayloadContext::new(SourceTags::Off, Some("Legacy"), &formats);
        assert_eq!(legacy.transcoded_suffix(), Some("mp3"));
        assert_eq!(legacy.transcoded_content_type(), Some("audio/mpeg"));

        let hifi = PayloadContext::new(SourceTags::Off, Some("HiFi"), &formats);
        assert_eq!(hifi.transcoded_suffix(), Some("m4a"));
        assert_eq!(hifi.transcoded_content_type(), Some("audio/mp4"));

        let studio = PayloadContext::new(SourceTags::Off, Some("Studio"), &formats);
        assert_eq!(studio.transcoded_suffix(), Some("flac"));
        assert_eq!(studio.transcoded_content_type(), Some("audio/flac"));

        let feishin = PayloadContext::new(SourceTags::Off, Some("Feishin"), &formats);
        assert_eq!(feishin.transcoded_suffix(), None);
        assert_eq!(feishin.transcoded_content_type(), None);

        let unknown = PayloadContext::from(SourceTags::ArtistPrefix);
        assert_eq!(unknown.transcoded_suffix(), None);
        assert_eq!(unknown.tags(), SourceTags::ArtistPrefix);
    }
}
