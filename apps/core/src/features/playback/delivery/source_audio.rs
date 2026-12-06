use crate::{
    features::music_library::domain::YOUTUBE_MUSIC_PROVIDER_ID,
    features::playback::{
        LocalMedia, PlayableMedia, ResolvedPlayback, SourceAudio, SourceKey,
        transcode::{is_aac_codec, is_lossless_codec, is_lossless_content_type},
    },
};

pub(super) fn from_resolved(key: &SourceKey, resolved: &ResolvedPlayback) -> SourceAudio {
    match resolved {
        ResolvedPlayback::Remote(media) => remote_source(key, media),
        ResolvedPlayback::Local(media) => local_source(media),
    }
}

fn remote_source(key: &SourceKey, media: &PlayableMedia) -> SourceAudio {
    let metadata = media.metadata();
    let codec = metadata.codec().map(str::to_owned);
    let container = infer_container(metadata.content_type(), codec.as_deref());
    let fragmented_mp4 = key.provider_id() == YOUTUBE_MUSIC_PROVIDER_ID
        && container.as_deref() == Some("mp4")
        && codec.as_deref().is_some_and(is_aac_codec);
    SourceAudio {
        container,
        bitrate_kbps: metadata.bitrate_kbps().filter(|kbps| *kbps > 0.0),
        lossless: codec.as_deref().is_some_and(is_lossless_codec),
        duration_ms: metadata.duration_ms(),
        codec,
        fragmented_mp4,
        ..SourceAudio::default()
    }
}

fn local_source(media: &LocalMedia) -> SourceAudio {
    let codec = media.codec().map(str::to_owned);
    let container = media
        .container()
        .map(str::to_owned)
        .or_else(|| infer_container(media.content_type(), codec.as_deref()));
    SourceAudio {
        container,
        bitrate_kbps: media.bitrate_kbps().filter(|kbps| *kbps > 0.0),
        sample_rate_hz: media.sample_rate_hz(),
        bit_depth: media.bit_depth(),
        channels: media.channels(),
        duration_ms: None,
        lossless: codec.as_deref().is_some_and(is_lossless_codec)
            || media.content_type().is_some_and(is_lossless_content_type),
        codec,
        fragmented_mp4: false,
    }
}

fn infer_container(content_type: Option<&str>, codec: Option<&str>) -> Option<String> {
    if let Some(content_type) = content_type {
        let lower = content_type
            .split(';')
            .next()
            .unwrap_or(content_type)
            .trim()
            .to_ascii_lowercase();
        let inferred = match lower.as_str() {
            "audio/mp4" | "audio/m4a" | "audio/x-m4a" => Some("mp4"),
            "audio/webm" => Some("webm"),
            "audio/ogg" | "application/ogg" => Some("ogg"),
            "audio/mpeg" => Some("mp3"),
            "audio/aac" | "audio/aacp" => Some("adts"),
            "audio/flac" | "audio/x-flac" => Some("flac"),
            "audio/wav" | "audio/x-wav" => Some("wav"),
            "audio/aiff" | "audio/x-aiff" => Some("aiff"),
            _ => None,
        };
        if let Some(container) = inferred {
            return Some(container.to_owned());
        }
    }
    let codec = codec?.to_ascii_lowercase();
    if codec.starts_with("mp4a") || codec == "alac" {
        Some("mp4".to_owned())
    } else if codec == "opus" {
        Some("webm".to_owned())
    } else if codec == "vorbis" {
        Some("ogg".to_owned())
    } else if codec == "mp3" || codec == "mp3float" {
        Some("mp3".to_owned())
    } else if codec == "flac" {
        Some("flac".to_owned())
    } else {
        None
    }
}
