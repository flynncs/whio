use std::future::Future;

use bytes::Bytes;
use tokio::sync::mpsc;
use tokio_stream::{StreamExt, wrappers::ReceiverStream};

use super::{MediaFetchError, ports::MediaByteStream};

const MAX_RESUME_ATTEMPTS: usize = 3;
const RESUME_CHANNEL_CHUNKS: usize = 4;

/// Relays a bounded upstream byte stream and reopens at `received` via `reopen`
/// if the stream errors or ends prematurely after making progress.
pub(super) fn resume_bounded<F, Fut>(
    initial: MediaByteStream,
    total: u64,
    mut reopen: F,
) -> MediaByteStream
where
    F: FnMut(u64) -> Fut + Send + 'static,
    Fut: Future<Output = Result<MediaByteStream, MediaFetchError>> + Send,
{
    let (tx, rx) = mpsc::channel::<Result<Bytes, MediaFetchError>>(RESUME_CHANNEL_CHUNKS);
    tokio::spawn(async move {
        let mut current = initial;
        let mut received: u64 = 0;
        let mut attempts: usize = 0;

        loop {
            let mut last_error: Option<MediaFetchError> = None;
            loop {
                tokio::select! {
                    _ = tx.closed() => return,
                    item = current.next() => match item {
                        Some(Ok(chunk)) => {
                            received = received.saturating_add(chunk.len() as u64);
                            if tx.send(Ok(chunk)).await.is_err() {
                                return;
                            }
                        }
                        Some(Err(error)) => {
                            last_error = Some(error);
                            break;
                        }
                        None => break,
                    }
                }
            }

            if received >= total {
                return;
            }
            if received == 0 || attempts >= MAX_RESUME_ATTEMPTS {
                let err = last_error.unwrap_or(MediaFetchError::InvalidContentRange);
                let _ = tx.send(Err(err)).await;
                return;
            }

            attempts += 1;
            tracing::debug!(
                received,
                total,
                attempts,
                "resuming interrupted upstream media stream"
            );
            match reopen(received).await {
                Ok(next) => current = next,
                Err(error) => {
                    let _ = tx.send(Err(error)).await;
                    return;
                }
            }
        }
    });

    Box::pin(ReceiverStream::new(rx))
}
