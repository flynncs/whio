use std::{collections::HashMap, matches};

use chrono::{DateTime, Utc};
use url::Url;

use crate::playback::domain::error::ValidationError;

#[derive(Debug, Clone, PartialEq)]
pub struct PlaybackUrl(Url);

impl PlaybackUrl {
    pub fn new(value: String) -> Result<Self, ValidationError> {
        let url = Url::parse(&value).map_err(|_| ValidationError::InvalidUrl)?;

        if !matches!(url.scheme(), "http" | "https") || url.host_str().is_none() {
            return Err(ValidationError::InvalidUrl);
        }

        Ok(Self(url))
    }

    pub fn as_url(&self) -> &Url {
        &self.0
    }

    pub fn into_url(self) -> Url {
        self.0
    }
}

#[derive(Debug, Clone, PartialEq)]
pub struct PlayableMedia {
    url: PlaybackUrl,
    headers: HashMap<String, String>,
    expires_at: Option<DateTime<Utc>>,
    metadata: MediaMetadata,
}

impl PlayableMedia {
    pub fn new(
        url: PlaybackUrl,
        headers: HashMap<String, String>,
        expires_at: Option<DateTime<Utc>>,
        metadata: MediaMetadata,
    ) -> Self {
        Self {
            url,
            headers,
            expires_at,
            metadata,
        }
    }

    pub fn into_parts(
        self,
    ) -> (
        PlaybackUrl,
        HashMap<String, String>,
        Option<DateTime<Utc>>,
        MediaMetadata,
    ) {
        (self.url, self.headers, self.expires_at, self.metadata)
    }

    pub fn url(&self) -> &PlaybackUrl {
        &self.url
    }

    pub fn headers(&self) -> &HashMap<String, String> {
        &self.headers
    }

    pub fn expires_at(&self) -> Option<DateTime<Utc>> {
        self.expires_at
    }

    pub fn metadata(&self) -> &MediaMetadata {
        &self.metadata
    }
}

#[derive(Debug, Clone, PartialEq)]
pub struct LocalMedia {
    path: std::path::PathBuf,
    content_length: u64,
    content_type: Option<String>,
    container: Option<String>,
    codec: Option<String>,
    bitrate_kbps: Option<f64>,
    sample_rate_hz: Option<u32>,
    bit_depth: Option<u8>,
    channels: Option<u8>,
}

impl LocalMedia {
    pub fn new(
        path: std::path::PathBuf,
        content_length: u64,
        content_type: Option<String>,
    ) -> Result<Self, ValidationError> {
        if !path.is_absolute() {
            return Err(ValidationError::InvalidPath);
        }

        if content_type.as_deref().is_some_and(str::is_empty) {
            return Err(ValidationError::Empty {
                field: "content_type",
            });
        }

        Ok(Self {
            path,
            content_length,
            content_type,
            container: None,
            codec: None,
            bitrate_kbps: None,
            sample_rate_hz: None,
            bit_depth: None,
            channels: None,
        })
    }

    pub fn with_audio(mut self, codec: Option<String>, bitrate_kbps: Option<f64>) -> Self {
        self.codec = codec.filter(|codec| !codec.is_empty());
        self.bitrate_kbps = bitrate_kbps.filter(|kbps| kbps.is_finite() && *kbps > 0.0);
        self
    }

    pub fn with_stream_facts(
        mut self,
        container: Option<String>,
        sample_rate_hz: Option<u32>,
        bit_depth: Option<u8>,
        channels: Option<u8>,
    ) -> Self {
        self.container = container.filter(|container| !container.is_empty());
        self.sample_rate_hz = sample_rate_hz.filter(|rate| *rate > 0);
        self.bit_depth = bit_depth.filter(|depth| *depth > 0);
        self.channels = channels.filter(|channels| *channels > 0);
        self
    }

    pub fn path(&self) -> &std::path::Path {
        &self.path
    }

    pub fn content_length(&self) -> u64 {
        self.content_length
    }

    pub fn content_type(&self) -> Option<&str> {
        self.content_type.as_deref()
    }

    pub fn container(&self) -> Option<&str> {
        self.container.as_deref()
    }

    pub fn codec(&self) -> Option<&str> {
        self.codec.as_deref()
    }

    pub fn bitrate_kbps(&self) -> Option<f64> {
        self.bitrate_kbps
    }

    pub fn sample_rate_hz(&self) -> Option<u32> {
        self.sample_rate_hz
    }

    pub fn bit_depth(&self) -> Option<u8> {
        self.bit_depth
    }

    pub fn channels(&self) -> Option<u8> {
        self.channels
    }
}

#[derive(Debug, Clone, PartialEq)]
pub struct MediaMetadata {
    content_type: Option<String>,
    content_length_bytes: Option<u64>,
    codec: Option<String>,
    bitrate_kbps: Option<f64>,
    duration_ms: Option<u64>,
}

impl MediaMetadata {
    pub fn new(
        content_type: Option<String>,
        content_length_bytes: Option<u64>,
        codec: Option<String>,
        bitrate_kbps: Option<f64>,
        duration_ms: Option<u64>,
    ) -> Result<Self, ValidationError> {
        if content_type.as_deref().is_some_and(str::is_empty) {
            return Err(ValidationError::Empty {
                field: "content_type",
            });
        }

        if codec.as_deref().is_some_and(str::is_empty) {
            return Err(ValidationError::Empty { field: "codec" });
        }

        if bitrate_kbps.is_some_and(|bitrate| !bitrate.is_finite() || bitrate <= 0.0) {
            return Err(ValidationError::InvalidBitrate);
        }

        Ok(Self {
            content_type,
            content_length_bytes,
            codec,
            bitrate_kbps,
            duration_ms,
        })
    }

    pub fn content_type(&self) -> Option<&str> {
        self.content_type.as_deref()
    }

    pub fn content_length_bytes(&self) -> Option<u64> {
        self.content_length_bytes
    }

    pub fn codec(&self) -> Option<&str> {
        self.codec.as_deref()
    }

    pub fn bitrate_kbps(&self) -> Option<f64> {
        self.bitrate_kbps
    }

    pub fn duration_ms(&self) -> Option<u64> {
        self.duration_ms
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn playback_url_accepts_only_hosted_http_urls() {
        for value in ["https://media.example.test/audio", "http://localhost/audio"] {
            assert!(PlaybackUrl::new(value.to_owned()).is_ok(), "{value}");
        }

        for value in ["not a URL", "file:///tmp/audio", "https://"] {
            assert!(PlaybackUrl::new(value.to_owned()).is_err(), "{value}");
        }
    }

    #[test]
    fn media_metadata_rejects_invalid_optional_values() {
        assert!(matches!(
            MediaMetadata::new(Some(String::new()), None, None, None, None),
            Err(ValidationError::Empty {
                field: "content_type"
            })
        ));
        assert!(matches!(
            MediaMetadata::new(None, None, Some(String::new()), None, None),
            Err(ValidationError::Empty { field: "codec" })
        ));

        for bitrate in [0.0, -1.0, f64::NAN, f64::INFINITY] {
            assert!(matches!(
                MediaMetadata::new(None, None, None, Some(bitrate), None),
                Err(ValidationError::InvalidBitrate)
            ));
        }
    }
}
