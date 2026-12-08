use serde::{Deserialize, Serialize};

pub const DEFAULT_ENCODE_BITRATE_KBPS: u32 = 256;
pub const DEFAULT_AAC_BITRATE_KBPS: u32 = 256;
pub const DEFAULT_MP3_BITRATE_KBPS: u32 = 320;
pub const DEFAULT_OPUS_BITRATE_KBPS: u32 = 160;
pub const DEFAULT_VORBIS_BITRATE_KBPS: u32 = 192;

pub const MIN_ENCODE_BITRATE_KBPS: u32 = 32;
pub const MAX_ENCODE_BITRATE_KBPS: u32 = 320;
pub const MIN_OPUS_BITRATE_KBPS: u32 = 16;

const FALLBACK_COPY_BITRATE_KBPS: u32 = 128;
const FALLBACK_LOSSLESS_BITRATE_KBPS: f64 = 1000.0;
const AAC_FRAME_SAMPLES: f64 = 1024.0;
const AAC_SAMPLE_RATE_HZ: f64 = 44_100.0;
const ADTS_FRAME_OVERHEAD_BYTES: f64 = 7.0;
const ESTIMATE_HEADROOM: f64 = 1.02;
const CONTAINER_ESTIMATE_HEADROOM: f64 = 1.05;
const CONTAINER_OVERHEAD_BYTES: u64 = 8_192;
const LOSSLESS_ESTIMATE_HEADROOM: f64 = 1.15;
const LOSSLESS_OVERHEAD_BYTES: u64 = 16_384;

#[derive(Debug, Clone, Default, PartialEq)]
pub struct SourceAudio {
    pub container: Option<String>,
    pub codec: Option<String>,
    pub bitrate_kbps: Option<f64>,
    pub sample_rate_hz: Option<u32>,
    pub bit_depth: Option<u8>,
    pub channels: Option<u8>,
    pub duration_ms: Option<u64>,
    pub lossless: bool,
    pub fragmented_mp4: bool,
}

impl SourceAudio {
    pub fn needs_mp4_container_repair(&self) -> bool {
        self.fragmented_mp4 && source_is_aac(self)
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum DeliveryProtocol {
    Http,
    Hls,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Container {
    Adts,
    Mp4,
    Mp3,
    Ogg,
    Flac,
}

impl Container {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Adts => "adts",
            Self::Mp4 => "mp4",
            Self::Mp3 => "mp3",
            Self::Ogg => "ogg",
            Self::Flac => "flac",
        }
    }

    pub fn content_type(self) -> &'static str {
        match self {
            Self::Adts => "audio/aac",
            Self::Mp4 => "audio/mp4",
            Self::Mp3 => "audio/mpeg",
            Self::Ogg => "audio/ogg",
            Self::Flac => "audio/flac",
        }
    }

    pub fn suffix(self) -> &'static str {
        match self {
            Self::Adts => "aac",
            Self::Mp4 => "m4a",
            Self::Mp3 => "mp3",
            Self::Ogg => "ogg",
            Self::Flac => "flac",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum AudioCodec {
    Copy,
    Aac,
    Mp3,
    Opus,
    Vorbis,
    Flac,
    Alac,
}

impl AudioCodec {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Copy => "copy",
            Self::Aac => "aac",
            Self::Mp3 => "mp3",
            Self::Opus => "opus",
            Self::Vorbis => "vorbis",
            Self::Flac => "flac",
            Self::Alac => "alac",
        }
    }

    pub fn is_lossless(self) -> bool {
        matches!(self, Self::Flac | Self::Alac)
    }

    pub(crate) fn default_bitrate_kbps(self) -> Option<u32> {
        match self {
            Self::Aac => Some(DEFAULT_AAC_BITRATE_KBPS),
            Self::Mp3 => Some(DEFAULT_MP3_BITRATE_KBPS),
            Self::Opus => Some(DEFAULT_OPUS_BITRATE_KBPS),
            Self::Vorbis => Some(DEFAULT_VORBIS_BITRATE_KBPS),
            Self::Copy | Self::Flac | Self::Alac => None,
        }
    }

