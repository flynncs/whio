use std::{path::Path, path::PathBuf, process::Stdio, sync::Arc};

use bytes::Bytes;
use tokio::{
    io::AsyncReadExt,
    process::{ChildStderr, ChildStdin, Command},
    sync::{Notify, OwnedSemaphorePermit, mpsc},
};
use tracing::Instrument;

use super::MediaFetchError;
use super::ffmpeg::{
    OUTPUT_QUEUE_CHUNKS, READ_CHUNK_BYTES, apply_common_ffmpeg_args, conversion_body, log_failure,
    run_ffmpeg_to_completion, sanitize,
};
use super::ports::{ConversionByteStream, ConversionInput, ConversionTarget, MediaBody};
use crate::playback::{DeliveryError, Representation, TranscodeSpec};

/// Executes a progressive MP4 conversion via a seekable work file so ffmpeg
/// can write `-movflags +faststart` (`moov` before `mdat`) before streaming.
#[tracing::instrument(skip_all, fields(representation = ?target.representation))]
pub(super) fn start_faststart_mp4(
    binary: &Path,
    work_dir: &Path,
    input: ConversionInput,
    target: ConversionTarget,
    spec: TranscodeSpec,
    permit: OwnedSemaphorePermit,
) -> Result<MediaBody, DeliveryError> {
    let output_path = work_dir.join(format!("whio-mp4-{}.m4a", uuid::Uuid::now_v7()));
    let mut command = Command::new(binary);
    apply_common_ffmpeg_args(&mut command, &input, target, spec);
    command.args(["-f", "mp4", "-movflags", "+faststart", "-y"]);
    command.arg(&output_path);
    command
        .stdin(Stdio::piped())
        .stdout(Stdio::null())
        .stderr(Stdio::piped())
        .kill_on_drop(true);

    let mut child = match command.spawn() {
        Ok(child) => child,
        Err(error) => {
            log_failure(target.representation, None, &error.to_string());
            return Err(DeliveryError::Conversion);
        }
    };
    let stdin = child.stdin.take().expect("stdin is piped");
    let stderr = child.stderr.take().expect("stderr is piped");
    let feeder_input = match input {
        ConversionInput::Stream(stream) => Some(stream),
        ConversionInput::Path(_) => None,
    };

    let (sender, receiver) = mpsc::channel(OUTPUT_QUEUE_CHUNKS);
    let cancel = Arc::new(Notify::new());
    let representation = target.representation;
    let span = tracing::info_span!("playback_mp4_conversion", representation = ?representation);
    tokio::spawn(
        supervise_mp4(
            child,
            stdin,
            feeder_input,
            stderr,
            output_path,
            sender,
            Arc::clone(&cancel),
            representation,
            permit,
        )
        .instrument(span),
    );

    Ok(conversion_body(receiver, cancel))
}

#[expect(clippy::too_many_arguments)]
async fn supervise_mp4(
    child: tokio::process::Child,
    stdin: ChildStdin,
    input: Option<ConversionByteStream>,
    stderr: ChildStderr,
    output_path: PathBuf,
    sender: mpsc::Sender<Result<Bytes, MediaFetchError>>,
    cancel: Arc<Notify>,
    representation: Representation,
    _permit: OwnedSemaphorePermit,
) {
    let Some(outcome) = run_ffmpeg_to_completion(child, stdin, input, stderr, &cancel, true).await
    else {
        let _ = tokio::fs::remove_file(&output_path).await;
        return;
    };
    if outcome.failed {
        let _ = tokio::fs::remove_file(&output_path).await;
        log_failure(representation, outcome.code, &outcome.detail);
        let _ = sender.send(Err(MediaFetchError::Conversion)).await;
        return;
    }

    stream_file(&output_path, &sender, &cancel, representation).await;
    let _ = tokio::fs::remove_file(&output_path).await;
}

async fn stream_file(
    path: &Path,
    sender: &mpsc::Sender<Result<Bytes, MediaFetchError>>,
    cancel: &Notify,
    representation: Representation,
) {
    let mut file = match tokio::fs::File::open(path).await {
        Ok(file) => file,
        Err(error) => {
            log_failure(representation, None, &sanitize(&error.to_string()));
            let _ = sender.send(Err(MediaFetchError::Conversion)).await;
            return;
        }
    };
    let mut buffer = vec![0u8; READ_CHUNK_BYTES];
    loop {
        tokio::select! {
            _ = cancel.notified() => break,
            read = file.read(&mut buffer) => match read {
                Ok(0) => break,
                Ok(count) => {
                    if sender
                        .send(Ok(Bytes::copy_from_slice(&buffer[..count])))
                        .await
                        .is_err()
                    {
                        break;
                    }
                }
                Err(error) => {
                    log_failure(representation, None, &sanitize(&error.to_string()));
                    let _ = sender.send(Err(MediaFetchError::Conversion)).await;
                    break;
                }
            }
        }
    }
}
