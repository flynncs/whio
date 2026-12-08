use std::{path::PathBuf, process::Stdio, sync::Arc};

use async_trait::async_trait;
use bytes::Bytes;
use tokio::{
    io::{AsyncReadExt, AsyncWriteExt},
    process::{Child, ChildStderr, ChildStdin, ChildStdout, Command},
    sync::{Notify, OwnedSemaphorePermit, Semaphore, mpsc},
};
use tokio_stream::{StreamExt, wrappers::ReceiverStream};
use tracing::Instrument;

use crate::features::playback::{
    AudioCodec, Container, DeliveryError, Representation, TranscodeSpec,
    transcode::{
        DEFAULT_AAC_BITRATE_KBPS, DEFAULT_MP3_BITRATE_KBPS, DEFAULT_OPUS_BITRATE_KBPS,
        DEFAULT_VORBIS_BITRATE_KBPS,
    },
};

use super::MediaFetchError;
use super::ports::{ConversionByteStream, ConversionInput, ConversionTarget, Converter, MediaBody};

pub const DEFAULT_FFMPEG_MAX_CONVERSIONS: usize = 4;
pub(super) const READ_CHUNK_BYTES: usize = 64 * 1024;
const STDERR_TAIL_BYTES: usize = 4 * 1024;
pub(super) const OUTPUT_QUEUE_CHUNKS: usize = 4;
const REDACTED: &str = "<redacted>";

pub struct FfmpegConverter {
    binary: PathBuf,
    work_dir: PathBuf,
    available: bool,
    conversions: Arc<Semaphore>,
    #[cfg(test)]
    stdout_eof: Option<Arc<Notify>>,
}

impl FfmpegConverter {
    pub async fn probe(binary: PathBuf, max_conversions: usize) -> Self {
        let available = Command::new(&binary)
            .arg("-version")
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .status()
            .await
            .map(|status| status.success())
            .unwrap_or(false);
        if !available {
            tracing::warn!("ffmpeg is not available; converted playback will fail");
        }

        Self {
            binary,
            work_dir: std::env::temp_dir(),
            available,
            conversions: Arc::new(Semaphore::new(max_conversions.max(1))),
            #[cfg(test)]
            stdout_eof: None,
        }
    }

    pub fn with_work_dir(mut self, work_dir: PathBuf) -> Self {
        self.work_dir = work_dir;
        self
    }

    pub fn hls_segmenter(&self) -> Arc<super::ffmpeg_hls::FfmpegHlsSegmenter> {
        Arc::new(super::ffmpeg_hls::FfmpegHlsSegmenter::new(
            self.binary.clone(),
            self.available,
            Arc::clone(&self.conversions),
        ))
    }
}

#[async_trait]
impl Converter for FfmpegConverter {
    fn available(&self) -> bool {
        self.available
    }

    #[tracing::instrument(skip_all, fields(representation = ?target.representation))]
    async fn start(
        &self,
        input: ConversionInput,
        target: ConversionTarget,
    ) -> Result<MediaBody, DeliveryError> {
        if !self.available {
            return Err(DeliveryError::ConversionUnavailable);
        }
        let permit = self
            .conversions
            .clone()
            .try_acquire_owned()
            .map_err(|_| DeliveryError::Overloaded)?;

        let Representation::Transcoded(spec) = target.representation else {
            unreachable!("the converter only receives converted representations")
        };
        if spec.container == Container::Mp4 {
            return super::ffmpeg_mp4::start_faststart_mp4(
                &self.binary,
                &self.work_dir,
                input,
                target,
                spec,
                permit,
            );
        }

        let mut child = match self.spawn(&input, target, spec) {
            Ok(child) => child,
            Err(error) => {
                log_failure(target.representation, None, &error.to_string());
                return Err(DeliveryError::Conversion);
            }
        };
        let stdin = child.stdin.take().expect("stdin is piped");
        let stdout = child.stdout.take().expect("stdout is piped");
        let stderr = child.stderr.take().expect("stderr is piped");

        let (sender, receiver) = mpsc::channel(OUTPUT_QUEUE_CHUNKS);
        let cancel = Arc::new(Notify::new());
        let representation = target.representation;
        let feeder_input = match input {
            ConversionInput::Stream(stream) => Some(stream),
            ConversionInput::Path(_) => None,
        };
        let span =
            tracing::info_span!("playback_conversion_body", representation = ?representation);
        tokio::spawn(
            supervise(ConversionProcess {
                child,
                stdin,
                input: feeder_input,
                stdout,
                stderr,
                sender,
                cancel: Arc::clone(&cancel),
                representation,
                #[cfg(test)]
                stdout_eof: self.stdout_eof.clone(),
                _permit: permit,
            })
            .instrument(span),
        );

        Ok(conversion_body(receiver, cancel))
    }
}

pub(super) fn conversion_body(
    receiver: mpsc::Receiver<Result<Bytes, MediaFetchError>>,
    cancel: Arc<Notify>,
) -> MediaBody {
    MediaBody {
        content_length: None,
        chunks: Box::pin(ConversionStream {
            inner: ReceiverStream::new(receiver),
            cancel,
        }),
    }
}

