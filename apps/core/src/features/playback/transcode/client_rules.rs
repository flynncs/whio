use std::collections::HashMap;

use super::spec::{
    AudioCodec, Container, DEFAULT_AAC_BITRATE_KBPS, DEFAULT_MP3_BITRATE_KBPS,
    DEFAULT_OPUS_BITRATE_KBPS, Representation, SourceAudio, TranscodeSpec, source_container_is,
    source_is_aac, source_is_alac, source_is_flac, source_is_mp3, source_is_opus, source_is_vorbis,
};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ClientFormat {
    Raw,
    Aac,
    M4a,
    Mp3,
    Opus,
    Flac,
    Alac,
}

impl ClientFormat {
    pub fn suffix(self) -> Option<&'static str> {
        match self {
            Self::Raw => None,
            Self::Aac => Some("aac"),
            Self::M4a | Self::Alac => Some("m4a"),
            Self::Mp3 => Some("mp3"),
            Self::Opus => Some("ogg"),
            Self::Flac => Some("flac"),
        }
    }

    pub fn content_type(self) -> Option<&'static str> {
        match self {
            Self::Raw => None,
            Self::Aac => Some("audio/aac"),
            Self::M4a | Self::Alac => Some("audio/mp4"),
            Self::Mp3 => Some("audio/mpeg"),
            Self::Opus => Some("audio/ogg"),
            Self::Flac => Some("audio/flac"),
        }
    }
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct ClientFormats {
    rules: HashMap<String, ClientFormat>,
}

impl ClientFormats {
    pub fn parse(raw: &str) -> Option<Self> {
        let mut rules = HashMap::new();
        for entry in raw
            .split(',')
            .map(str::trim)
            .filter(|entry| !entry.is_empty())
        {
            let (name, format) = entry.split_once('=')?;
            let name = name.trim();
            let format = match format.trim().to_ascii_lowercase().as_str() {
                "raw" => ClientFormat::Raw,
                "aac" => ClientFormat::Aac,
                "m4a" => ClientFormat::M4a,
                "mp3" => ClientFormat::Mp3,
                "opus" => ClientFormat::Opus,
                "flac" => ClientFormat::Flac,
                "alac" => ClientFormat::Alac,
                _ => return None,
            };
            if name.is_empty() {
                return None;
            }
            rules.insert(name.to_ascii_lowercase(), format);
        }
        Some(Self { rules })
    }

    pub fn format_for(&self, client: &str) -> Option<ClientFormat> {
        self.rules.get(&client.trim().to_ascii_lowercase()).copied()
    }

    pub fn transcoded_format_for(&self, client: &str) -> Option<ClientFormat> {
        self.format_for(client)
            .filter(|format| *format != ClientFormat::Raw)
    }

    pub fn is_empty(&self) -> bool {
        self.rules.is_empty()
    }
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct StreamRequest {
    pub format: Option<String>,
    pub max_bitrate_kbps: Option<u32>,
    pub client: Option<String>,
    pub time_offset_seconds: Option<u32>,
    pub estimate_content_length: bool,
}

pub fn request_is_explicit_raw(request: &StreamRequest, formats: &ClientFormats) -> bool {
    if let Some(format) = request.format.as_deref() {
        return format.eq_ignore_ascii_case("raw");
    }
    request
        .client
        .as_deref()
        .and_then(|client| formats.format_for(client))
        == Some(ClientFormat::Raw)
}

impl Representation {
    pub fn resolve(request: &StreamRequest, formats: &ClientFormats, source: &SourceAudio) -> Self {
        let resolved = resolve_without_container_repair(request, formats, source);
        if matches!(resolved, Self::Original) && source.needs_mp4_container_repair() {
            Self::Transcoded(TranscodeSpec::mp4_copy())
        } else {
            resolved
        }
    }

