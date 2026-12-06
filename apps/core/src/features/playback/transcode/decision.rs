use super::spec::{
    AudioCodec, Container, DeliveryProtocol, MAX_ENCODE_BITRATE_KBPS, SourceAudio, TranscodeSpec,
    is_aac_codec, source_is_aac, source_is_alac, source_is_flac, source_is_mp3, source_is_opus,
    source_is_vorbis,
};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LimitationName {
    AudioChannels,
    AudioBitrate,
    AudioProfile,
    AudioSamplerate,
    AudioBitdepth,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LimitationComparison {
    Equals,
    NotEquals,
    LessThanEqual,
    GreaterThanEqual,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CodecLimitation {
    pub name: LimitationName,
    pub comparison: LimitationComparison,
    pub values: Vec<String>,
    pub required: bool,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CodecProfileRule {
    pub name: String,
    pub limitations: Vec<CodecLimitation>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DirectPlayProfileRule {
    pub containers: Vec<String>,
    pub audio_codecs: Vec<String>,
    pub protocols: Vec<DeliveryProtocol>,
    pub max_audio_channels: Option<u8>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TranscodingProfileRule {
    pub container: String,
    pub audio_codec: String,
    pub protocol: DeliveryProtocol,
    pub max_audio_channels: Option<u8>,
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct ClientCapabilities {
    pub max_audio_bitrate_kbps: Option<u32>,
    pub max_transcoding_audio_bitrate_kbps: Option<u32>,
    pub direct_play_profiles: Vec<DirectPlayProfileRule>,
    pub transcoding_profiles: Vec<TranscodingProfileRule>,
    pub codec_profiles: Vec<CodecProfileRule>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct StreamInfo {
    pub protocol: DeliveryProtocol,
    pub container: String,
    pub codec: String,
    pub audio_channels: Option<u8>,
    pub audio_bitrate_kbps: Option<u32>,
    pub audio_samplerate_hz: Option<u32>,
    pub audio_bitdepth: Option<u8>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DecisionOutcome {
    pub can_direct_play: bool,
    pub can_transcode: bool,
    pub transcode_reasons: Vec<&'static str>,
    pub error_reason: Option<&'static str>,
    pub source_stream: StreamInfo,
    pub transcode_stream: Option<StreamInfo>,
    pub target: Option<(TranscodeSpec, DeliveryProtocol)>,
}

pub fn evaluate_decision(
    client: &ClientCapabilities,
    source: &SourceAudio,
    can_transcode: bool,
    supports_hls: bool,
) -> DecisionOutcome {
    let source_stream = build_source_stream(source);
    let mut reasons = Vec::new();

    let profile_ok = evaluate_direct_play_profiles(client, source, &mut reasons);
    let bitrate_ok = evaluate_max_bitrate(client.max_audio_bitrate_kbps, source, &mut reasons);
    let codec_profile_ok = source
        .codec
        .as_deref()
        .is_none_or(|codec| evaluate_codec_profiles(client, codec, source, &mut reasons));

    if profile_ok && bitrate_ok && codec_profile_ok {
        return DecisionOutcome {
            can_direct_play: true,
            can_transcode,
            transcode_reasons: Vec::new(),
            error_reason: None,
            source_stream,
            transcode_stream: None,
            target: None,
        };
    }

    if !can_transcode {
        return DecisionOutcome {
            can_direct_play: false,
            can_transcode: false,
            transcode_reasons: reasons,
            error_reason: Some("Transcoding is not available"),
            source_stream,
            transcode_stream: None,
            target: None,
        };
    }

    let Some(candidate) = select_transcode_profile(client, source, supports_hls) else {
        return DecisionOutcome {
            can_direct_play: false,
            can_transcode: false,
            transcode_reasons: reasons,
            error_reason: Some("No compatible transcoding profile"),
            source_stream,
            transcode_stream: None,
            target: None,
        };
    };

    let spec = build_transcode_spec(client, source, candidate);
    let transcode_stream = build_transcode_stream(source, spec, candidate.protocol);

    DecisionOutcome {
        can_direct_play: false,
        can_transcode: true,
        transcode_reasons: reasons,
        error_reason: None,
        source_stream,
        transcode_stream: Some(transcode_stream),
        target: Some((spec, candidate.protocol)),
    }
}

fn build_source_stream(source: &SourceAudio) -> StreamInfo {
    let container = source
        .container
        .as_deref()
        .map(normalize_token)
        .unwrap_or_else(|| "unknown".to_owned());
    let codec = source
        .codec
        .as_deref()
        .map(canonical_codec)
        .unwrap_or_else(|| "unknown".to_owned());
    StreamInfo {
        protocol: DeliveryProtocol::Http,
        container,
        codec,
        audio_channels: source.channels,
        audio_bitrate_kbps: source.bitrate_kbps.map(|kbps| kbps.round() as u32),
        audio_samplerate_hz: source.sample_rate_hz,
        audio_bitdepth: source.bit_depth,
    }
}

fn build_transcode_stream(
    source: &SourceAudio,
    spec: TranscodeSpec,
    protocol: DeliveryProtocol,
) -> StreamInfo {
    let codec = match spec.codec {
        AudioCodec::Copy => source
            .codec
            .as_deref()
            .map(canonical_codec)
            .unwrap_or_else(|| "copy".to_owned()),
        other => other.as_str().to_owned(),
    };
    let bitrate = spec
        .bitrate_kbps
        .or_else(|| source.bitrate_kbps.map(|kbps| kbps.round() as u32));
    StreamInfo {
        protocol,
        container: spec.container.as_str().to_owned(),
        codec,
        audio_channels: spec.max_channels.or(source.channels),
        audio_bitrate_kbps: bitrate,
        audio_samplerate_hz: spec.sample_rate_hz.or(source.sample_rate_hz),
        audio_bitdepth: if spec.codec.is_lossless() || spec.codec == AudioCodec::Copy {
            source.bit_depth
        } else {
            None
        },
    }
}

fn evaluate_direct_play_profiles(
    client: &ClientCapabilities,
    source: &SourceAudio,
    reasons: &mut Vec<&'static str>,
) -> bool {
    if source.fragmented_mp4 {
        push_reason(reasons, "ContainerNotSupported");
        return false;
    }

    if client.direct_play_profiles.is_empty() {
        push_reason(reasons, "ContainerNotSupported");
        push_reason(reasons, "AudioCodecNotSupported");
        return false;
    }

    let mut container_matched = false;
    let mut codec_matched = false;
    let mut channel_rejected = false;

    for profile in &client.direct_play_profiles {
        let protocol_ok =
            profile.protocols.is_empty() || profile.protocols.contains(&DeliveryProtocol::Http);
        if !protocol_ok {
            continue;
        }
        let c_ok = profile.containers.is_empty()
            || source
                .container
                .as_deref()
                .is_some_and(|src| profile.containers.iter().any(|p| container_matches(p, src)));
        let a_ok = profile.audio_codecs.is_empty()
            || source
                .codec
                .as_deref()
                .is_some_and(|src| profile.audio_codecs.iter().any(|p| codec_matches(p, src)));

        container_matched |= c_ok;
        if c_ok {
            codec_matched |= a_ok;
        }

        if c_ok && a_ok {
            let channels_ok = match (profile.max_audio_channels, source.channels) {
                (Some(max), Some(actual)) if max > 0 => actual <= max,
                _ => true,
            };
            if channels_ok {
                return true;
            }
            channel_rejected = true;
        }
    }

    if !container_matched {
        push_reason(reasons, "ContainerNotSupported");
    }
    if !codec_matched {
        push_reason(reasons, "AudioCodecNotSupported");
    }
    if channel_rejected {
        push_reason(reasons, "AudioChannelsNotSupported");
    }
    false
}

fn evaluate_max_bitrate(
    max_bitrate_kbps: Option<u32>,
    source: &SourceAudio,
    reasons: &mut Vec<&'static str>,
) -> bool {
    let Some(max) = max_bitrate_kbps.filter(|kbps| *kbps > 0) else {
        return true;
    };
    let exceeds = source.lossless && source.bitrate_kbps.is_none()
        || source
            .bitrate_kbps
            .is_some_and(|actual| actual > f64::from(max));
    if exceeds {
        push_reason(reasons, "AudioBitrateNotSupported");
        return false;
    }
    true
}

fn evaluate_codec_profiles(
    client: &ClientCapabilities,
    target_codec: &str,
    source: &SourceAudio,
    reasons: &mut Vec<&'static str>,
) -> bool {
    let mut all_ok = true;
    for profile in &client.codec_profiles {
        if !codec_matches(&profile.name, target_codec) {
            continue;
        }
        for limitation in &profile.limitations {
            if !limitation.required {
                continue;
            }
            let satisfied = match limitation.name {
                LimitationName::AudioChannels => {
                    check_numeric_limitation(limitation, source.channels.map(u64::from), |value| {
                        value
                    })
                }
                LimitationName::AudioBitrate => check_numeric_limitation(
                    limitation,
                    source
                        .bitrate_kbps
                        .map(|kbps| (kbps * 1000.0).round() as u64),
                    normalize_bitrate_limit_to_bps,
                ),
                LimitationName::AudioSamplerate => check_numeric_limitation(
                    limitation,
                    source.sample_rate_hz.map(u64::from),
                    |value| value,
                ),
                LimitationName::AudioBitdepth => {
                    check_numeric_limitation(limitation, source.bit_depth.map(u64::from), |value| {
                        value
                    })
                }
                LimitationName::AudioProfile => true,
            };
            if !satisfied {
                all_ok = false;
                let reason = match limitation.name {
                    LimitationName::AudioChannels => "AudioChannelsNotSupported",
                    LimitationName::AudioBitrate => "AudioBitrateNotSupported",
                    LimitationName::AudioSamplerate => "AudioSamplerateNotSupported",
                    LimitationName::AudioBitdepth => "AudioBitdepthNotSupported",
                    LimitationName::AudioProfile => "AudioProfileNotSupported",
                };
                push_reason(reasons, reason);
            }
        }
    }
    all_ok
}

fn check_numeric_limitation(
    limitation: &CodecLimitation,
    actual: Option<u64>,
    scale_limit: impl Fn(u64) -> u64,
) -> bool {
    let Some(actual) = actual else {
        return true;
    };
    let parsed: Vec<u64> = limitation
        .values
        .iter()
        .filter_map(|v| v.trim().parse::<u64>().ok().map(&scale_limit))
        .collect();
    if parsed.is_empty() {
        return true;
    }
    match limitation.comparison {
        LimitationComparison::Equals => parsed.contains(&actual),
        LimitationComparison::NotEquals => !parsed.contains(&actual),
        LimitationComparison::LessThanEqual => actual <= parsed[0],
        LimitationComparison::GreaterThanEqual => actual >= parsed[0],
    }
}

fn normalize_bitrate_limit_to_bps(raw: u64) -> u64 {
    if raw <= 20_000 { raw * 1000 } else { raw }
}

#[derive(Clone, Copy)]
struct ProfileCandidate {
    container: Container,
    codec: AudioCodec,
    protocol: DeliveryProtocol,
    max_channels: Option<u8>,
}

fn select_transcode_profile(
    client: &ClientCapabilities,
    source: &SourceAudio,
    supports_hls: bool,
) -> Option<ProfileCandidate> {
    let candidates: Vec<ProfileCandidate> = client
        .transcoding_profiles
        .iter()
        .filter_map(|rule| map_transcoding_profile(rule, supports_hls))
        .collect();

    if candidates.is_empty() {
        return None;
    }

    if source.lossless
        && let Some(lossless) = candidates
            .iter()
            .copied()
            .find(|candidate| candidate.codec.is_lossless())
    {
        return Some(lossless);
    }

    if supports_hls
        && let Some(hls) = candidates
            .iter()
            .copied()
            .find(|candidate| candidate.protocol == DeliveryProtocol::Hls)
    {
        return Some(hls);
    }

    if !source.lossless
        && let Some(copy_match) = candidates
            .iter()
            .copied()
            .find(|candidate| codec_already_matches(source, candidate.codec))
    {
        return Some(copy_match);
    }

    if !source.lossless
        && let Some(lossy) = candidates
            .iter()
            .copied()
            .find(|candidate| !candidate.codec.is_lossless())
    {
        return Some(lossy);
    }

    candidates.into_iter().next()
}

fn map_transcoding_profile(
    rule: &TranscodingProfileRule,
    supports_hls: bool,
) -> Option<ProfileCandidate> {
    if rule.protocol == DeliveryProtocol::Hls && !supports_hls {
        return None;
    }
    let container = rule.container.trim().to_ascii_lowercase();
    let codec = rule.audio_codec.trim().to_ascii_lowercase();
    let (mapped_container, mapped_codec) = match (container.as_str(), codec.as_str(), rule.protocol)
    {
        ("adts" | "aac", "aac", DeliveryProtocol::Http) => (Container::Adts, AudioCodec::Aac),
        ("mp4" | "m4a", "aac", _) => (Container::Mp4, AudioCodec::Aac),
        ("mp4" | "m4a", "alac", _) => (Container::Mp4, AudioCodec::Alac),
        ("mp3", "mp3", DeliveryProtocol::Http) => (Container::Mp3, AudioCodec::Mp3),
        ("ogg" | "opus", "opus", DeliveryProtocol::Http) => (Container::Ogg, AudioCodec::Opus),
        ("ogg", "vorbis", DeliveryProtocol::Http) => (Container::Ogg, AudioCodec::Vorbis),
        ("flac", "flac", DeliveryProtocol::Http) => (Container::Flac, AudioCodec::Flac),
        _ => return None,
    };
    Some(ProfileCandidate {
        container: mapped_container,
        codec: mapped_codec,
        protocol: rule.protocol,
        max_channels: rule.max_audio_channels.filter(|ch| *ch > 0),
    })
}

fn build_transcode_spec(
    client: &ClientCapabilities,
    source: &SourceAudio,
    candidate: ProfileCandidate,
) -> TranscodeSpec {
    let codec_caps = codec_caps_for(client, candidate.codec.as_str());
    let channel_cap = min_opt_u8(candidate.max_channels, codec_caps.max_channels);
    let max_channels = match (channel_cap, source.channels) {
        (Some(cap), Some(actual)) if actual > cap => Some(cap),
        (Some(cap), None) => Some(cap),
        _ => None,
    };
    let sample_rate_hz = match (codec_caps.max_sample_rate, source.sample_rate_hz) {
        (Some(cap), Some(actual)) if actual > cap => Some(cap),
        _ => None,
    };

    let effective_bitrate_cap = [
        client.max_transcoding_audio_bitrate_kbps,
        client.max_audio_bitrate_kbps,
        codec_caps.max_bitrate_kbps,
    ]
    .into_iter()
    .flatten()
    .filter(|kbps| *kbps > 0)
    .min();

    let bitrate_ok_for_copy = effective_bitrate_cap.is_none_or(|cap| {
        source
            .bitrate_kbps
            .is_some_and(|actual| actual <= f64::from(cap))
    });

    if codec_already_matches(source, candidate.codec)
        && max_channels.is_none()
        && sample_rate_hz.is_none()
        && bitrate_ok_for_copy
    {
        return TranscodeSpec {
            container: candidate.container,
            codec: AudioCodec::Copy,
            bitrate_kbps: None,
            max_channels: None,
            sample_rate_hz: None,
        };
    }

    let bitrate_kbps = if candidate.codec.is_lossless() {
        None
    } else {
        candidate
            .codec
            .clamp_bitrate(effective_bitrate_cap.map(|v| v.min(MAX_ENCODE_BITRATE_KBPS)))
    };

    TranscodeSpec {
        container: candidate.container,
        codec: candidate.codec,
        bitrate_kbps,
        max_channels,
        sample_rate_hz,
    }
}

struct CodecCaps {
    max_channels: Option<u8>,
    max_bitrate_kbps: Option<u32>,
    max_sample_rate: Option<u32>,
}

fn codec_caps_for(client: &ClientCapabilities, target_codec: &str) -> CodecCaps {
    let mut caps = CodecCaps {
        max_channels: None,
        max_bitrate_kbps: None,
        max_sample_rate: None,
    };
    for profile in &client.codec_profiles {
        if !codec_matches(&profile.name, target_codec) {
            continue;
        }
        for limitation in &profile.limitations {
            if !limitation.required || limitation.comparison != LimitationComparison::LessThanEqual
            {
                continue;
            }
            let Some(val) = limitation
                .values
                .first()
                .and_then(|v| v.trim().parse::<u64>().ok())
            else {
                continue;
            };
            match limitation.name {
                LimitationName::AudioChannels => {
                    if let Ok(ch) = u8::try_from(val)
                        && ch > 0
                    {
                        caps.max_channels = min_opt_u8(caps.max_channels, Some(ch));
                    }
                }
                LimitationName::AudioBitrate => {
                    let kbps = (normalize_bitrate_limit_to_bps(val) / 1000) as u32;
                    if kbps > 0 {
                        caps.max_bitrate_kbps =
                            Some(caps.max_bitrate_kbps.map_or(kbps, |prev| prev.min(kbps)));
                    }
                }
                LimitationName::AudioSamplerate => {
                    if let Ok(sr) = u32::try_from(val)
                        && sr > 0
                    {
                        caps.max_sample_rate =
                            Some(caps.max_sample_rate.map_or(sr, |prev| prev.min(sr)));
                    }
                }
                LimitationName::AudioBitdepth | LimitationName::AudioProfile => {}
            }
        }
    }
    caps
}

fn min_opt_u8(a: Option<u8>, b: Option<u8>) -> Option<u8> {
    match (a, b) {
        (Some(x), Some(y)) => Some(x.min(y)),
        (Some(x), None) | (None, Some(x)) => Some(x),
        (None, None) => None,
    }
}

fn codec_already_matches(source: &SourceAudio, target: AudioCodec) -> bool {
    match target {
        AudioCodec::Aac => source_is_aac(source),
        AudioCodec::Mp3 => source_is_mp3(source),
        AudioCodec::Opus => source_is_opus(source),
        AudioCodec::Vorbis => source_is_vorbis(source),
        AudioCodec::Flac => source_is_flac(source),
        AudioCodec::Alac => source_is_alac(source),
        AudioCodec::Copy => true,
    }
}

fn normalize_token(value: &str) -> String {
    match value.trim().to_ascii_lowercase().as_str() {
        "m4a" => "mp4".to_owned(),
        "oga" => "ogg".to_owned(),
        "mpeg" => "mp3".to_owned(),
        other => other.to_owned(),
    }
}

fn canonical_codec(value: &str) -> String {
    let lower = value.trim().to_ascii_lowercase();
    if is_aac_codec(&lower) {
        "aac".to_owned()
    } else if lower == "mp3float" {
        "mp3".to_owned()
    } else {
        lower
    }
}

fn container_matches(pattern: &str, actual: &str) -> bool {
    let p = normalize_token(pattern);
    let a = normalize_token(actual);
    p == a || (matches!(p.as_str(), "aac" | "adts") && matches!(a.as_str(), "aac" | "adts"))
}

fn codec_matches(pattern: &str, actual: &str) -> bool {
    canonical_codec(pattern) == canonical_codec(actual)
}

fn push_reason(reasons: &mut Vec<&'static str>, reason: &'static str) {
    if !reasons.contains(&reason) {
        reasons.push(reason);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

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

    fn ytm_m4a_source() -> SourceAudio {
        SourceAudio {
            container: Some("mp4".to_owned()),
            codec: Some("mp4a.40.2".to_owned()),
            bitrate_kbps: Some(129.0),
            channels: Some(2),
            lossless: false,
            ..SourceAudio::default()
        }
    }

    fn arpeggi_capabilities(include_alac: bool) -> ClientCapabilities {
        let mut codecs = vec!["aac".to_owned(), "mp3".to_owned()];
        let mut transcoding = vec![TranscodingProfileRule {
            container: "mp4".to_owned(),
            audio_codec: "aac".to_owned(),
            protocol: DeliveryProtocol::Http,
            max_audio_channels: Some(2),
        }];
        if include_alac {
            codecs.push("alac".to_owned());
            transcoding.push(TranscodingProfileRule {
                container: "mp4".to_owned(),
                audio_codec: "alac".to_owned(),
                protocol: DeliveryProtocol::Http,
                max_audio_channels: Some(2),
            });
        }
        ClientCapabilities {
            max_audio_bitrate_kbps: None,
            max_transcoding_audio_bitrate_kbps: Some(256),
            direct_play_profiles: vec![DirectPlayProfileRule {
                containers: vec!["mp4".to_owned(), "m4a".to_owned(), "mp3".to_owned()],
                audio_codecs: codecs,
                protocols: vec![DeliveryProtocol::Http],
                max_audio_channels: Some(2),
            }],
            transcoding_profiles: transcoding,
            codec_profiles: Vec::new(),
        }
    }

    #[test]
    fn feishin_direct_plays_flac_when_supported() {
        let client = ClientCapabilities {
            direct_play_profiles: vec![DirectPlayProfileRule {
                containers: vec!["flac".to_owned(), "mp3".to_owned(), "ogg".to_owned()],
                audio_codecs: vec!["flac".to_owned(), "mp3".to_owned(), "opus".to_owned()],
                protocols: vec![DeliveryProtocol::Http],
                max_audio_channels: None,
            }],
            ..ClientCapabilities::default()
        };

        let decision = evaluate_decision(&client, &flac_source(), true, false);
        assert!(decision.can_direct_play);
        assert!(decision.transcode_reasons.is_empty());
        assert!(decision.target.is_none());
    }

    #[test]
    fn ios_direct_plays_ytm_m4a_and_transcodes_flac() {
        let client = arpeggi_capabilities(false);

        let ytm = evaluate_decision(&client, &ytm_m4a_source(), true, false);
        assert!(ytm.can_direct_play);
        assert!(ytm.target.is_none());

        let flac = evaluate_decision(&client, &flac_source(), true, false);
        assert!(!flac.can_direct_play);
        assert!(flac.can_transcode);
        assert_eq!(
            flac.transcode_reasons,
            vec!["ContainerNotSupported", "AudioCodecNotSupported"]
        );
        assert_eq!(
            flac.target,
            Some((
                TranscodeSpec::new(Container::Mp4, AudioCodec::Aac, Some(256)),
                DeliveryProtocol::Http
            ))
        );
    }

    #[test]
    fn ios_prefers_lossless_alac_profile_for_lossless_sources_when_advertised() {
        let client = arpeggi_capabilities(true);
        let flac = evaluate_decision(&client, &flac_source(), true, false);
        assert!(!flac.can_direct_play);
        assert!(flac.can_transcode);
        assert_eq!(
            flac.target,
            Some((
                TranscodeSpec::new(Container::Mp4, AudioCodec::Alac, None),
                DeliveryProtocol::Http
            ))
        );
    }

    #[test]
    fn codec_profile_limitations_trigger_transcode_with_constraints() {
        let mut source = flac_source();
        source.channels = Some(6);
        source.sample_rate_hz = Some(96_000);
        let client = ClientCapabilities {
            direct_play_profiles: vec![DirectPlayProfileRule {
                containers: vec!["flac".to_owned()],
                audio_codecs: vec!["flac".to_owned()],
                protocols: vec![DeliveryProtocol::Http],
                max_audio_channels: None,
            }],
            transcoding_profiles: vec![TranscodingProfileRule {
                container: "mp3".to_owned(),
                audio_codec: "mp3".to_owned(),
                protocol: DeliveryProtocol::Http,
                max_audio_channels: None,
            }],
            codec_profiles: vec![
                CodecProfileRule {
                    name: "flac".to_owned(),
                    limitations: vec![CodecLimitation {
                        name: LimitationName::AudioChannels,
                        comparison: LimitationComparison::LessThanEqual,
                        values: vec!["2".to_owned()],
                        required: true,
                    }],
                },
                CodecProfileRule {
                    name: "mp3".to_owned(),
                    limitations: vec![
                        CodecLimitation {
                            name: LimitationName::AudioChannels,
                            comparison: LimitationComparison::LessThanEqual,
                            values: vec!["2".to_owned()],
                            required: true,
                        },
                        CodecLimitation {
                            name: LimitationName::AudioSamplerate,
                            comparison: LimitationComparison::LessThanEqual,
                            values: vec!["48000".to_owned()],
                            required: true,
                        },
                        CodecLimitation {
                            name: LimitationName::AudioBitrate,
                            comparison: LimitationComparison::LessThanEqual,
                            values: vec!["192000".to_owned()],
                            required: true,
                        },
                    ],
                },
            ],
            ..ClientCapabilities::default()
        };

        let decision = evaluate_decision(&client, &source, true, false);
        assert!(!decision.can_direct_play);
        assert!(decision.can_transcode);
        assert_eq!(
            decision.transcode_reasons,
            vec!["AudioChannelsNotSupported"]
        );
        assert_eq!(
            decision.target,
            Some((
                TranscodeSpec {
                    container: Container::Mp3,
                    codec: AudioCodec::Mp3,
                    bitrate_kbps: Some(192),
                    max_channels: Some(2),
                    sample_rate_hz: Some(48_000),
                },
                DeliveryProtocol::Http
            ))
        );
    }

    #[test]
    fn no_matching_transcode_profile_reports_cannot_transcode() {
        let client = ClientCapabilities {
            direct_play_profiles: vec![DirectPlayProfileRule {
                containers: vec!["mp3".to_owned()],
                audio_codecs: vec!["mp3".to_owned()],
                protocols: vec![DeliveryProtocol::Http],
                max_audio_channels: None,
            }],
            transcoding_profiles: vec![TranscodingProfileRule {
                container: "mp4".to_owned(),
                audio_codec: "aac".to_owned(),
                protocol: DeliveryProtocol::Hls,
                max_audio_channels: None,
            }],
            ..ClientCapabilities::default()
        };

        let decision = evaluate_decision(&client, &flac_source(), true, false);
        assert!(!decision.can_direct_play);
        assert!(!decision.can_transcode);
        assert!(decision.error_reason.is_some());
        assert!(decision.target.is_none());
    }

    #[test]
    fn scanned_mpeg_container_matches_mp3_direct_play_profile() {
        let source = SourceAudio {
            container: Some("mpeg".to_owned()),
            codec: Some("mp3".to_owned()),
            bitrate_kbps: Some(320.0),
            lossless: false,
            ..SourceAudio::default()
        };
        let client = ClientCapabilities {
            direct_play_profiles: vec![DirectPlayProfileRule {
                containers: vec!["mp3".to_owned()],
                audio_codecs: vec!["mp3".to_owned()],
                protocols: vec![DeliveryProtocol::Http],
                max_audio_channels: None,
            }],
            ..ClientCapabilities::default()
        };

        let decision = evaluate_decision(&client, &source, true, false);
        assert!(decision.can_direct_play);
        assert!(decision.target.is_none());
    }

    #[test]
    fn fragmented_mp4_rejects_http_direct_play_and_selects_transcode_or_hls() {
        let mut source = ytm_m4a_source();
        source.fragmented_mp4 = true;

        let http_client = arpeggi_capabilities(false);
        let http_decision = evaluate_decision(&http_client, &source, true, false);
        assert!(!http_decision.can_direct_play);
        assert!(http_decision.can_transcode);
        assert_eq!(
            http_decision.transcode_reasons,
            vec!["ContainerNotSupported"]
        );

        let mut hls_client = http_client;
        hls_client
            .transcoding_profiles
            .push(TranscodingProfileRule {
                container: "mp4".to_owned(),
                audio_codec: "aac".to_owned(),
                protocol: DeliveryProtocol::Hls,
                max_audio_channels: Some(2),
            });
        let hls_decision = evaluate_decision(&hls_client, &source, true, true);
        assert!(!hls_decision.can_direct_play);
        assert!(hls_decision.can_transcode);
        assert_eq!(
            hls_decision.target,
            Some((
                TranscodeSpec::new(Container::Mp4, AudioCodec::Copy, None),
                DeliveryProtocol::Hls,
            ))
        );
    }

    #[test]
    fn lossy_source_prefers_lossy_transcode_profile_over_leading_flac() {
        let mut source = ytm_m4a_source();
        source.fragmented_mp4 = true;

        let client = ClientCapabilities {
            transcoding_profiles: vec![
                TranscodingProfileRule {
                    container: "flac".to_owned(),
                    audio_codec: "flac".to_owned(),
                    protocol: DeliveryProtocol::Http,
                    max_audio_channels: None,
                },
                TranscodingProfileRule {
                    container: "mp3".to_owned(),
                    audio_codec: "mp3".to_owned(),
                    protocol: DeliveryProtocol::Http,
                    max_audio_channels: None,
                },
            ],
            ..ClientCapabilities::default()
        };

        let decision = evaluate_decision(&client, &source, true, false);
        assert!(!decision.can_direct_play);
        assert!(decision.can_transcode);
        assert_eq!(
            decision.target,
            Some((
                TranscodeSpec::new(Container::Mp3, AudioCodec::Mp3, Some(320)),
                DeliveryProtocol::Http,
            ))
        );
    }

    #[test]
    fn lossy_source_falls_back_to_flac_when_only_lossless_profile_is_offered() {
        let mut source = ytm_m4a_source();
        source.fragmented_mp4 = true;

        let client = ClientCapabilities {
            transcoding_profiles: vec![TranscodingProfileRule {
                container: "flac".to_owned(),
                audio_codec: "flac".to_owned(),
                protocol: DeliveryProtocol::Http,
                max_audio_channels: None,
            }],
            ..ClientCapabilities::default()
        };

        let decision = evaluate_decision(&client, &source, true, false);
        assert!(!decision.can_direct_play);
        assert!(decision.can_transcode);
        assert_eq!(
            decision.target,
            Some((
                TranscodeSpec::new(Container::Flac, AudioCodec::Flac, None),
                DeliveryProtocol::Http,
            ))
        );
    }
}