pub(super) fn apply_common_ffmpeg_args(
    command: &mut Command,
    input: &ConversionInput,
    target: ConversionTarget,
    spec: TranscodeSpec,
) {
    let offset = target.time_offset_seconds.filter(|seconds| *seconds > 0);
    command.args(["-nostdin", "-v", "error"]);
    match input {
        ConversionInput::Stream(_) => {
            command.args(["-i", "pipe:0"]);
            if let Some(seconds) = offset {
                command.args(["-ss", &seconds.to_string()]);
            }
        }
        ConversionInput::Path(path) => {
            if let Some(seconds) = offset {
                command.args(["-ss", &seconds.to_string()]);
            }
            command.arg("-i").arg(path);
        }
    }
    command.args(["-map", "0:a:0", "-vn"]);
    if spec.codec != AudioCodec::Copy {
        if let Some(channels) = spec.max_channels {
            command.args(["-ac", &channels.to_string()]);
        }
        if let Some(rate) = spec.sample_rate_hz {
            command.args(["-ar", &rate.to_string()]);
        }
    }
    match spec.codec {
        AudioCodec::Copy => {
            command.args(["-c:a", "copy"]);
        }
        AudioCodec::Aac => {
            let kbps = spec.bitrate_kbps.unwrap_or(DEFAULT_AAC_BITRATE_KBPS);
            command.args(["-c:a", "aac", "-b:a", &format!("{kbps}k")]);
            if target.rate_constrained {
                command.args([
                    "-maxrate",
                    &format!("{kbps}k"),
                    "-bufsize",
                    &format!("{}k", kbps.saturating_mul(2)),
                ]);
            }
        }
        AudioCodec::Mp3 => {
            let kbps = spec.bitrate_kbps.unwrap_or(DEFAULT_MP3_BITRATE_KBPS);
            command.args(["-c:a", "libmp3lame", "-b:a", &format!("{kbps}k")]);
            if target.rate_constrained {
                command.args([
                    "-maxrate",
                    &format!("{kbps}k"),
                    "-bufsize",
                    &format!("{}k", kbps.saturating_mul(2)),
                ]);
            }
        }
        AudioCodec::Opus => {
            let kbps = spec.bitrate_kbps.unwrap_or(DEFAULT_OPUS_BITRATE_KBPS);
            command.args(["-c:a", "libopus", "-b:a", &format!("{kbps}k")]);
            if target.rate_constrained {
                command.args(["-vbr", "off"]);
            }
        }
        AudioCodec::Vorbis => {
            let kbps = spec.bitrate_kbps.unwrap_or(DEFAULT_VORBIS_BITRATE_KBPS);
            command.args(["-c:a", "libvorbis", "-b:a", &format!("{kbps}k")]);
        }
        AudioCodec::Flac => {
            command.args(["-c:a", "flac"]);
        }
        AudioCodec::Alac => {
            command.args(["-c:a", "alac"]);
        }
    }
}

impl FfmpegConverter {
    fn spawn(
        &self,
        input: &ConversionInput,
        target: ConversionTarget,
        spec: TranscodeSpec,
    ) -> std::io::Result<Child> {
        let mut command = Command::new(&self.binary);
        apply_common_ffmpeg_args(&mut command, input, target, spec);
        let container_format = match spec.container {
            Container::Adts => "adts",
            Container::Mp3 => "mp3",
            Container::Ogg => "ogg",
            Container::Flac => "flac",
            Container::Mp4 => unreachable!("Container::Mp4 uses ffmpeg_mp4"),
        };
        command.args(["-f", container_format, "pipe:1"]);
        command
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .kill_on_drop(true);

        command.spawn()
    }
}

struct ConversionStream {
    inner: ReceiverStream<Result<Bytes, MediaFetchError>>,
    cancel: Arc<Notify>,
}

impl Drop for ConversionStream {
    fn drop(&mut self) {
        self.cancel.notify_one();
    }
}

impl tokio_stream::Stream for ConversionStream {
    type Item = Result<Bytes, MediaFetchError>;

    fn poll_next(
        self: std::pin::Pin<&mut Self>,
        cx: &mut std::task::Context<'_>,
    ) -> std::task::Poll<Option<Self::Item>> {
        std::pin::Pin::new(&mut self.get_mut().inner).poll_next(cx)
    }
}

struct ConversionProcess {
    child: Child,
    stdin: ChildStdin,
    input: Option<ConversionByteStream>,
    stdout: ChildStdout,
    stderr: ChildStderr,
    sender: mpsc::Sender<Result<Bytes, MediaFetchError>>,
    cancel: Arc<Notify>,
    representation: Representation,
    #[cfg(test)]
    stdout_eof: Option<Arc<Notify>>,
    _permit: OwnedSemaphorePermit,
}

async fn supervise(process: ConversionProcess) {
    let ConversionProcess {
        mut child,
        stdin,
        input,
        mut stdout,
        stderr,
        sender,
        cancel,
        representation,
        #[cfg(test)]
        stdout_eof,
        _permit,
    } = process;

    let stderr_task = tokio::spawn(drain_stderr(stderr));
    let (feeder_updates, mut feeder_events) = mpsc::channel(1);
    let feeder = tokio::spawn(async move {
        let result = feed_stdin(stdin, input).await;
        let _ = feeder_updates.send(result).await;
    });

    let mut feeder_error: Option<FeederError> = None;
    let mut read_error: Option<std::io::Error> = None;
    let mut abandoned = false;
    let mut stdout_done = false;
    let mut feeder_done = false;
    let mut status: Option<std::io::Result<std::process::ExitStatus>> = None;

    let mut buffer = vec![0u8; READ_CHUNK_BYTES];
    loop {
        if stdout_done && feeder_done && status.is_some() {
            break;
        }
        tokio::select! {
            _ = cancel.notified() => {
                abandoned = true;
                break;
            }
            event = feeder_events.recv(), if !feeder_done => {
                match event {
                    Some(Err(error)) => {
                        feeder_error = Some(error);
                        break;
                    }
                    Some(Ok(())) | None => {
                        feeder_done = true;
                    }
                }
            }
            read = stdout.read(&mut buffer), if !stdout_done => {
                match read {
                    Ok(0) => {
                        stdout_done = true;
                        #[cfg(test)]
                        if let Some(signal) = &stdout_eof {
                            signal.notify_one();
                        }
                    }
                    Ok(count) => {
                        if sender
                            .send(Ok(Bytes::copy_from_slice(&buffer[..count])))
                            .await
                            .is_err()
                        {
                            abandoned = true;
                            break;
                        }
                    }
                    Err(error) => {
                        read_error = Some(error);
                        break;
                    }
                }
            }
            result = child.wait(), if status.is_none() => {
                let failed = result
                    .as_ref()
                    .map(|status| !status.success())
                    .unwrap_or(true);
                status = Some(result);
                if failed {
                    break;
                }
            }
        }
    }

    let waited = status.is_some();
    feeder.abort();
    let _ = feeder.await;

    let child_status = match status {
        Some(result) => result,
        None => {
            let _ = child.start_kill();
            child.wait().await
        }
    };
    let stderr = stderr_task.await.unwrap_or_default();

    if abandoned {
        return;
    }

    let outcome = conversion_outcome(
        feeder_error.as_ref(),
        read_error.as_ref(),
        waited,
        &child_status,
        &stderr,
    );
    if outcome.failed {
        log_failure(representation, outcome.code, &outcome.detail);
        let _ = sender.send(Err(MediaFetchError::Conversion)).await;
    }
}

