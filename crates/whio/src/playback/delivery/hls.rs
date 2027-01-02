use std::{
    collections::HashMap,
    future::Future,
    path::{Path, PathBuf},
    sync::Arc,
    time::Duration,
};

use chrono::{DateTime, Utc};
use parking_lot::Mutex;
use tokio::sync::Mutex as AsyncMutex;
use uuid::Uuid;

use crate::platform::clock::Clock;
use crate::playback::{
    DeliveryError, SourceKey, TranscodeSpec,
    media::{ConversionInput, FfmpegHlsSegmenter, HlsRunState, HlsSegmentRequest, HlsSegmentRun},
};

pub const DEFAULT_HLS_SEGMENT_SECONDS: u32 = 4;
pub const HLS_PLAYLIST_CONTENT_TYPE: &str = "application/vnd.apple.mpegurl";
pub const HLS_SEGMENT_CONTENT_TYPE: &str = "audio/mp4";

const DEFAULT_MAX_HLS_SESSIONS: usize = 16;
const HLS_REUSE_WINDOW_SEGMENTS: u32 = 12;
const HLS_WAIT_TIMEOUT: Duration = Duration::from_secs(15);
const HLS_POLL_INTERVAL: Duration = Duration::from_millis(20);

pub fn segment_count(duration_ms: u64, segment_seconds: u32) -> u32 {
    let seg_ms = u64::from(segment_seconds.max(1)).saturating_mul(1000);
    duration_ms.max(1).div_ceil(seg_ms).max(1) as u32
}

pub fn build_vod_playlist(
    duration_ms: u64,
    segment_seconds: u32,
    init_uri: &str,
    segment_uri: impl Fn(u32) -> String,
) -> String {
    let seg_secs = segment_seconds.max(1);
    let seg_ms = u64::from(seg_secs).saturating_mul(1000);
    let total_ms = duration_ms.max(1);
    let count = segment_count(total_ms, seg_secs);

    let mut out = String::new();
    out.push_str("#EXTM3U\n");
    out.push_str("#EXT-X-VERSION:7\n");
    out.push_str(&format!("#EXT-X-TARGETDURATION:{seg_secs}\n"));
    out.push_str("#EXT-X-MEDIA-SEQUENCE:0\n");
    out.push_str("#EXT-X-PLAYLIST-TYPE:VOD\n");
    out.push_str(&format!("#EXT-X-MAP:URI=\"{init_uri}\"\n"));

    for index in 0..count {
        let start_ms = u64::from(index).saturating_mul(seg_ms);
        let seg_duration_ms = total_ms.saturating_sub(start_ms).min(seg_ms).max(1);
        let seg_duration_secs = (seg_duration_ms as f64) / 1000.0;
        out.push_str(&format!("#EXTINF:{seg_duration_secs:.3},\n"));
        out.push_str(&segment_uri(index));
        out.push('\n');
    }

    out.push_str("#EXT-X-ENDLIST\n");
    out
}

pub(super) struct HlsManager {
    directory: PathBuf,
    clock: Clock,
    idle: Duration,
    max_sessions: usize,
    sessions: Mutex<HashMap<(SourceKey, TranscodeSpec), Arc<HlsSession>>>,
}

impl HlsManager {
    pub(super) fn new(directory: PathBuf, idle: Duration) -> Self {
        Self {
            directory,
            clock: Clock::system(),
            idle,
            max_sessions: DEFAULT_MAX_HLS_SESSIONS,
            sessions: Mutex::new(HashMap::new()),
        }
    }

    pub(super) fn with_clock(mut self, clock: Clock) -> Self {
        self.clock = clock;
        self
    }

    pub(super) fn with_idle(mut self, idle: Duration) -> Self {
        self.idle = idle;
        self
    }