    pub fn cannot_convert(request: &StreamRequest, formats: &ClientFormats) -> bool {
        if request_is_explicit_raw(request, formats) {
            return true;
        }
        if request
            .format
            .as_deref()
            .and_then(parse_requested_format)
            .is_some()
        {
            return false;
        }
        if request.max_bitrate_kbps.is_some_and(|kbps| kbps > 0) {
            return false;
        }
        request
            .client
            .as_deref()
            .and_then(|client| formats.transcoded_format_for(client))
            .is_none()
    }
}

fn resolve_without_container_repair(
    request: &StreamRequest,
    formats: &ClientFormats,
    source: &SourceAudio,
) -> Representation {
    if request
        .format
        .as_deref()
        .is_some_and(|format| format.eq_ignore_ascii_case("raw"))
    {
        return Representation::Original;
    }

    let max_bitrate = request.max_bitrate_kbps.filter(|kbps| *kbps > 0);

    if let Some(format) = request.format.as_deref().and_then(parse_requested_format) {
        return resolve_explicit_format(format, max_bitrate, source);
    }

    let client_format = request
        .client
        .as_deref()
        .and_then(|client| formats.format_for(client));

    if over_bitrate(max_bitrate, source) {
        return encode_over_bitrate(client_format, max_bitrate);
    }

    match client_format {
        Some(ClientFormat::Raw) | None => Representation::Original,
        Some(ClientFormat::Aac) => {
            if source_is_aac(source) && source_container_is(source, &["adts", "aac"]) {
                Representation::Original
            } else if source_is_aac(source) {
                Representation::Transcoded(TranscodeSpec::aac_copy())
            } else {
                Representation::Transcoded(TranscodeSpec::aac_encode(DEFAULT_AAC_BITRATE_KBPS))
            }
        }
        Some(ClientFormat::M4a) => {
            if source_container_is(source, &["mp4", "m4a"])
                && (source_is_aac(source) || source_is_alac(source))
            {
                Representation::Original
            } else if source_is_aac(source) {
                Representation::Transcoded(TranscodeSpec::mp4_copy())
            } else {
                Representation::Transcoded(TranscodeSpec::new(
                    Container::Mp4,
                    AudioCodec::Aac,
                    Some(DEFAULT_AAC_BITRATE_KBPS),
                ))
            }
        }
        Some(ClientFormat::Mp3) => {
            if source_is_mp3(source) {
                Representation::Original
            } else {
                Representation::Transcoded(TranscodeSpec::new(
                    Container::Mp3,
                    AudioCodec::Mp3,
                    Some(DEFAULT_MP3_BITRATE_KBPS),
                ))
            }
        }
        Some(ClientFormat::Opus) => {
            if source_is_opus(source) && source_container_is(source, &["ogg", "opus"]) {
                Representation::Original
            } else if source_is_opus(source) {
                Representation::Transcoded(TranscodeSpec::new(
                    Container::Ogg,
                    AudioCodec::Copy,
                    None,
                ))
            } else {
                Representation::Transcoded(TranscodeSpec::new(
                    Container::Ogg,
                    AudioCodec::Opus,
                    Some(DEFAULT_OPUS_BITRATE_KBPS),
                ))
            }
        }
        Some(ClientFormat::Alac) => {
            if source_container_is(source, &["mp4", "m4a"])
                && (source_is_alac(source) || source_is_aac(source))
            {
                Representation::Original
            } else if source.lossless {
                Representation::Transcoded(TranscodeSpec::new(
                    Container::Mp4,
                    AudioCodec::Alac,
                    None,
                ))
            } else if source_is_mp3(source) {
                Representation::Original
            } else {
                Representation::Transcoded(TranscodeSpec::new(
                    Container::Mp4,
                    AudioCodec::Aac,
                    Some(DEFAULT_AAC_BITRATE_KBPS),
                ))
            }
        }
        Some(ClientFormat::Flac) => {
            if source_is_flac(source) {
                Representation::Original
            } else if source.lossless {
                Representation::Transcoded(TranscodeSpec::new(
                    Container::Flac,
                    AudioCodec::Flac,
                    None,
                ))
            } else {
                Representation::Original
            }
        }
    }
}

#[derive(Clone, Copy)]
enum RequestedFormat {
    AdtsAac,
    Mp4Aac,
    Mp4Alac,
    Mp3,
    OggOpus,
    OggVorbis,
    Flac,
}

fn parse_requested_format(raw: &str) -> Option<RequestedFormat> {
    match raw.trim().to_ascii_lowercase().as_str() {
        "aac" | "adts" => Some(RequestedFormat::AdtsAac),
        "m4a" | "mp4" => Some(RequestedFormat::Mp4Aac),
        "alac" => Some(RequestedFormat::Mp4Alac),
        "mp3" => Some(RequestedFormat::Mp3),
        "opus" | "ogg" => Some(RequestedFormat::OggOpus),
        "vorbis" => Some(RequestedFormat::OggVorbis),
        "flac" => Some(RequestedFormat::Flac),
        _ => None,
    }
}

fn resolve_explicit_format(
    format: RequestedFormat,
    max_bitrate: Option<u32>,
    source: &SourceAudio,
) -> Representation {
    match format {
        RequestedFormat::AdtsAac => resolve_lossy_or_copy(
            Container::Adts,
            AudioCodec::Aac,
            source_is_aac(source),
            source_container_is(source, &["adts", "aac"]),
            max_bitrate,
            source,
        ),
        RequestedFormat::Mp4Aac => resolve_lossy_or_copy(
            Container::Mp4,
            AudioCodec::Aac,
            source_is_aac(source),
            source_container_is(source, &["mp4", "m4a"]),
            max_bitrate,
            source,
        ),
        RequestedFormat::Mp3 => {
            if source_is_mp3(source) && !over_bitrate(max_bitrate, source) {
                Representation::Original
            } else {
                Representation::Transcoded(TranscodeSpec::new(
                    Container::Mp3,
                    AudioCodec::Mp3,
                    AudioCodec::Mp3.clamp_bitrate(max_bitrate),
                ))
            }
        }
        RequestedFormat::OggOpus => resolve_lossy_or_copy(
            Container::Ogg,
            AudioCodec::Opus,
            source_is_opus(source),
            source_container_is(source, &["ogg", "opus"]),
            max_bitrate,
            source,
        ),
        RequestedFormat::OggVorbis => resolve_lossy_or_copy(
            Container::Ogg,
            AudioCodec::Vorbis,
            source_is_vorbis(source),
            source_container_is(source, &["ogg"]),
            max_bitrate,
            source,
        ),
        RequestedFormat::Mp4Alac => {
            if source_is_alac(source) && source_container_is(source, &["mp4", "m4a"]) {
                Representation::Original
            } else if source_is_alac(source) {
                Representation::Transcoded(TranscodeSpec::new(
                    Container::Mp4,
                    AudioCodec::Copy,
                    None,
                ))
            } else {
                Representation::Transcoded(TranscodeSpec::new(
                    Container::Mp4,
                    AudioCodec::Alac,
                    None,
                ))
            }
        }
        RequestedFormat::Flac => {
            if source_is_flac(source) {
                Representation::Original
            } else {
                Representation::Transcoded(TranscodeSpec::new(
                    Container::Flac,
                    AudioCodec::Flac,
                    None,
                ))
            }
        }
    }
}

fn resolve_lossy_or_copy(
    container: Container,
    codec: AudioCodec,
    codec_matches: bool,
    container_matches: bool,
    max_bitrate: Option<u32>,
    source: &SourceAudio,
) -> Representation {
    if codec_matches && !exceeds_max_bitrate(max_bitrate, source) {
        if container_matches {
            Representation::Original
        } else {
            Representation::Transcoded(TranscodeSpec::new(container, AudioCodec::Copy, None))
        }
    } else {
        Representation::Transcoded(TranscodeSpec::new(
            container,
            codec,
            codec.clamp_bitrate(max_bitrate),
        ))
    }
}

fn encode_over_bitrate(
    client_format: Option<ClientFormat>,
    max_bitrate: Option<u32>,
) -> Representation {
    let (container, codec) = match client_format {
        Some(ClientFormat::M4a) => (Container::Mp4, AudioCodec::Aac),
        Some(ClientFormat::Mp3) => (Container::Mp3, AudioCodec::Mp3),
        Some(ClientFormat::Opus) => (Container::Ogg, AudioCodec::Opus),
        _ => (Container::Adts, AudioCodec::Aac),
    };
    Representation::Transcoded(TranscodeSpec::new(
        container,
        codec,
        codec.clamp_bitrate(max_bitrate),
    ))
}

fn over_bitrate(max_bitrate: Option<u32>, source: &SourceAudio) -> bool {
    max_bitrate.is_some_and(|max| {
        source.lossless
            || source
                .bitrate_kbps
                .is_none_or(|source_bitrate| source_bitrate > f64::from(max))
    })
}

fn exceeds_max_bitrate(max_bitrate: Option<u32>, source: &SourceAudio) -> bool {
    max_bitrate.is_some_and(|max| {
        source
            .bitrate_kbps
            .is_some_and(|source_bitrate| source_bitrate > f64::from(max))
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn stream_request(
        format: Option<&str>,
        max_bitrate: Option<u32>,
        client: Option<&str>,
    ) -> StreamRequest {
        StreamRequest {
            format: format.map(str::to_owned),
            max_bitrate_kbps: max_bitrate,
            client: client.map(str::to_owned),
            ..StreamRequest::default()
        }
    }

    fn aac_source(bitrate: Option<f64>) -> SourceAudio {
        SourceAudio {
            container: Some("mp4".to_owned()),
            codec: Some("mp4a.40.2".to_owned()),
            bitrate_kbps: bitrate,
            lossless: false,
            ..SourceAudio::default()
        }
    }

    fn flac_source() -> SourceAudio {
        SourceAudio {
            container: Some("flac".to_owned()),
            codec: Some("flac".to_owned()),
            bitrate_kbps: Some(900.0),
            sample_rate_hz: Some(44_100),
            bit_depth: Some(16),
            channels: Some(2),
            lossless: true,
            ..SourceAudio::default()
        }
    }

    fn mp3_source(bitrate: Option<f64>) -> SourceAudio {
        SourceAudio {
            container: Some("mp3".to_owned()),
            codec: Some("mp3".to_owned()),
            bitrate_kbps: bitrate,
            lossless: false,
            ..SourceAudio::default()
        }
    }

    fn opus_webm_source(bitrate: Option<f64>) -> SourceAudio {
        SourceAudio {
            container: Some("webm".to_owned()),
            codec: Some("opus".to_owned()),
            bitrate_kbps: bitrate,
            lossless: false,
            ..SourceAudio::default()
        }
    }

    fn empty_rules() -> ClientFormats {
        ClientFormats::default()
    }

    fn rules(raw: &str) -> ClientFormats {
        ClientFormats::parse(raw).unwrap()
    }

    #[test]
    fn raw_format_always_keeps_the_original() {
        let request = stream_request(Some("raw"), Some(64), Some("Arpeggi"));
        let formats = rules("Arpeggi=aac");
        assert_eq!(
            Representation::resolve(&request, &formats, &flac_source()),
            Representation::Original
        );
    }

    #[test]
    fn requested_aac_encodes_or_copies() {
        let request = stream_request(Some("aac"), None, None);
        assert_eq!(
            Representation::resolve(&request, &empty_rules(), &flac_source()),
            Representation::Transcoded(TranscodeSpec::aac_encode(256))
        );
        assert_eq!(
            Representation::resolve(&request, &empty_rules(), &aac_source(Some(192.0))),
            Representation::Transcoded(TranscodeSpec::aac_copy())
        );

        let m4a = stream_request(Some("M4A"), None, None);
        assert_eq!(
            Representation::resolve(&m4a, &empty_rules(), &flac_source()),
            Representation::Transcoded(TranscodeSpec::new(
                Container::Mp4,
                AudioCodec::Aac,
                Some(256),
            ))
        );
        assert_eq!(
            Representation::resolve(&m4a, &empty_rules(), &aac_source(Some(192.0))),
            Representation::Original
        );
    }

    #[test]
    fn requested_other_formats_select_matching_containers_and_codecs() {
        let flac = flac_source();
        assert_eq!(
            Representation::resolve(
                &stream_request(Some("mp3"), None, None),
                &empty_rules(),
                &flac
            ),
            Representation::Transcoded(TranscodeSpec::new(
                Container::Mp3,
                AudioCodec::Mp3,
                Some(320),
            ))
        );
        assert_eq!(
            Representation::resolve(
                &stream_request(Some("opus"), None, None),
                &empty_rules(),
                &flac,
            ),
            Representation::Transcoded(TranscodeSpec::new(
                Container::Ogg,
                AudioCodec::Opus,
                Some(160),
            ))
        );
        assert_eq!(
            Representation::resolve(
                &stream_request(Some("opus"), None, None),
                &empty_rules(),
                &opus_webm_source(Some(128.0)),
            ),
            Representation::Transcoded(TranscodeSpec::new(Container::Ogg, AudioCodec::Copy, None))
        );
        assert_eq!(
            Representation::resolve(
                &stream_request(Some("vorbis"), None, None),
                &empty_rules(),
                &flac,
            ),
            Representation::Transcoded(TranscodeSpec::new(
                Container::Ogg,
                AudioCodec::Vorbis,
                Some(192),
            ))
        );
        assert_eq!(
            Representation::resolve(
                &stream_request(Some("flac"), None, None),
                &empty_rules(),
                &flac,
            ),
            Representation::Original
        );
        assert_eq!(
            Representation::resolve(
                &stream_request(Some("alac"), None, None),
                &empty_rules(),
                &flac,
            ),
            Representation::Transcoded(TranscodeSpec::new(Container::Mp4, AudioCodec::Alac, None,))
        );
    }

    #[test]
    fn a_max_bitrate_below_the_source_converts() {
        let request = stream_request(None, Some(128), None);
        assert_eq!(
            Representation::resolve(&request, &empty_rules(), &aac_source(Some(320.0))),
            Representation::Transcoded(TranscodeSpec::aac_encode(128))
        );
        assert_eq!(
            Representation::resolve(&request, &empty_rules(), &flac_source()),
            Representation::Transcoded(TranscodeSpec::aac_encode(128))
        );
        assert_eq!(
            Representation::resolve(&request, &empty_rules(), &SourceAudio::default()),
            Representation::Transcoded(TranscodeSpec::aac_encode(128))
        );
    }

    #[test]
    fn a_max_bitrate_above_the_source_keeps_the_original() {
        let request = stream_request(None, Some(320), None);
        assert_eq!(
            Representation::resolve(&request, &empty_rules(), &aac_source(Some(192.0))),
            Representation::Original
        );
    }

    #[test]
    fn a_fractional_source_bitrate_above_the_limit_still_converts() {
        let source = SourceAudio {
            container: Some("mp4".to_owned()),
            codec: Some("mp4a.40.2".to_owned()),
            bitrate_kbps: Some(128.4),
            lossless: false,
            ..SourceAudio::default()
        };

        assert_eq!(
            Representation::resolve(
                &stream_request(None, Some(128), None),
                &empty_rules(),
                &source
            ),
            Representation::Transcoded(TranscodeSpec::aac_encode(128))
        );
        assert_eq!(
            Representation::resolve(
                &stream_request(Some("aac"), Some(128), None),
                &empty_rules(),
                &source
            ),
            Representation::Transcoded(TranscodeSpec::aac_encode(128))
        );
    }

    #[test]
    fn the_encode_bitrate_is_capped_and_floored() {
        let request = stream_request(None, Some(512), None);
        assert_eq!(
            Representation::resolve(&request, &empty_rules(), &flac_source()),
            Representation::Transcoded(TranscodeSpec::aac_encode(320))
        );

        let low = stream_request(None, Some(16), None);
        assert_eq!(
            Representation::resolve(&low, &empty_rules(), &flac_source()),
            Representation::Transcoded(TranscodeSpec::aac_encode(32))
        );
    }

    #[test]
    fn an_aac_source_below_the_max_bitrate_is_copied_to_adts() {
        let request = stream_request(Some("aac"), Some(256), None);
        assert_eq!(
            Representation::resolve(&request, &empty_rules(), &aac_source(Some(128.0))),
            Representation::Transcoded(TranscodeSpec::aac_copy())
        );
    }

    #[test]
    fn the_client_rule_converts_only_after_the_request_does_not_decide() {
        let formats = rules("Arpeggi=aac,Feishin=raw");
        assert_eq!(
            Representation::resolve(
                &stream_request(None, None, Some("Arpeggi")),
                &formats,
                &flac_source()
            ),
            Representation::Transcoded(TranscodeSpec::aac_encode(256))
        );
        assert_eq!(
            Representation::resolve(
                &stream_request(None, None, Some("arpeggi")),
                &formats,
                &aac_source(Some(128.0))
            ),
            Representation::Transcoded(TranscodeSpec::aac_copy())
        );
        let adts_source = SourceAudio {
            container: Some("adts".to_owned()),
            codec: Some("aac".to_owned()),
            bitrate_kbps: Some(128.0),
            lossless: false,
            ..SourceAudio::default()
        };
        assert_eq!(
            Representation::resolve(
                &stream_request(None, None, Some("arpeggi")),
                &formats,
                &adts_source
            ),
            Representation::Original
        );
        assert_eq!(
            Representation::resolve(
                &stream_request(None, None, Some("Feishin")),
                &formats,
                &flac_source()
            ),
            Representation::Original
        );
        assert_eq!(
            Representation::resolve(
                &stream_request(Some("raw"), None, Some("Arpeggi")),
                &formats,
                &flac_source()
            ),
            Representation::Original
        );
        assert_eq!(
            Representation::resolve(
                &stream_request(None, None, Some("Sonixd")),
                &formats,
                &flac_source()
            ),
            Representation::Original
        );
    }

    #[test]
    fn lossless_alac_client_rule_transcodes_lossless_without_inflating_lossy() {
        let formats = rules("Arpeggi=alac");
        assert_eq!(
            Representation::resolve(
                &stream_request(None, None, Some("Arpeggi")),
                &formats,
                &flac_source()
            ),
            Representation::Transcoded(TranscodeSpec::new(Container::Mp4, AudioCodec::Alac, None,))
        );
        assert_eq!(
            Representation::resolve(
                &stream_request(None, None, Some("Arpeggi")),
                &formats,
                &mp3_source(Some(320.0))
            ),
            Representation::Original
        );
        assert_eq!(
            Representation::resolve(
                &stream_request(None, None, Some("Arpeggi")),
                &formats,
                &opus_webm_source(Some(128.0))
            ),
            Representation::Transcoded(TranscodeSpec::new(
                Container::Mp4,
                AudioCodec::Aac,
                Some(256),
            ))
        );
    }

    #[test]
    fn an_unknown_format_falls_through_the_rules() {
        let formats = rules("Arpeggi=aac");
        assert_eq!(
            Representation::resolve(
                &stream_request(Some("wma"), None, None),
                &formats,
                &flac_source()
            ),
            Representation::Original
        );
        assert_eq!(
            Representation::resolve(
                &stream_request(Some("wma"), Some(64), None),
                &formats,
                &flac_source()
            ),
            Representation::Transcoded(TranscodeSpec::aac_encode(64))
        );
        assert_eq!(
            Representation::resolve(
                &stream_request(Some("wma"), None, Some("Arpeggi")),
                &formats,
                &flac_source()
            ),
            Representation::Transcoded(TranscodeSpec::aac_encode(256))
        );
    }

    #[test]
    fn client_formats_parse_case_insensitively_and_reject_invalid_entries() {
        let formats = rules(
            "Arpeggi=aac, Feishin=raw, NaviBeat=m4a, Web=opus, HiFi=alac, Studio=flac, Legacy=mp3",
        );
        assert_eq!(formats.format_for("Arpeggi"), Some(ClientFormat::Aac));
        assert_eq!(formats.format_for("arpeggi"), Some(ClientFormat::Aac));
        assert_eq!(formats.format_for("Feishin"), Some(ClientFormat::Raw));
        assert_eq!(formats.format_for("navibeat"), Some(ClientFormat::M4a));
        assert_eq!(formats.format_for("web"), Some(ClientFormat::Opus));
        assert_eq!(formats.format_for("hifi"), Some(ClientFormat::Alac));
        assert_eq!(formats.format_for("studio"), Some(ClientFormat::Flac));
        assert_eq!(formats.format_for("legacy"), Some(ClientFormat::Mp3));

        assert!(ClientFormats::parse("").unwrap().is_empty());
        for raw in ["Arpeggi", "Arpeggi=wma", "=aac", "Arpeggi=aac=raw"] {
            assert!(ClientFormats::parse(raw).is_none(), "accepted {raw}");
        }
    }

    #[test]
    fn fragmented_mp4_aac_remuxes_to_faststart_mp4_for_clients_and_raw_while_aac_clients_get_adts()
    {
        let dash_aac = SourceAudio {
            fragmented_mp4: true,
            ..aac_source(Some(129.0))
        };
        let formats = rules("Arpeggi=aac, Feishin=raw, NaviBeatM4a=m4a, HiFi=alac, Studio=flac");

        assert_eq!(
            Representation::resolve(
                &stream_request(None, None, Some("NaviBeat")),
                &formats,
                &dash_aac
            ),
            Representation::Transcoded(TranscodeSpec::mp4_copy())
        );
        assert_eq!(
            Representation::resolve(
                &stream_request(None, None, Some("NaviBeat")),
                &formats,
                &flac_source()
            ),
            Representation::Original
        );
        assert_eq!(
            Representation::resolve(
                &stream_request(None, None, Some("NaviBeat")),
                &formats,
                &aac_source(Some(192.0)),
            ),
            Representation::Original
        );
        assert_eq!(
            Representation::resolve(
                &stream_request(Some("raw"), None, Some("NaviBeat")),
                &formats,
                &dash_aac
            ),
            Representation::Transcoded(TranscodeSpec::mp4_copy())
        );
        assert_eq!(
            Representation::resolve(
                &stream_request(Some("m4a"), None, Some("NaviBeat")),
                &formats,
                &dash_aac
            ),
            Representation::Transcoded(TranscodeSpec::mp4_copy())
        );
        assert_eq!(
            Representation::resolve(
                &stream_request(None, None, Some("Feishin")),
                &formats,
                &dash_aac
            ),
            Representation::Transcoded(TranscodeSpec::mp4_copy())
        );
        assert_eq!(
            Representation::resolve(
                &stream_request(None, None, Some("NaviBeatM4a")),
                &formats,
                &dash_aac
            ),
            Representation::Transcoded(TranscodeSpec::mp4_copy())
        );
        assert_eq!(
            Representation::resolve(
                &stream_request(None, None, Some("HiFi")),
                &formats,
                &dash_aac
            ),
            Representation::Transcoded(TranscodeSpec::mp4_copy())
        );
        assert_eq!(
            Representation::resolve(
                &stream_request(None, None, Some("Studio")),
                &formats,
                &dash_aac
            ),
            Representation::Transcoded(TranscodeSpec::mp4_copy())
        );
        assert_eq!(
            Representation::resolve(
                &stream_request(None, None, Some("Arpeggi")),
                &formats,
                &dash_aac
            ),
            Representation::Transcoded(TranscodeSpec::aac_copy())
        );
        assert_eq!(
            Representation::resolve(
                &stream_request(Some("raw"), None, Some("Arpeggi")),
                &formats,
                &aac_source(Some(192.0)),
            ),
            Representation::Original
        );
    }
}
