use tokio::{fs::File, io::AsyncWriteExt};
use tokio_stream::StreamExt;

use crate::playback::media::{MediaBody, MediaFetchError};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SpoolFailure {
    Upstream,
    Write,
    Flush,
    Length,
    Conversion,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SpoolLength {
    Exact(u64),
    Bounded { max_bytes: u64 },
}

impl SpoolLength {
    fn ceiling(self) -> u64 {
        match self {
            Self::Exact(length) | Self::Bounded { max_bytes: length } => length,
        }
    }
}

#[derive(Clone, Debug)]
pub enum SpoolStatus {
    Downloading {
        available: u64,
    },
    Complete {
        length: u64,
    },
    Failed {
        available: u64,
        failure: SpoolFailure,
    },
}

pub async fn download_to_file(
    mut body: MediaBody,
    mut file: File,
    updates: tokio::sync::watch::Sender<SpoolStatus>,
    length: SpoolLength,
) {
    let ceiling = length.ceiling();
    let mut available: u64 = 0;

    while let Some(result) = body.chunks.next().await {
        if updates.receiver_count() == 0 {
            return;
        }
        match result {
            Ok(bytes) => {
                if available.saturating_add(bytes.len() as u64) > ceiling {
                    tracing::error!(
                        available,
                        ceiling,
                        "playback spool exceeded its reserved length"
                    );
                    fail(&updates, available, SpoolFailure::Length);
                    return;
                }
                if let Err(error) = file.write_all(&bytes).await {
                    tracing::error!(
                        error = %error,
                        available,
                        "playback spool write failed"
                    );

                    fail(&updates, available, SpoolFailure::Write);

                    return;
                }

                // `tokio::fs::File::write_all` returns once bytes are queued to
                // the background blocking pool, not when `write(2)` completes.
                // Flush before publishing `available` so concurrent readers
                // never observe a premature 0-byte EOF and stall on `changed()`.
                if let Err(error) = file.flush().await {
                    tracing::error!(
                        error = %error,
                        available,
                        "playback spool flush failed"
                    );

                    fail(&updates, available, SpoolFailure::Flush);

                    return;
                }

                available += bytes.len() as u64;

                updates.send_replace(SpoolStatus::Downloading { available });
            }
            Err(MediaFetchError::Conversion) => {
                fail(&updates, available, SpoolFailure::Conversion);
                return;
            }
            Err(error) => {
                tracing::error!(
                    error = %error,
                    available,
                    "playback spool upstream failed"
                );

                fail(&updates, available, SpoolFailure::Upstream);

                return;
            }
        }
    }

    if let Err(error) = file.flush().await {
        tracing::error!(
            error = %error,
            available,
            "playback spool flush failed"
        );

        fail(&updates, available, SpoolFailure::Flush);

        return;
    }

    match length {
        SpoolLength::Exact(expected_length) if available != expected_length => {
            tracing::error!(
                expected = expected_length,
                actual = available,
                "playback spool ended before the advertised content length"
            );

            fail(&updates, available, SpoolFailure::Length);

            return;
        }
        SpoolLength::Bounded { .. } if available == 0 => {
            tracing::error!("bounded playback spool completed with zero bytes");
            fail(&updates, available, SpoolFailure::Length);
            return;
        }
        _ => {}
    }

    updates.send_replace(SpoolStatus::Complete { length: available });
}

fn fail(updates: &tokio::sync::watch::Sender<SpoolStatus>, available: u64, failure: SpoolFailure) {
    updates.send_replace(SpoolStatus::Failed { available, failure });
}

#[cfg(test)]
mod tests {
    use std::time::{SystemTime, UNIX_EPOCH};

    use bytes::Bytes;
    use tokio::{fs, sync::watch};
    use tokio_stream::iter;

    use super::*;
    use crate::playback::media::MediaFetchError;

    fn test_path() -> std::path::PathBuf {
        let suffix = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap()
            .as_nanos();

        std::env::temp_dir().join(format!("whio-spool-{suffix}.part"))
    }

    #[tokio::test]
    async fn writes_all_body_chunks_and_publishes_completion() {
        let path = test_path();
        let file = fs::File::create(&path).await.unwrap();
        let (updates, receiver) = watch::channel(SpoolStatus::Downloading { available: 0 });
        let body = MediaBody {
            content_length: Some(11),
            chunks: Box::pin(iter([
                Ok::<Bytes, MediaFetchError>(Bytes::from_static(b"hello ")),
                Ok::<Bytes, MediaFetchError>(Bytes::from_static(b"world")),
            ])),
        };

        download_to_file(body, file, updates, SpoolLength::Exact(11)).await;

        assert_eq!(fs::read(&path).await.unwrap(), b"hello world");
        assert!(matches!(
            &*receiver.borrow(),
            SpoolStatus::Complete { length: 11 }
        ));

        fs::remove_file(path).await.unwrap();
    }

    #[tokio::test]
    async fn bounded_download_completes_at_actual_length_without_padding() {
        let path = test_path();
        let file = fs::File::create(&path).await.unwrap();
        let (updates, receiver) = watch::channel(SpoolStatus::Downloading { available: 0 });
        let body = MediaBody {
            content_length: None,
            chunks: Box::pin(iter([
                Ok::<Bytes, MediaFetchError>(Bytes::from_static(b"abc")),
                Ok::<Bytes, MediaFetchError>(Bytes::from_static(b"defg")),
            ])),
        };

        download_to_file(body, file, updates, SpoolLength::Bounded { max_bytes: 100 }).await;

        assert_eq!(fs::read(&path).await.unwrap(), b"abcdefg");
        assert!(matches!(
            &*receiver.borrow(),
            SpoolStatus::Complete { length: 7 }
        ));

        fs::remove_file(path).await.unwrap();
    }
}