    fn session(
        &self,
        key: &SourceKey,
        spec: TranscodeSpec,
    ) -> Result<Arc<HlsSession>, DeliveryError> {
        let now = self.clock.now();
        let idle = chrono::Duration::from_std(self.idle).unwrap_or(chrono::Duration::MAX);
        let lookup = (key.clone(), spec);
        let mut sessions = self.sessions.lock();

        // Evict idle sessions (only when nothing outside the map holds a strong ref).
        sessions.retain(|_, entry| {
            let idle_expired = now.signed_duration_since(entry.last_used()) > idle;
            !idle_expired || Arc::strong_count(entry) > 1
        });

        if let Some(existing) = sessions.get(&lookup) {
            existing.touch(now);
            return Ok(Arc::clone(existing));
        }

        while sessions.len() >= self.max_sessions {
            let lru_key = sessions
                .iter()
                .filter(|(_, entry)| Arc::strong_count(entry) == 1)
                .min_by_key(|(_, entry)| entry.last_used())
                .map(|(k, _)| k.clone());
            let Some(evict) = lru_key else {
                break;
            };
            sessions.remove(&evict);
        }

        let session_dir = self.directory.join(format!("whio-hls-{}", Uuid::now_v7()));
        std::fs::create_dir_all(&session_dir).map_err(|error| {
            tracing::error!(error = %error, "failed to create hls session directory");
            DeliveryError::Spool
        })?;

        let session = Arc::new(HlsSession::new(session_dir, now));
        sessions.insert(lookup, Arc::clone(&session));
        Ok(session)
    }

    pub(super) async fn ready_init(&self, key: &SourceKey, spec: TranscodeSpec) -> Option<Vec<u8>> {
        let session = self.existing_session(key, spec)?;
        let bytes = read_ready_file(&session.dir.join("init.mp4")).await?;
        session.touch(self.clock.now());
        Some(bytes)
    }

    pub(super) async fn ready_segment(
        &self,
        key: &SourceKey,
        spec: TranscodeSpec,
        segment_index: u32,
    ) -> Option<Vec<u8>> {
        let session = self.existing_session(key, spec)?;
        let path = session.dir.join(format!("seg_{segment_index:05}.m4s"));
        let bytes = read_ready_file(&path).await?;
        session.touch(self.clock.now());
        Some(bytes)
    }

    fn existing_session(&self, key: &SourceKey, spec: TranscodeSpec) -> Option<Arc<HlsSession>> {
        let lookup = (key.clone(), spec);
        self.sessions.lock().get(&lookup).map(Arc::clone)
    }

    pub(super) async fn serve_init<F, Fut>(
        &self,
        key: &SourceKey,
        spec: TranscodeSpec,
        segmenter: &FfmpegHlsSegmenter,
        open_input: F,
    ) -> Result<Vec<u8>, DeliveryError>
    where
        F: FnOnce() -> Fut,
        Fut: Future<Output = Result<ConversionInput, DeliveryError>>,
    {
        let session = self.session(key, spec)?;
        let init_path = session.dir.join("init.mp4");
        if let Some(bytes) = read_ready_file(&init_path).await {
            return Ok(bytes);
        }

        let mut run_sub = {
            let mut active = session.active.lock().await;
            if let Some(bytes) = read_ready_file(&init_path).await {
                return Ok(bytes);
            }
            if let Some(existing) = active.as_ref()
                && existing.run.state() != HlsRunState::Failed
                && existing.writes_init
            {
                existing.run.subscribe()
            } else {
                stop_run(active.take()).await;
                let input = open_input().await?;
                let run_id = Uuid::now_v7();
                let run = segmenter
                    .start_hls(
                        input,
                        HlsSegmentRequest {
                            spec,
                            start_segment: 0,
                            segment_duration_seconds: DEFAULT_HLS_SEGMENT_SECONDS,
                            output_dir: session.dir.clone(),
                            init_filename: "init.mp4".to_owned(),
                            playlist_filename: format!("run_{run_id}.m3u8"),
                        },
                    )
                    .await?;
                let sub = run.subscribe();
                *active = Some(ActiveHlsRun {
                    start_segment: 0,
                    last_served: 0,
                    writes_init: true,
                    run,
                });
                sub
            }
        };

        let bytes = wait_for_file(&init_path, &mut run_sub).await?;
        session.touch(self.clock.now());
        Ok(bytes)
    }

