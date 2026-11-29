use std::{path::PathBuf, process::Stdio, sync::Arc};

use async_trait::async_trait;
use tokio::{
    process::{Child, Command},
    sync::{Notify, OwnedSemaphorePermit, Semaphore, mpsc, watch},
};
use tracing::Instrument;

use crate::features::playback::{
    AudioCodec, DeliveryError, Representation, transcode::DEFAULT_AAC_BITRATE_KBPS,
};

use super::ffmpeg::{
    FeederError, drain_stderr, feed_stdin, feeder_detail, log_failure, sanitize_capture,
};
use super::ports::{
    ConversionByteStream, ConversionInput, Converter, HlsRunState, HlsSegmentRequest,
    HlsSegmentRun, HlsSegmenter,
};

pub struct FfmpegHlsSegmenter {
    binary: PathBuf,
    available: bool,
    conversions: Arc<Semaphore>,
}

impl FfmpegHlsSegmenter {
    pub(super) fn new(binary: PathBuf, available: bool, conversions: Arc<Semaphore>) -> Self {
        Self {
            binary,
            available,
            conversions,
        }
    }

    pub async fn probe(binary: PathBuf, max_conversions: usize) -> Self {
        let converter = super::FfmpegConverter::probe(binary, max_conversions).await;
        Self {
            binary: converter.hls_segmenter().binary.clone(),
            available: converter.available(),
            conversions: Arc::clone(&converter.hls_segmenter().conversions),
        }
    }

    fn spawn(
        &self,
        input: &ConversionInput,
        request: &HlsSegmentRequest,
    ) -> std::io::Result<Child> {
        let start_offset = u64::from(request.start_segment)
            .saturating_mul(u64::from(request.segment_duration_seconds.max(1)));
        let segment_duration = request.segment_duration_seconds.max(1).to_string();
        let start_number = request.start_segment.to_string();

        let mut command = Command::new(&self.binary);
        command.current_dir(&request.output_dir);
        command.args(["-nostdin", "-v", "error"]);

        match input {
            ConversionInput::Stream(_) => {
                command.args(["-i", "pipe:0"]);
                if start_offset > 0 {
                    command.args(["-ss", &start_offset.to_string()]);
                }
            }
            ConversionInput::Path(path) => {
                if start_offset > 0 {
                    command.args(["-ss", &start_offset.to_string()]);
                }
                command.arg("-i").arg(path);
            }
        }

        command.args(["-map", "0:a:0", "-vn"]);
        if request.spec.codec != AudioCodec::Copy {
            if let Some(channels) = request.spec.max_channels {
                command.args(["-ac", &channels.to_string()]);
            }
            if let Some(rate) = request.spec.sample_rate_hz {
                command.args(["-ar", &rate.to_string()]);
            }
        }
        match request.spec.codec {
            AudioCodec::Copy => {
                command.args(["-c:a", "copy"]);
            }
            AudioCodec::Aac => {
                let kbps = request
                    .spec
                    .bitrate_kbps
                    .unwrap_or(DEFAULT_AAC_BITRATE_KBPS);
                command.args(["-c:a", "aac", "-b:a", &format!("{kbps}k")]);
            }
            AudioCodec::Alac => {
                command.args(["-c:a", "alac"]);
            }
            _ => {
                return Err(std::io::Error::new(
                    std::io::ErrorKind::InvalidInput,
                    "unsupported codec for HLS fMP4 segmentation",
                ));
            }
        }

        if start_offset > 0 {
            command.args(["-output_ts_offset", &start_offset.to_string()]);
        }

        command.args([
            "-f",
            "hls",
            "-hls_time",
            &segment_duration,
            "-hls_segment_type",
            "fmp4",
            "-hls_fmp4_init_filename",
            &request.init_filename,
            "-hls_segment_filename",
            "seg_%05d.m4s",
            "-hls_flags",
            "temp_file+independent_segments",
            "-start_number",
            &start_number,
            "-hls_playlist_type",
            "event",
            "-hls_list_size",
            "0",
            &request.playlist_filename,
        ]);

        command
            .stdin(Stdio::piped())
            .stdout(Stdio::null())
            .stderr(Stdio::piped())
            .kill_on_drop(true);

        command.spawn()
    }
}