pub(super) struct ConversionOutcome {
    pub(super) failed: bool,
    pub(super) code: Option<i32>,
    pub(super) detail: String,
}

pub(super) fn conversion_outcome(
    feeder_error: Option<&FeederError>,
    read_error: Option<&std::io::Error>,
    waited: bool,
    child_status: &std::io::Result<std::process::ExitStatus>,
    stderr: &StderrCapture,
) -> ConversionOutcome {
    let code = child_status.as_ref().ok().and_then(|status| status.code());
    let exited_failed = child_status
        .as_ref()
        .map(|status| !status.success())
        .unwrap_or(true);
    let killed = !waited && stopped_by_supervisor(child_status);
    let detail = if exited_failed && !killed {
        sanitize_capture(stderr)
    } else if let Some(error) = feeder_error {
        feeder_detail(error)
    } else if let Some(error) = read_error {
        sanitize(&error.to_string())
    } else {
        sanitize_capture(stderr)
    };

    ConversionOutcome {
        failed: feeder_error.is_some() || read_error.is_some() || exited_failed,
        code,
        detail,
    }
}

pub(super) fn feeder_detail(error: &FeederError) -> String {
    match error {
        FeederError::Input => "source input failed".to_owned(),
        FeederError::Write(error) | FeederError::Shutdown(error) => sanitize(&error.to_string()),
    }
}

#[derive(Debug)]
pub(super) enum FeederError {
    Input,
    Write(std::io::Error),
    Shutdown(std::io::Error),
}

pub(super) async fn feed_stdin(
    stdin: ChildStdin,
    input: Option<ConversionByteStream>,
) -> Result<(), FeederError> {
    let Some(mut stream) = input else {
        return Ok(());
    };
    let mut stdin = stdin;
    while let Some(chunk) = stream.next().await {
        let bytes = chunk.map_err(|_| FeederError::Input)?;
        stdin.write_all(&bytes).await.map_err(FeederError::Write)?;
    }
    stdin.shutdown().await.map_err(FeederError::Shutdown)
}

#[derive(Default)]
pub(super) struct StderrCapture {
    text: String,
    truncated: bool,
}

pub(super) async fn drain_stderr(stderr: ChildStderr) -> StderrCapture {
    let mut stderr = stderr;
    let mut collected = Vec::new();
    let mut truncated = false;
    let mut buffer = [0u8; 512];
    loop {
        match stderr.read(&mut buffer).await {
            Ok(0) | Err(_) => break,
            Ok(count) => {
                collected.extend_from_slice(&buffer[..count]);
                if collected.len() > STDERR_TAIL_BYTES {
                    let excess = collected.len() - STDERR_TAIL_BYTES;
                    collected.drain(..excess);
                    truncated = true;
                }
            }
        }
    }

    StderrCapture {
        text: String::from_utf8_lossy(&collected).trim().to_owned(),
        truncated,
    }
}

pub(super) fn log_failure(representation: Representation, code: Option<i32>, detail: &str) {
    tracing::error!(
        representation = ?representation,
        code,
        detail = %detail,
        "playback conversion failed"
    );
}

pub(super) fn sanitize_capture(capture: &StderrCapture) -> String {
    if capture.truncated {
        return REDACTED.to_owned();
    }
    sanitize(&capture.text)
}

#[cfg(unix)]
fn stopped_by_supervisor(status: &std::io::Result<std::process::ExitStatus>) -> bool {
    use std::os::unix::process::ExitStatusExt;

    const SIGKILL: i32 = 9;

    matches!(status, Ok(status) if status.signal() == Some(SIGKILL))
}

#[cfg(not(unix))]
fn stopped_by_supervisor(_status: &std::io::Result<std::process::ExitStatus>) -> bool {
    false
}

pub(super) fn sanitize(detail: &str) -> String {
    let detail = detail.trim();
    if detail.is_empty() {
        return String::new();
    }
    if detail.contains('/') || detail.contains('\\') || detail.contains('@') {
        REDACTED.to_owned()
    } else {
        detail.to_owned()
    }
}

#[cfg(test)]
mod tests {
    use std::{
        path::PathBuf,
        sync::{Arc, Mutex as StdMutex, OnceLock},
        time::Duration,
    };

    use tokio_stream::StreamExt;
    use tracing::field::{Field, Visit};
    use tracing_subscriber::{Layer, layer::SubscriberExt};

    use super::*;
    #[cfg(unix)]
    use crate::features::playback::media::ports::MediaByteStream;
    use crate::features::playback::{AudioCodec, Container, Representation, TranscodeSpec};

    #[derive(Clone)]
    struct LogCapture {
        entries: Arc<StdMutex<Vec<String>>>,
        recorded: Arc<Notify>,
    }

    impl LogCapture {
        fn new() -> Self {
            Self {
                entries: Arc::new(StdMutex::new(Vec::new())),
                recorded: Arc::new(Notify::new()),
            }
        }

        fn clear(&self) {
            self.entries.lock().unwrap().clear();
        }

        fn entries(&self) -> Vec<String> {
            self.entries.lock().unwrap().clone()
        }

        fn matching(&self, needle: &str) -> Vec<String> {
            self.entries()
                .into_iter()
                .filter(|entry| entry.contains(needle))
                .collect()
        }

        async fn recorded(&self, needle: &str) {
            tokio::time::timeout(Duration::from_secs(10), async {
                loop {
                    let notified = self.recorded.notified();
                    if !self.matching(needle).is_empty() {
                        return;
                    }
                    notified.await;
                }
            })
            .await
            .expect("the conversion failure must be logged");
        }
    }