    pub(super) async fn serve_segment<F, Fut>(
        &self,
        key: &SourceKey,
        spec: TranscodeSpec,
        duration_ms: u64,
        segment_index: u32,
        segmenter: &FfmpegHlsSegmenter,
        open_input: F,
    ) -> Result<Vec<u8>, DeliveryError>
    where
        F: FnOnce() -> Fut,
        Fut: Future<Output = Result<ConversionInput, DeliveryError>>,
    {
        if segment_index >= segment_count(duration_ms, DEFAULT_HLS_SEGMENT_SECONDS) {
            return Err(DeliveryError::SegmentNotFound);
        }

        let session = self.session(key, spec)?;
        let seg_path = session.dir.join(format!("seg_{segment_index:05}.m4s"));
        if let Some(bytes) = read_ready_file(&seg_path).await {
            return Ok(bytes);
        }

        let mut run_sub = {
            let mut active = session.active.lock().await;
            if let Some(bytes) = read_ready_file(&seg_path).await {
                return Ok(bytes);
            }

            let reusable = active.as_ref().is_some_and(|existing| {
                existing.run.state() != HlsRunState::Failed
                    && existing.start_segment <= segment_index
                    && segment_index
                        <= existing
                            .last_served
                            .saturating_add(HLS_REUSE_WINDOW_SEGMENTS)
            });

            if reusable {
                let existing = active.as_mut().expect("reusable checked");
                existing.last_served = existing.last_served.max(segment_index);
                existing.run.subscribe()
            } else {
                // Wait for previous run to exit so the ffmpeg permit is freed first.
                stop_run(active.take()).await;

                let input = open_input().await?;
                let run_id = Uuid::now_v7();
                let writes_init = segment_index == 0
                    || read_ready_file(&session.dir.join("init.mp4"))
                        .await
                        .is_none();
                let init_filename = if writes_init {
                    "init.mp4".to_owned()
                } else {
                    format!("init_{run_id}.mp4")
                };
                let run = segmenter
                    .start_hls(
                        input,
                        HlsSegmentRequest {
                            spec,
                            start_segment: segment_index,
                            segment_duration_seconds: DEFAULT_HLS_SEGMENT_SECONDS,
                            output_dir: session.dir.clone(),
                            init_filename,
                            playlist_filename: format!("run_{run_id}.m3u8"),
                        },
                    )
                    .await?;
                let sub = run.subscribe();
                *active = Some(ActiveHlsRun {
                    start_segment: segment_index,
                    last_served: segment_index,
                    writes_init,
                    run,
                });
                sub
            }
        };

        let bytes = wait_for_file(&seg_path, &mut run_sub).await?;
        session.touch(self.clock.now());
        Ok(bytes)
    }
}

async fn stop_run(active: Option<ActiveHlsRun>) {
    if let Some(run_holder) = active {
        let mut sub = run_holder.run.subscribe();
        drop(run_holder);
        while sub.changed().await.is_ok() {}
    }
}

struct ActiveHlsRun {
    start_segment: u32,
    last_served: u32,
    writes_init: bool,
    run: HlsSegmentRun,
}

struct HlsSession {
    dir: PathBuf,
    last_used: Mutex<DateTime<Utc>>,
    active: AsyncMutex<Option<ActiveHlsRun>>,
}

impl HlsSession {
    fn new(dir: PathBuf, now: DateTime<Utc>) -> Self {
        Self {
            dir,
            last_used: Mutex::new(now),
            active: AsyncMutex::new(None),
        }
    }

    fn last_used(&self) -> DateTime<Utc> {
        *self.last_used.lock()
    }

    fn touch(&self, now: DateTime<Utc>) {
        *self.last_used.lock() = now;
    }
}