    pub(crate) fn clamp_bitrate(self, max_bitrate: Option<u32>) -> Option<u32> {
        let default = self.default_bitrate_kbps()?;
        let min = match self {
            Self::Opus => MIN_OPUS_BITRATE_KBPS,
            _ => MIN_ENCODE_BITRATE_KBPS,
        };
        Some(
            max_bitrate
                .unwrap_or(default)
                .clamp(min, MAX_ENCODE_BITRATE_KBPS),
        )
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct TranscodeSpec {
    pub container: Container,
    pub codec: AudioCodec,
    pub bitrate_kbps: Option<u32>,
    pub max_channels: Option<u8>,
    pub sample_rate_hz: Option<u32>,
}

impl TranscodeSpec {
    pub fn new(container: Container, codec: AudioCodec, bitrate_kbps: Option<u32>) -> Self {
        Self {
            container,
            codec,
            bitrate_kbps,
            max_channels: None,
            sample_rate_hz: None,
        }
    }

    pub fn aac_copy() -> Self {
        Self::new(Container::Adts, AudioCodec::Copy, None)
    }

    pub fn mp4_copy() -> Self {
        Self::new(Container::Mp4, AudioCodec::Copy, None)
    }

    pub fn aac_encode(bitrate_kbps: u32) -> Self {
        Self::new(Container::Adts, AudioCodec::Aac, Some(bitrate_kbps))
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Representation {
    Original,
    Transcoded(TranscodeSpec),
}

impl Representation {
    pub fn content_type(self) -> Option<&'static str> {
        match self {
            Self::Original => None,
            Self::Transcoded(spec) => Some(spec.container.content_type()),
        }
    }

    pub fn suffix(self) -> Option<&'static str> {
        match self {
            Self::Original => None,
            Self::Transcoded(spec) => Some(spec.container.suffix()),
        }
    }

    pub fn estimate_bytes(self, duration_ms: u64, source_bitrate_kbps: Option<f64>) -> u64 {
        let Self::Transcoded(spec) = self else {
            return 0;
        };

        if spec.codec.is_lossless() {
            let duration_s = duration_ms as f64 / 1000.0;
            let kbps = source_bitrate_kbps
                .filter(|rate| *rate > 0.0)
                .map(|rate| rate.max(FALLBACK_LOSSLESS_BITRATE_KBPS))
                .unwrap_or(FALLBACK_LOSSLESS_BITRATE_KBPS);
            return ((duration_s * kbps * 125.0) * LOSSLESS_ESTIMATE_HEADROOM).ceil() as u64
                + LOSSLESS_OVERHEAD_BYTES;
        }

        let bitrate_kbps = match spec.bitrate_kbps {
            Some(kbps) => f64::from(kbps),
            None => source_bitrate_kbps
                .filter(|rate| *rate > 0.0)
                .unwrap_or(f64::from(FALLBACK_COPY_BITRATE_KBPS)),
        };

        match spec.container {
            Container::Adts => estimate_content_length_f64(duration_ms, bitrate_kbps),
            Container::Mp4 | Container::Mp3 | Container::Ogg | Container::Flac => {
                let duration_s = duration_ms as f64 / 1000.0;
                ((duration_s * bitrate_kbps * 125.0) * CONTAINER_ESTIMATE_HEADROOM).ceil() as u64
                    + CONTAINER_OVERHEAD_BYTES
            }
        }
    }

    pub fn is_converted(self) -> bool {
        matches!(self, Self::Transcoded(_))
    }
}

pub(crate) fn source_container_is(source: &SourceAudio, accepted: &[&str]) -> bool {
    source.container.as_deref().is_some_and(|container| {
        accepted
            .iter()
            .any(|candidate| container.eq_ignore_ascii_case(candidate))
    })
}

pub fn is_aac_codec(codec: &str) -> bool {
    let codec = codec.to_ascii_lowercase();
    codec == "aac" || codec.starts_with("mp4a")
}

pub(crate) fn source_is_aac(source: &SourceAudio) -> bool {
    source.codec.as_deref().is_some_and(is_aac_codec)
}

pub(crate) fn source_is_mp3(source: &SourceAudio) -> bool {
    source.codec.as_deref().is_some_and(|codec| {
        codec.eq_ignore_ascii_case("mp3") || codec.eq_ignore_ascii_case("mp3float")
    }) || source_container_is(source, &["mp3"])
}

pub(crate) fn source_is_opus(source: &SourceAudio) -> bool {
    source
        .codec
        .as_deref()
        .is_some_and(|codec| codec.eq_ignore_ascii_case("opus"))
}

pub(crate) fn source_is_vorbis(source: &SourceAudio) -> bool {
    source
        .codec
        .as_deref()
        .is_some_and(|codec| codec.eq_ignore_ascii_case("vorbis"))
}

pub(crate) fn source_is_alac(source: &SourceAudio) -> bool {
    source
        .codec
        .as_deref()
        .is_some_and(|codec| codec.eq_ignore_ascii_case("alac"))
}

pub(crate) fn source_is_flac(source: &SourceAudio) -> bool {
    source
        .codec
        .as_deref()
        .is_some_and(|codec| codec.eq_ignore_ascii_case("flac"))
        || source_container_is(source, &["flac"])
}

pub fn is_lossless_codec(codec: &str) -> bool {
    let codec = codec.to_ascii_lowercase();
    codec.starts_with("pcm")
        || matches!(
            codec.as_str(),
            "flac" | "alac" | "wavpack" | "ape" | "monkey's audio"
        )
}

pub fn is_lossless_content_type(content_type: &str) -> bool {
    matches!(
        content_type.to_ascii_lowercase().as_str(),
        "audio/flac"
            | "audio/x-flac"
            | "audio/wav"
            | "audio/x-wav"
            | "audio/aiff"
            | "audio/x-aiff"
            | "audio/x-ape"
            | "audio/x-wavpack"
    )
}

pub fn estimate_content_length(duration_ms: u64, bitrate_kbps: u32) -> u64 {
    estimate_content_length_f64(duration_ms, f64::from(bitrate_kbps))
}

fn estimate_content_length_f64(duration_ms: u64, bitrate_kbps: f64) -> u64 {
    let duration_s = duration_ms as f64 / 1000.0;
    let audio_bytes = (duration_s * bitrate_kbps * 125.0).ceil();
    let frame_bytes =
        ADTS_FRAME_OVERHEAD_BYTES * (duration_s * AAC_SAMPLE_RATE_HZ / AAC_FRAME_SAMPLES).ceil();
    ((audio_bytes + frame_bytes) * ESTIMATE_HEADROOM).ceil() as u64
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_estimate_covers_the_encoded_duration_and_frames() {
        assert_eq!(estimate_content_length(1_000, 256), 32_955);
        assert_eq!(
            Representation::Transcoded(TranscodeSpec::aac_copy())
                .estimate_bytes(1_000, Some(256.0)),
            estimate_content_length(1_000, 256)
        );
        assert_eq!(
            Representation::Transcoded(TranscodeSpec::aac_copy()).estimate_bytes(1_000, None),
            estimate_content_length(1_000, 128)
        );
        assert_eq!(
            Representation::Transcoded(TranscodeSpec::aac_copy()).estimate_bytes(1_000, Some(0.5)),
            379
        );
        assert_eq!(
            Representation::Original.estimate_bytes(1_000, Some(256.0)),
            0
        );
        assert!(
            Representation::Transcoded(TranscodeSpec::new(Container::Mp4, AudioCodec::Alac, None,))
                .estimate_bytes(1_000, Some(900.0))
                > 120_000
        );
    }

    #[test]
    fn lossless_estimate_floors_lossy_source_bitrate_and_scales_above_for_hires() {
        for spec in [
            TranscodeSpec::new(Container::Flac, AudioCodec::Flac, None),
            TranscodeSpec::new(Container::Mp4, AudioCodec::Alac, None),
        ] {
            let repr = Representation::Transcoded(spec);
            let fallback = repr.estimate_bytes(180_000, None);
            let from_lossy = repr.estimate_bytes(180_000, Some(128.0));
            let from_hires = repr.estimate_bytes(180_000, Some(2_800.0));
            assert_eq!(from_lossy, fallback);
            assert!(from_hires > fallback);
        }
    }

    #[test]
    fn codec_classification_matches_aac_and_lossless_names() {
        for codec in ["aac", "AAC", "mp4a.40.2", "mp4a.40.5"] {
            assert!(is_aac_codec(codec), "{codec}");
        }
        for codec in ["opus", "flac", "mp3"] {
            assert!(!is_aac_codec(codec), "{codec}");
        }

        for codec in ["flac", "alac", "pcm_s16le", "wavpack"] {
            assert!(is_lossless_codec(codec), "{codec}");
        }
        for codec in ["aac", "opus", "mp3"] {
            assert!(!is_lossless_codec(codec), "{codec}");
        }

        assert!(is_lossless_content_type("audio/flac"));
        assert!(!is_lossless_content_type("audio/mpeg"));
    }
}