#[async_trait]
impl HlsSegmenter for FfmpegHlsSegmenter {
    fn available(&self) -> bool {
        self.available
    }

    #[tracing::instrument(skip_all, fields(spec = ?request.spec, start_segment = request.start_segment))]
    async fn start_hls(
        &self,
        input: ConversionInput,
        request: HlsSegmentRequest,
    ) -> Result<HlsSegmentRun, DeliveryError> {
        if !self.available {
            return Err(DeliveryError::ConversionUnavailable);
        }
        if !matches!(
            request.spec.codec,
            AudioCodec::Copy | AudioCodec::Aac | AudioCodec::Alac
        ) {
            return Err(DeliveryError::Conversion);
        }

        let permit = self
            .conversions
            .clone()
            .try_acquire_owned()
            .map_err(|_| DeliveryError::Overloaded)?;

        let mut child = match self.spawn(&input, &request) {
            Ok(child) => child,
            Err(error) => {
                log_failure(
                    Representation::Transcoded(request.spec),
                    None,
                    &error.to_string(),
                );
                return Err(DeliveryError::Conversion);
            }
        };

        let stdin = child.stdin.take().expect("stdin is piped");
        let stderr = child.stderr.take().expect("stderr is piped");
        let feeder_input = match input {
            ConversionInput::Stream(stream) => Some(stream),
            ConversionInput::Path(_) => None,
        };

        let (state_tx, state_rx) = watch::channel(HlsRunState::Running);
        let cancel = Arc::new(Notify::new());
        let span = tracing::info_span!(
            "playback_hls_segmentation",
            spec = ?request.spec,
            start_segment = request.start_segment
        );

        tokio::spawn(
            supervise_hls(
                child,
                stdin,
                feeder_input,
                stderr,
                state_tx,
                Arc::clone(&cancel),
                Representation::Transcoded(request.spec),
                permit,
            )
            .instrument(span),
        );

        Ok(HlsSegmentRun::new(state_rx, cancel))
    }
}

#[expect(clippy::too_many_arguments)]
async fn supervise_hls(
    mut child: Child,
    stdin: tokio::process::ChildStdin,
    input: Option<ConversionByteStream>,
    stderr: tokio::process::ChildStderr,
    state_tx: watch::Sender<HlsRunState>,
    cancel: Arc<Notify>,
    representation: Representation,
    _permit: OwnedSemaphorePermit,
) {
    let stderr_task = tokio::spawn(drain_stderr(stderr));
    let (feeder_updates, mut feeder_events) = mpsc::channel(1);
    let feeder = tokio::spawn(async move {
        let result = feed_stdin(stdin, input).await;
        let _ = feeder_updates.send(result).await;
    });

    let mut feeder_error: Option<FeederError> = None;
    let mut feeder_done = false;
    let mut abandoned = false;
    let mut status: Option<std::io::Result<std::process::ExitStatus>> = None;

    loop {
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
            result = child.wait(), if status.is_none() => {
                status = Some(result);
                break;
            }
        }
    }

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

    let exited_ok = child_status.as_ref().is_ok_and(|exit| exit.success());
    if exited_ok && feeder_error.is_none() {
        let _ = state_tx.send(HlsRunState::Complete);
        return;
    }

    let code = child_status.as_ref().ok().and_then(|exit| exit.code());
    let detail = if let Some(error) = feeder_error.as_ref() {
        feeder_detail(error)
    } else {
        sanitize_capture(&stderr)
    };
    log_failure(representation, code, &detail);
    let _ = state_tx.send(HlsRunState::Failed);
}