impl Drop for HlsSession {
    fn drop(&mut self) {
        let dir = std::mem::take(&mut self.dir);
        let active = self.active.get_mut().take();
        if let Ok(handle) = tokio::runtime::Handle::try_current() {
            handle.spawn(async move {
                if let Some(run_holder) = active {
                    let mut sub = run_holder.run.subscribe();
                    drop(run_holder);
                    while sub.changed().await.is_ok() {}
                }
                let _ = tokio::fs::remove_dir_all(&dir).await;
            });
        } else {
            drop(active);
            let _ = std::fs::remove_dir_all(&dir);
        }
    }
}

async fn read_ready_file(path: &Path) -> Option<Vec<u8>> {
    let meta = tokio::fs::metadata(path).await.ok()?;
    if meta.len() == 0 {
        return None;
    }
    tokio::fs::read(path).await.ok()
}

async fn wait_for_file(
    path: &Path,
    run_sub: &mut tokio::sync::watch::Receiver<HlsRunState>,
) -> Result<Vec<u8>, DeliveryError> {
    let deadline = tokio::time::Instant::now() + HLS_WAIT_TIMEOUT;
    loop {
        if let Some(bytes) = read_ready_file(path).await {
            return Ok(bytes);
        }
        let run_state = *run_sub.borrow_and_update();
        match run_state {
            HlsRunState::Failed => return Err(DeliveryError::Conversion),
            HlsRunState::Complete => {
                return read_ready_file(path)
                    .await
                    .ok_or(DeliveryError::SegmentNotFound);
            }
            HlsRunState::Running => {}
        }

        let now = tokio::time::Instant::now();
        if now >= deadline {
            return Err(DeliveryError::Conversion);
        }
        let step = (deadline - now).min(HLS_POLL_INTERVAL);
        tokio::select! {
            _ = tokio::time::sleep(step) => {}
            _ = run_sub.changed() => {}
        }
    }
}

#[cfg(test)]
mod tests {
    use std::path::PathBuf;
    use std::process::Command;

    use super::*;
    use crate::library::domain::SourceIdentity;
    use crate::playback::{
        AudioCodec, Container, PlaybackSource, SourceKey,
        media::{Converter, FfmpegConverter},
    };