    fn capture() -> &'static LogCapture {
        static CAPTURE: OnceLock<LogCapture> = OnceLock::new();
        CAPTURE.get_or_init(|| {
            let capture = LogCapture::new();
            let subscriber = tracing_subscriber::registry().with(capture.clone());
            tracing::subscriber::set_global_default(subscriber)
                .expect("the log capture is installed once");
            capture
        })
    }

    async fn capture_logs() -> (tokio::sync::MutexGuard<'static, ()>, &'static LogCapture) {
        static LOCK: OnceLock<tokio::sync::Mutex<()>> = OnceLock::new();
        let guard = LOCK
            .get_or_init(|| tokio::sync::Mutex::new(()))
            .lock()
            .await;
        let capture = capture();
        capture.clear();
        (guard, capture)
    }

    struct FieldVisitor {
        entries: Vec<String>,
    }

    impl Visit for FieldVisitor {
        fn record_debug(&mut self, field: &Field, value: &dyn std::fmt::Debug) {
            self.entries.push(format!("{}={:?}", field.name(), value));
        }
    }

    impl<S: tracing::Subscriber> Layer<S> for LogCapture {
        fn on_event(
            &self,
            event: &tracing::Event<'_>,
            _context: tracing_subscriber::layer::Context<'_, S>,
        ) {
            let mut visitor = FieldVisitor {
                entries: Vec::new(),
            };
            event.record(&mut visitor);
            self.entries.lock().unwrap().push(format!(
                "{} {}",
                event.metadata().level(),
                visitor.entries.join(" ")
            ));
            self.recorded.notify_one();
        }
    }

    fn fixture(name: &str) -> PathBuf {
        PathBuf::from(env!("CARGO_MANIFEST_DIR"))
            .join("../library/tests/fixtures")
            .join(name)
    }

    fn probe_stderr(path: &std::path::Path) -> String {
        let output = std::process::Command::new("ffmpeg")
            .args(["-nostdin", "-hide_banner", "-i"])
            .arg(path)
            .args(["-f", "null", "-"])
            .output()
            .unwrap();
        String::from_utf8_lossy(&output.stderr).into_owned()
    }

    fn duration_seconds(path: &std::path::Path) -> f64 {
        let text = probe_stderr(path);
        if let Some(seconds) = text
            .lines()
            .find_map(|line| line.split("Duration: ").nth(1))
            .and_then(|rest| rest.split(',').next())
            .filter(|time| !time.trim().eq_ignore_ascii_case("N/A"))
            .and_then(parse_ffmpeg_timestamp)
        {
            return seconds;
        }
        text.lines()
            .rev()
            .find_map(|line| line.split("time=").nth(1))
            .and_then(|rest| rest.split_whitespace().next())
            .and_then(parse_ffmpeg_timestamp)
            .expect("ffmpeg reports a duration")
    }

    fn parse_ffmpeg_timestamp(time: &str) -> Option<f64> {
        let mut parts = time.trim().split(':');
        let hours: f64 = parts.next()?.parse().ok()?;
        let minutes: f64 = parts.next()?.parse().ok()?;
        let seconds: f64 = parts.next()?.parse().ok()?;
        Some(hours * 3600.0 + minutes * 60.0 + seconds)
    }

    async fn collect(body: MediaBody) -> Result<Vec<u8>, MediaFetchError> {
        let mut stream = body.chunks;
        let mut collected = Vec::new();
        tokio::time::timeout(HANG_GUARD, async {
            while let Some(chunk) = stream.next().await {
                collected.extend_from_slice(&chunk?);
            }
            Ok(())
        })
        .await
        .expect("the conversion body must finish")?;
        Ok(collected)
    }

    const HANG_GUARD: Duration = Duration::from_secs(10);

    #[cfg(unix)]
    async fn next_chunk(stream: &mut MediaByteStream) -> Bytes {
        tokio::time::timeout(HANG_GUARD, stream.next())
            .await
            .expect("the conversion must emit a chunk")
            .expect("the conversion must not end")
            .expect("the chunk must not be an error")
    }

    #[cfg(unix)]
    async fn on_thread<T: Send + 'static>(
        what: &'static str,
        work: impl FnOnce() -> T + Send + 'static,
    ) -> T {
        let (sender, receiver) = tokio::sync::oneshot::channel();
        std::thread::spawn(move || {
            let _ = sender.send(work());
        });
        tokio::time::timeout(HANG_GUARD, receiver)
            .await
            .unwrap_or_else(|_| panic!("{what} did not finish"))
            .unwrap_or_else(|_| panic!("{what} panicked"))
    }

    async fn installed(limit: usize) -> FfmpegConverter {
        let converter = FfmpegConverter::probe(PathBuf::from("ffmpeg"), limit).await;
        assert!(
            converter.available(),
            "ffmpeg must be installed to run the adapter test"
        );
        converter
    }

    fn target_spec(spec: TranscodeSpec) -> ConversionTarget {
        ConversionTarget::new(Representation::Transcoded(spec))
    }

    fn aac_encode_target(bitrate_kbps: u32) -> ConversionTarget {
        target_spec(TranscodeSpec::aac_encode(bitrate_kbps))
    }

    fn aac_copy_target() -> ConversionTarget {
        target_spec(TranscodeSpec::aac_copy())
    }

    async fn convert_to_file(source: &std::path::Path, spec: TranscodeSpec) -> PathBuf {
        let converter = installed(2).await;
        let body = converter
            .start(
                ConversionInput::Path(source.to_path_buf()),
                target_spec(spec),
            )
            .await
            .unwrap();
        let ext = spec.container.suffix();
        let output = std::env::temp_dir().join(format!("whio-l41-{}.{ext}", uuid::Uuid::now_v7()));
        tokio::fs::write(&output, collect(body).await.unwrap())
            .await
            .unwrap();
        output
    }

    #[tokio::test]
    async fn a_real_ffmpeg_repackages_an_aac_source_without_re_encoding() {
        let source = fixture("aac.m4a");
        let output = convert_to_file(&source, TranscodeSpec::aac_copy()).await;

        let expected = duration_seconds(&source);
        let actual = duration_seconds(&output);
        assert!((expected - actual).abs() < 0.1, "{expected} vs {actual}");

        tokio::fs::remove_file(output).await.unwrap();
    }

    #[tokio::test]
    async fn a_real_ffmpeg_encodes_a_lossless_source_to_adts() {
        let source = fixture("lossless.flac");
        let output = convert_to_file(&source, TranscodeSpec::aac_encode(256)).await;

        let expected = duration_seconds(&source);
        let actual = duration_seconds(&output);
        assert!((expected - actual).abs() < 0.1, "{expected} vs {actual}");

        tokio::fs::remove_file(output).await.unwrap();
    }

    fn assert_faststart_non_fragmented_mp4(path: &std::path::Path) {
        let bytes = std::fs::read(path).unwrap();
        let mut offset = 0usize;
        let mut boxes = Vec::new();
        while offset + 8 <= bytes.len() {
            let size32 = u32::from_be_bytes(bytes[offset..offset + 4].try_into().unwrap()) as u64;
            let fourcc = std::str::from_utf8(&bytes[offset + 4..offset + 8])
                .unwrap_or("????")
                .to_owned();
            let size = if size32 == 1 && offset + 16 <= bytes.len() {
                u64::from_be_bytes(bytes[offset + 8..offset + 16].try_into().unwrap()) as usize
            } else if size32 == 0 {
                bytes.len() - offset
            } else {
                size32 as usize
            };
            assert!(size >= 8, "invalid mp4 box size {size} at {offset}");
            boxes.push(fourcc);
            offset = offset.saturating_add(size);
        }
        assert_eq!(offset, bytes.len(), "truncated mp4 boxes: {boxes:?}");
        let moov = boxes.iter().position(|b| b == "moov");
        let mdat = boxes.iter().position(|b| b == "mdat");
        assert!(moov.is_some(), "missing moov box: {boxes:?}");
        assert!(mdat.is_some(), "missing mdat box: {boxes:?}");
        assert!(
            moov.unwrap() < mdat.unwrap(),
            "moov must precede mdat: {boxes:?}"
        );
        assert!(
            !boxes.iter().any(|b| b == "moof"),
            "unexpected moof fragment: {boxes:?}"
        );
    }

    #[tokio::test]
    async fn a_real_ffmpeg_encodes_a_lossless_source_to_faststart_mp4_aac() {
        let source = fixture("lossless.flac");
        let output = convert_to_file(
            &source,
            TranscodeSpec::new(Container::Mp4, AudioCodec::Aac, Some(256)),
        )
        .await;

        assert_faststart_non_fragmented_mp4(&output);
        let expected = duration_seconds(&source);
        let actual = duration_seconds(&output);
        assert!((expected - actual).abs() < 0.1, "{expected} vs {actual}");

        tokio::fs::remove_file(output).await.unwrap();
    }

    #[tokio::test]
    async fn a_real_ffmpeg_remuxes_aac_to_faststart_mp4() {
        let source = fixture("aac.m4a");
        let output = convert_to_file(&source, TranscodeSpec::mp4_copy()).await;

        assert_faststart_non_fragmented_mp4(&output);
        let expected = duration_seconds(&source);
        let actual = duration_seconds(&output);
        assert!((expected - actual).abs() < 0.1, "{expected} vs {actual}");

        tokio::fs::remove_file(output).await.unwrap();
    }

    #[tokio::test]
    async fn a_real_ffmpeg_encodes_a_lossless_source_to_mp3() {
        let source = fixture("lossless.flac");
        let output = convert_to_file(
            &source,
            TranscodeSpec::new(Container::Mp3, AudioCodec::Mp3, Some(320)),
        )
        .await;

        let expected = duration_seconds(&source);
        let actual = duration_seconds(&output);
        assert!((expected - actual).abs() < 0.1, "{expected} vs {actual}");

        tokio::fs::remove_file(output).await.unwrap();
    }

    #[tokio::test]
    async fn a_real_ffmpeg_encodes_a_lossless_source_to_ogg_opus() {
        let source = fixture("lossless.flac");
        let output = convert_to_file(
            &source,
            TranscodeSpec::new(Container::Ogg, AudioCodec::Opus, Some(160)),
        )
        .await;

        let expected = duration_seconds(&source);
        let actual = duration_seconds(&output);
        assert!((expected - actual).abs() < 0.1, "{expected} vs {actual}");

        tokio::fs::remove_file(output).await.unwrap();
    }

    #[tokio::test]
    async fn a_real_ffmpeg_encodes_a_lossless_source_to_faststart_mp4_alac() {
        let source = fixture("lossless.flac");
        let output = convert_to_file(
            &source,
            TranscodeSpec::new(Container::Mp4, AudioCodec::Alac, None),
        )
        .await;

        assert_faststart_non_fragmented_mp4(&output);
        let stderr = probe_stderr(&output);
        assert!(stderr.contains("Audio: alac"), "{stderr}");
        let expected = duration_seconds(&source);
        let actual = duration_seconds(&output);
        assert!((expected - actual).abs() < 0.1, "{expected} vs {actual}");

        tokio::fs::remove_file(output).await.unwrap();
    }

    #[tokio::test]
    async fn a_real_ffmpeg_encodes_a_lossless_source_to_flac() {
        let source = fixture("lossless.flac");
        let output = convert_to_file(
            &source,
            TranscodeSpec::new(Container::Flac, AudioCodec::Flac, None),
        )
        .await;

        let stderr = probe_stderr(&output);
        assert!(stderr.contains("Audio: flac"), "{stderr}");
        let expected = duration_seconds(&source);
        let actual = duration_seconds(&output);
        assert!((expected - actual).abs() < 0.1, "{expected} vs {actual}");

        tokio::fs::remove_file(output).await.unwrap();
    }

    #[tokio::test]
    async fn a_real_ffmpeg_applies_channel_and_sample_rate_constraints() {
        let source = fixture("lossless.flac");
        let output = convert_to_file(
            &source,
            TranscodeSpec {
                container: Container::Adts,
                codec: AudioCodec::Aac,
                bitrate_kbps: Some(128),
                max_channels: Some(1),
                sample_rate_hz: Some(22_050),
            },
        )
        .await;

        let stderr = probe_stderr(&output);
        assert!(stderr.contains("22050 Hz"), "{stderr}");
        assert!(stderr.contains("mono"), "{stderr}");

        tokio::fs::remove_file(output).await.unwrap();
    }

    fn create_sine_flac(duration_secs: u32) -> PathBuf {
        let path = std::env::temp_dir().join(format!("whio-sine-{}.flac", uuid::Uuid::now_v7()));
        let status = std::process::Command::new("ffmpeg")
            .args([
                "-nostdin",
                "-v",
                "error",
                "-f",
                "lavfi",
                "-i",
                &format!("sine=frequency=440:duration={duration_secs}"),
                "-ar",
                "44100",
                "-ac",
                "2",
                "-y",
            ])
            .arg(&path)
            .status()
            .unwrap();
        assert!(status.success(), "ffmpeg failed to synthesize sine flac");
        path
    }

    #[tokio::test]
    async fn a_real_ffmpeg_seeks_with_time_offset_on_a_local_file() {
        let source = create_sine_flac(3);
        let full_duration = duration_seconds(&source);
        let converter = installed(2).await;
        let mut target = target_spec(TranscodeSpec::aac_encode(256));
        target.time_offset_seconds = Some(1);

        let body = converter
            .start(ConversionInput::Path(source.clone()), target)
            .await
            .unwrap();
        let output =
            std::env::temp_dir().join(format!("whio-seek-local-{}.aac", uuid::Uuid::now_v7()));
        tokio::fs::write(&output, collect(body).await.unwrap())
            .await
            .unwrap();

        let seeked_duration = duration_seconds(&output);
        assert!(seeked_duration > 1.5, "{seeked_duration}");
        assert!(
            seeked_duration <= full_duration - 0.8,
            "expected seeked duration ({seeked_duration}) <= {} - 0.8",
            full_duration
        );

        tokio::fs::remove_file(source).await.unwrap();
        tokio::fs::remove_file(output).await.unwrap();
    }

    #[tokio::test]
    async fn a_real_ffmpeg_seeks_with_time_offset_on_a_piped_stream() {
        let source = create_sine_flac(3);
        let full_duration = duration_seconds(&source);
        let raw_bytes = tokio::fs::read(&source).await.unwrap();
        let converter = installed(2).await;
        let mut target = target_spec(TranscodeSpec::aac_encode(256));
        target.time_offset_seconds = Some(1);

        let stream: ConversionByteStream =
            Box::pin(tokio_stream::iter(vec![Ok(Bytes::from(raw_bytes))]));
        let body = converter
            .start(ConversionInput::Stream(stream), target)
            .await
            .unwrap();
        let output =
            std::env::temp_dir().join(format!("whio-seek-pipe-{}.aac", uuid::Uuid::now_v7()));
        tokio::fs::write(&output, collect(body).await.unwrap())
            .await
            .unwrap();

        let seeked_duration = duration_seconds(&output);
        assert!(seeked_duration > 1.5, "{seeked_duration}");
        assert!(
            seeked_duration <= full_duration - 0.8,
            "expected seeked duration ({seeked_duration}) <= {} - 0.8",
            full_duration
        );

        tokio::fs::remove_file(source).await.unwrap();
        tokio::fs::remove_file(output).await.unwrap();
    }

    fn held_input(
        capacity: usize,
    ) -> (mpsc::Sender<Result<Bytes, DeliveryError>>, ConversionInput) {
        let (sender, receiver) = mpsc::channel(capacity);
        let stream: ConversionByteStream = Box::pin(ReceiverStream::new(receiver));
        (sender, ConversionInput::Stream(stream))
    }

    #[tokio::test]
    async fn dropping_the_body_releases_the_source_and_the_conversion_slot() {
        let converter = installed(1).await;
        let (sender, input) = held_input(1);
        let body = converter
            .start(input, aac_encode_target(256))
            .await
            .unwrap();

        drop(body);
        tokio::time::timeout(Duration::from_secs(5), sender.closed())
            .await
            .expect("the abandoned source must be released");

        let permit = converter
            .conversions
            .clone()
            .acquire_many_owned(1)
            .await
            .expect("the conversion slot must be free after teardown");
        drop(permit);
    }

    #[tokio::test]
    async fn a_second_conversion_is_rejected_until_the_first_is_torn_down() {
        let converter = installed(1).await;
        let (sender, input) = held_input(1);
        let body = converter
            .start(input, aac_encode_target(256))
            .await
            .unwrap();

        let (_second_sender, second_input) = held_input(1);
        let error = converter
            .start(second_input, aac_encode_target(256))
            .await
            .err()
            .expect("the second conversion must be rejected");
        assert!(matches!(error, DeliveryError::Overloaded));

        drop(body);
        tokio::time::timeout(Duration::from_secs(5), sender.closed())
            .await
            .expect("the abandoned source must be released");
        let permit = converter
            .conversions
            .clone()
            .acquire_many_owned(1)
            .await
            .expect("the conversion slot must be free after teardown");
        drop(permit);

        let body = converter
            .start(
                ConversionInput::Path(fixture("lossless.flac")),
                aac_encode_target(256),
            )
            .await
            .expect("a conversion is admitted after teardown");
        drop(body);
    }

    #[cfg(unix)]
    async fn make_fifo(path: &std::path::Path) {
        let status = std::process::Command::new("mkfifo")
            .arg(path)
            .status()
            .unwrap();
        assert!(status.success());
    }

    #[cfg(unix)]
    async fn write_stand_in(dir: &std::path::Path, body: &str) -> PathBuf {
        use std::os::unix::fs::PermissionsExt;

        let script = dir.join("stand-in");
        tokio::fs::write(&script, format!("#!/bin/sh\n{body}"))
            .await
            .unwrap();
        let mut permissions = std::fs::metadata(&script).unwrap().permissions();
        permissions.set_mode(0o755);
        std::fs::set_permissions(&script, permissions).unwrap();
        script
    }

    #[cfg(unix)]
    fn watch_liveness(path: std::path::PathBuf) -> Arc<Notify> {
        let finished = Arc::new(Notify::new());
        let signal = Arc::clone(&finished);
        std::thread::spawn(move || {
            use std::io::Read;

            let Ok(mut file) = std::fs::File::open(&path) else {
                return;
            };
            let mut buffer = [0u8; 64];
            while matches!(file.read(&mut buffer), Ok(count) if count > 0) {}
            signal.notify_one();
        });
        finished
    }

    #[cfg(unix)]
    async fn release_fifo(path: &std::path::Path) {
        let path = path.to_path_buf();
        on_thread("releasing a held stand-in", move || {
            use std::io::Write;

            let mut file = std::fs::OpenOptions::new().write(true).open(path).unwrap();
            let _ = file.write_all(b"x");
        })
        .await;
    }

    #[cfg(unix)]
    async fn read_fifo(path: &std::path::Path) {
        let path = path.to_path_buf();
        on_thread("waiting for a stand-in marker", move || {
            use std::io::Read;

            let mut file = std::fs::File::open(path).unwrap();
            let mut byte = [0u8; 1];
            let _ = file.read(&mut byte).unwrap();
        })
        .await;
    }

    #[cfg(unix)]
    async fn wait_for(signal: &Notify, message: &str) {
        tokio::time::timeout(HANG_GUARD, signal.notified())
            .await
            .unwrap_or_else(|_| panic!("{message}"));
    }

    #[cfg(unix)]
    fn converter_for(script: PathBuf) -> FfmpegConverter {
        converter_for_with(script, None)
    }

    #[cfg(unix)]
    fn converter_for_with(script: PathBuf, stdout_eof: Option<Arc<Notify>>) -> FfmpegConverter {
        FfmpegConverter {
            binary: script,
            work_dir: std::env::temp_dir(),
            available: true,
            conversions: Arc::new(Semaphore::new(1)),
            stdout_eof,
        }
    }

    #[cfg(unix)]
    fn held_source() -> (
        mpsc::Sender<Result<Bytes, DeliveryError>>,
        ConversionByteStream,
    ) {
        let (sender, receiver) = mpsc::channel::<Result<Bytes, DeliveryError>>(4);
        (
            sender,
            Box::pin(ReceiverStream::new(receiver)) as ConversionByteStream,
        )
    }

    #[cfg(unix)]
    async fn assert_pending(stream: &mut MediaByteStream, message: &str) {
        let mut next = Box::pin(stream.next());
        std::future::poll_fn(|cx| {
            assert!(next.as_mut().poll(cx).is_pending(), "{message}");
            std::task::Poll::Ready(())
        })
        .await;
    }

    #[cfg(unix)]
    #[tokio::test]
    async fn a_feeder_write_failure_fails_a_zero_exit_child() {
        let (_lock, _capture) = capture_logs().await;
        let dir = std::env::temp_dir().join(format!("whio-l41-zero-{}", uuid::Uuid::now_v7()));
        tokio::fs::create_dir_all(&dir).await.unwrap();
        let gate = dir.join("gate");
        let live = dir.join("live");
        make_fifo(&gate).await;
        make_fifo(&live).await;
        let script = write_stand_in(
            &dir,
            &format!(
                "exec 3>'{}'\ndd bs=1 count=4 >/dev/null 2>&1\nprintf 'ADTS'\nread _ < '{}'\nexit 0\n",
                live.display(),
                gate.display()
            ),
        )
        .await;

        let liveness = watch_liveness(live);
        let converter = converter_for(script);
        let (sender, stream) = held_source();
        sender.send(Ok(Bytes::from_static(b"0123"))).await.unwrap();
        let body = converter
            .start(ConversionInput::Stream(stream), aac_encode_target(256))
            .await
            .unwrap();
        let mut chunks = body.chunks;
        assert_eq!(&next_chunk(&mut chunks).await[..], b"ADTS");
        assert_pending(
            &mut chunks,
            "the body must stay open while the child is held",
        )
        .await;

        release_fifo(&gate).await;
        wait_for(
            &liveness,
            "the zero-exit child must release its liveness pipe",
        )
        .await;
        assert_pending(
            &mut chunks,
            "a zero-exit child must not complete the body while the feeder is held",
        )
        .await;

        sender
            .send(Ok(Bytes::from(vec![0u8; 64 * 1024])))
            .await
            .ok();
        assert!(
            collect(MediaBody {
                content_length: None,
                chunks,
            })
            .await
            .is_err(),
            "a feeder write failure must fail a zero-exit child"
        );
        drop(sender);
        tokio::fs::remove_dir_all(&dir).await.ok();
    }

    #[cfg(unix)]
    #[tokio::test]
    async fn abandoning_after_stdout_eof_kills_a_held_child() {
        let dir = std::env::temp_dir().join(format!("whio-l41-gate-{}", uuid::Uuid::now_v7()));
        tokio::fs::create_dir_all(&dir).await.unwrap();
        let gate = dir.join("gate");
        let closed = dir.join("closed");
        make_fifo(&gate).await;
        make_fifo(&closed).await;
        let script = write_stand_in(
            &dir,
            &format!(
                "dd bs=1 count=4 >/dev/null 2>&1\nprintf 'ADTS'\nexec 1>&-\nprintf 'c' > '{}'\nread _ < '{}'\nexit 0\n",
                closed.display(),
                gate.display()
            ),
        )
        .await;

        let stdout_eof = Arc::new(Notify::new());
        let converter = converter_for_with(script, Some(Arc::clone(&stdout_eof)));
        let (sender, stream) = held_source();
        sender.send(Ok(Bytes::from_static(b"0123"))).await.unwrap();
        let body = converter
            .start(ConversionInput::Stream(stream), aac_encode_target(256))
            .await
            .unwrap();
        let mut chunks = body.chunks;
        assert_eq!(&next_chunk(&mut chunks).await[..], b"ADTS");
        read_fifo(&closed).await;
        wait_for(
            &stdout_eof,
            "the supervisor must observe stdout EOF while the child is held",
        )
        .await;
        assert_pending(
            &mut chunks,
            "the body must stay open after stdout closed and before release",
        )
        .await;

        drop(chunks);

        let permit = tokio::time::timeout(
            Duration::from_secs(10),
            converter.conversions.clone().acquire_many_owned(1),
        )
        .await
        .expect("the held child must be killed on abandonment")
        .expect("the conversion slot must be free");
        drop(permit);
        tokio::time::timeout(Duration::from_secs(10), sender.closed())
            .await
            .expect("the abandoned source must be released");

        tokio::fs::remove_dir_all(&dir).await.ok();
    }

    #[cfg(unix)]
    #[tokio::test]
    async fn a_natural_non_zero_exit_keeps_its_stderr_as_the_primary_detail() {
        let (_lock, capture) = capture_logs().await;

        let dir = std::env::temp_dir().join(format!("whio-l41-nonzero-{}", uuid::Uuid::now_v7()));
        tokio::fs::create_dir_all(&dir).await.unwrap();
        let live = dir.join("live");
        make_fifo(&live).await;
        let script = write_stand_in(
            &dir,
            &format!(
                "exec 3>'{}'\ndd bs=1 count=4 >/dev/null 2>&1\necho 'ffmpeg rejected the input' >&2\nexit 7\n",
                live.display()
            ),
        )
        .await;

        let liveness = watch_liveness(live);
        let converter = converter_for(script);
        let (sender, stream) = held_source();
        sender.send(Ok(Bytes::from_static(b"0123"))).await.unwrap();
        let body = converter
            .start(ConversionInput::Stream(stream), aac_encode_target(256))
            .await
            .unwrap();

        wait_for(&liveness, "the non-zero child must exit").await;
        sender.send(Err(DeliveryError::Spool)).await.ok();
        assert!(
            collect(body).await.is_err(),
            "the conversion must fail after a non-zero child exit"
        );

        capture.recorded("playback conversion failed").await;
        let entries = capture.matching("playback conversion failed");
        assert_eq!(entries.len(), 1, "{entries:?}");
        assert!(
            entries[0].contains("ffmpeg rejected the input"),
            "{}",
            entries[0]
        );
        assert!(
            !entries[0].contains("source input failed"),
            "{}",
            entries[0]
        );
        assert!(entries[0].contains("code=7"), "{}", entries[0]);

        drop(sender);
        tokio::fs::remove_dir_all(&dir).await.ok();
    }

    #[tokio::test]
    async fn a_non_zero_exit_logs_once_and_redacts_the_path() {
        let (_lock, capture) = capture_logs().await;

        let missing = std::env::temp_dir().join(format!(
            "whio-l41 private secret-{}.m4a",
            uuid::Uuid::now_v7()
        ));
        let converter = installed(1).await;
        let body = converter
            .start(
                ConversionInput::Path(missing.clone()),
                aac_encode_target(256),
            )
            .await
            .unwrap();
        assert!(collect(body).await.is_err());

        capture.recorded("playback conversion failed").await;
        let entries = capture.matching("playback conversion failed");
        assert_eq!(entries.len(), 1, "{entries:?}");
        let entry = &entries[0];
        assert!(entry.contains("representation="), "{entry}");
        assert!(entry.contains(REDACTED), "{entry}");
        assert!(!entry.contains("private"), "{entry}");
        assert!(!entry.contains("secret-"), "{entry}");
    }

    #[tokio::test]
    async fn a_spawn_failure_logs_once_without_the_binary_path() {
        let (_lock, capture) = capture_logs().await;

        let converter = FfmpegConverter {
            binary: PathBuf::from("/nonexistent/whio-ffmpeg"),
            work_dir: std::env::temp_dir(),
            available: true,
            conversions: Arc::new(Semaphore::new(1)),
            stdout_eof: None,
        };
        let error = converter
            .start(
                ConversionInput::Path(fixture("lossless.flac")),
                aac_encode_target(256),
            )
            .await
            .err()
            .expect("a missing binary must fail");
        assert!(matches!(error, DeliveryError::Conversion));

        capture.recorded("playback conversion failed").await;
        let entries = capture.matching("playback conversion failed");
        assert_eq!(entries.len(), 1, "{entries:?}");
        assert!(entries[0].contains("representation="), "{}", entries[0]);
        assert!(!entries[0].contains("whio-ffmpeg"), "{}", entries[0]);
    }

    #[tokio::test]
    async fn a_truncated_stderr_tail_is_redacted_through_the_owner_event() {
        let (_lock, capture) = capture_logs().await;

        let name = format!("{}private-secret-.m4a", "private-secret-".repeat(400));
        let long = std::env::temp_dir().join(name);
        let converter = installed(1).await;
        let body = converter
            .start(ConversionInput::Path(long), aac_copy_target())
            .await
            .unwrap();
        assert!(collect(body).await.is_err());

        capture.recorded("playback conversion failed").await;
        let entries = capture.matching("playback conversion failed");
        assert_eq!(entries.len(), 1, "{entries:?}");
        assert!(entries[0].contains(REDACTED), "{}", entries[0]);
        assert!(!entries[0].contains("private-secret-"), "{}", entries[0]);
    }

    #[test]
    fn a_truncated_stderr_capture_is_redacted() {
        let truncated = StderrCapture {
            text: "private-secret-private-secret-.m4a.".to_owned(),
            truncated: true,
        };
        assert_eq!(sanitize_capture(&truncated), REDACTED);

        let complete = StderrCapture {
            text: "Conversion failed".to_owned(),
            truncated: false,
        };
        assert_eq!(sanitize_capture(&complete), "Conversion failed");
    }

    #[cfg(unix)]
    #[test]
    fn a_natural_non_zero_exit_with_a_feeder_error_keeps_the_ffmpeg_detail() {
        use std::os::unix::process::ExitStatusExt;

        let status = Ok(std::process::ExitStatus::from_raw(7 << 8));
        let feeder = FeederError::Write(std::io::Error::from(std::io::ErrorKind::BrokenPipe));
        let stderr = StderrCapture {
            text: "ffmpeg rejected the input".to_owned(),
            truncated: false,
        };

        let outcome = conversion_outcome(Some(&feeder), None, false, &status, &stderr);
        assert!(outcome.failed);
        assert_eq!(outcome.code, Some(7));
        assert!(
            outcome.detail.contains("ffmpeg rejected the input"),
            "{}",
            outcome.detail
        );
    }

    #[cfg(unix)]
    #[test]
    fn a_supervisor_termination_keeps_the_feeder_detail() {
        use std::os::unix::process::ExitStatusExt;

        let killed = Ok(std::process::ExitStatus::from_raw(9));
        let feeder = FeederError::Input;
        let stderr = StderrCapture {
            text: "ffmpeg rejected the input".to_owned(),
            truncated: false,
        };

        let outcome = conversion_outcome(Some(&feeder), None, false, &killed, &stderr);
        assert!(outcome.failed);
        assert_eq!(outcome.detail, "source input failed");
    }

    #[test]
    fn sanitize_removes_paths_and_urls() {
        assert_eq!(
            sanitize("Error opening input file /tmp/l41 private secret-song.m4a."),
            REDACTED
        );
        assert_eq!(
            sanitize("Error opening input file https://host/path?token=secret"),
            REDACTED
        );
        assert_eq!(sanitize("Conversion failed"), "Conversion failed");
        assert_eq!(sanitize(""), "");
    }
}