    fn test_dir(name: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!("whio-hls-test-{name}-{}", Uuid::now_v7()));
        std::fs::create_dir_all(&dir).unwrap();
        dir
    }

    fn source_key(id: &str) -> SourceKey {
        let identity = SourceIdentity::new(
            crate::library::domain::ProviderId::new("youtube_music".to_owned()).unwrap(),
            crate::library::domain::SourceScope::Global,
            id.to_owned(),
        )
        .unwrap();
        SourceKey::new(&PlaybackSource::from_identity(identity).unwrap())
    }

    fn generate_sine_flac(dir: &Path, seconds: u32) -> PathBuf {
        let path = dir.join("sine.flac");
        let status = Command::new("ffmpeg")
            .args([
                "-nostdin",
                "-v",
                "error",
                "-f",
                "lavfi",
                "-i",
                &format!("sine=frequency=440:duration={seconds}"),
                "-y",
            ])
            .arg(&path)
            .status()
            .unwrap();
        assert!(status.success(), "ffmpeg sine generation failed");
        path
    }

    #[test]
    fn vod_playlist_has_exact_durations_and_uris() {
        let playlist = build_vod_playlist(10_500, 4, "getTranscodeStream?segment=init", |i| {
            format!("getTranscodeStream?segment={i}")
        });
        assert!(playlist.contains("#EXT-X-VERSION:7\n"));
        assert!(playlist.contains("#EXT-X-TARGETDURATION:4\n"));
        assert!(playlist.contains("#EXT-X-PLAYLIST-TYPE:VOD\n"));
        assert!(playlist.contains("#EXT-X-MAP:URI=\"getTranscodeStream?segment=init\"\n"));
        assert!(playlist.contains("#EXTINF:4.000,\ngetTranscodeStream?segment=0\n"));
        assert!(playlist.contains("#EXTINF:4.000,\ngetTranscodeStream?segment=1\n"));
        assert!(playlist.contains("#EXTINF:2.500,\ngetTranscodeStream?segment=2\n"));
        assert!(playlist.ends_with("#EXT-X-ENDLIST\n"));
    }

    #[tokio::test]
    async fn real_ffmpeg_hls_generates_aac_init_segments_and_supports_seek_reanchor() {
        let dir = test_dir("aac-seek");
        let src = generate_sine_flac(&dir, 10);
        let converter = FfmpegConverter::probe(PathBuf::from("ffmpeg"), 2).await;
        assert!(converter.available(), "ffmpeg is required for HLS tests");
        let segmenter = converter.hls_segmenter();
        let manager = HlsManager::new(dir.clone(), Duration::from_secs(60));
        let key = source_key("hls-aac-test");
        let spec = TranscodeSpec::new(Container::Mp4, AudioCodec::Aac, Some(128));

        let init = manager
            .serve_init(&key, spec, segmenter.as_ref(), || {
                let p = src.clone();
                async move { Ok(ConversionInput::Path(p)) }
            })
            .await
            .unwrap();
        assert!(init.windows(4).any(|w| w == b"ftyp"));
        assert!(init.windows(4).any(|w| w == b"moov"));

        let seg0 = manager
            .serve_segment(&key, spec, 10_000, 0, segmenter.as_ref(), || {
                let p = src.clone();
                async move { Ok(ConversionInput::Path(p)) }
            })
            .await
            .unwrap();
        assert!(seg0.windows(4).any(|w| w == b"moof"));
        assert!(seg0.windows(4).any(|w| w == b"mdat"));

        // Re-anchor with a distant seek to segment 2 (8s..10s) on a fresh session to
        // verify -ss + -start_number + -output_ts_offset directly.
        let key2 = source_key("hls-aac-seek-test");
        let seg2 = manager
            .serve_segment(&key2, spec, 10_000, 2, segmenter.as_ref(), || {
                let p = src.clone();
                async move { Ok(ConversionInput::Path(p)) }
            })
            .await
            .unwrap();
        assert!(seg2.windows(4).any(|w| w == b"moof"));
        assert!(seg2.windows(4).any(|w| w == b"mdat"));

        drop(manager);
        tokio::time::sleep(Duration::from_millis(150)).await;
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[tokio::test]
    async fn real_ffmpeg_hls_supports_lossless_alac() {
        let dir = test_dir("alac");
        let src = generate_sine_flac(&dir, 6);
        let converter = FfmpegConverter::probe(PathBuf::from("ffmpeg"), 2).await;
        assert!(converter.available(), "ffmpeg is required for HLS tests");
        let segmenter = converter.hls_segmenter();
        let manager = HlsManager::new(dir.clone(), Duration::from_secs(60));
        let key = source_key("hls-alac-test");
        let spec = TranscodeSpec::new(Container::Mp4, AudioCodec::Alac, None);

        let init = manager
            .serve_init(&key, spec, segmenter.as_ref(), || {
                let p = src.clone();
                async move { Ok(ConversionInput::Path(p)) }
            })
            .await
            .unwrap();
        assert!(init.windows(4).any(|w| w == b"alac"));

        let seg0 = manager
            .serve_segment(&key, spec, 6_000, 0, segmenter.as_ref(), || {
                let p = src.clone();
                async move { Ok(ConversionInput::Path(p)) }
            })
            .await
            .unwrap();
        assert!(seg0.windows(4).any(|w| w == b"moof"));
        assert!(seg0.windows(4).any(|w| w == b"mdat"));

        drop(manager);
        tokio::time::sleep(Duration::from_millis(150)).await;
        let _ = std::fs::remove_dir_all(&dir);
    }
}
