use std::io::SeekFrom;

use bytes::Bytes;

use tokio::io::{AsyncReadExt, AsyncSeekExt};

use crate::{
    features::playback::DeliveryError,
    features::playback::delivery::{spool_status::SpoolFailure, spool_status::SpoolStatus},
};

const READ_CHUNK_BYTES: u64 = 64 * 1024;

#[derive(Clone, Copy)]
enum ReadBound {
    Exact(u64),
    Padded(u64),
    OpenEnded,
}

impl ReadBound {
    fn remaining(self) -> u64 {
        match self {
            Self::Exact(remaining) | Self::Padded(remaining) => remaining,
            Self::OpenEnded => u64::MAX,
        }
    }

    fn is_done(self) -> bool {
        matches!(self, Self::Exact(0) | Self::Padded(0))
    }

    fn consume(&mut self, count: u64) {
        match self {
            Self::Exact(remaining) | Self::Padded(remaining) => {
                *remaining = remaining.saturating_sub(count);
            }
            Self::OpenEnded => {}
        }
    }
}

pub struct SpoolReader {
    file: tokio::fs::File,
    updates: tokio::sync::watch::Receiver<SpoolStatus>,
    _spool: std::sync::Arc<super::ActiveSpool>,
    offset: u64,
    bound: ReadBound,
}

impl SpoolReader {
    pub async fn new(
        file: tokio::fs::File,
        updates: tokio::sync::watch::Receiver<SpoolStatus>,
        spool: std::sync::Arc<super::ActiveSpool>,
        offset: u64,
        remaining: u64,
    ) -> Result<Self, DeliveryError> {
        Self::with_bound(file, updates, spool, offset, ReadBound::Exact(remaining)).await
    }

    pub async fn new_padded(
        file: tokio::fs::File,
        updates: tokio::sync::watch::Receiver<SpoolStatus>,
        spool: std::sync::Arc<super::ActiveSpool>,
        offset: u64,
        remaining: u64,
    ) -> Result<Self, DeliveryError> {
        Self::with_bound(file, updates, spool, offset, ReadBound::Padded(remaining)).await
    }

    pub async fn new_open_ended(
        file: tokio::fs::File,
        updates: tokio::sync::watch::Receiver<SpoolStatus>,
        spool: std::sync::Arc<super::ActiveSpool>,
        offset: u64,
    ) -> Result<Self, DeliveryError> {
        Self::with_bound(file, updates, spool, offset, ReadBound::OpenEnded).await
    }

    async fn with_bound(
        mut file: tokio::fs::File,
        updates: tokio::sync::watch::Receiver<SpoolStatus>,
        spool: std::sync::Arc<super::ActiveSpool>,
        offset: u64,
        bound: ReadBound,
    ) -> Result<Self, DeliveryError> {
        file.seek(SeekFrom::Start(offset)).await.map_err(|error| {
            tracing::error!(error = %error, "playback spool seek failed");
            DeliveryError::Spool
        })?;

        Ok(Self {
            file,
            updates,
            _spool: spool,
            offset,
            bound,
        })
    }

    pub async fn next_chunk(&mut self) -> Result<Option<Bytes>, DeliveryError> {
        loop {
            let status = self.updates.borrow_and_update().clone();

            let (available, complete, failure) = match status {
                SpoolStatus::Downloading { available } => (available, false, None),
                SpoolStatus::Complete { length } => (length, true, None),
                SpoolStatus::Failed { available, failure } => (available, false, Some(failure)),
            };
            let failed = failure.is_some();
            let conversion = failure == Some(SpoolFailure::Conversion);

            if self.bound.is_done() {
                return Ok(None);
            }

            let remaining = self.bound.remaining();
            let bytes_ready = available.saturating_sub(self.offset);
            let readable = bytes_ready.min(remaining);

            if readable > 0 {
                let read_size = readable.min(READ_CHUNK_BYTES) as usize;
                let mut buffer = vec![0u8; read_size];
                let count = self.file.read(&mut buffer).await.map_err(|error| {
                    tracing::error!(error = %error,  "playback spool read failed");
                    DeliveryError::Spool
                })?;

                if count == 0 {
                    if complete || failed {
                        if let Some(chunk) =
                            self.handle_eof(complete, conversion, available, failed)?
                        {
                            return Ok(Some(chunk));
                        }
                        if matches!(self.bound, ReadBound::OpenEnded) {
                            return Ok(None);
                        }
                    }

                    self.wait_for_update().await?;
                    continue;
                }

                buffer.truncate(count);

                let count = count as u64;
                self.offset += count;
                self.bound.consume(count);

                return Ok(Some(Bytes::from(buffer)));
            }

            if complete {
                if let Some(chunk) = self.handle_complete_at_eof(available)? {
                    return Ok(Some(chunk));
                }
                return Ok(None);
            }

            if failed {
                if conversion {
                    tracing::debug!(
                        offset = self.offset,
                        remaining,
                        available,
                        "playback conversion failed before the requested range was available"
                    );
                } else {
                    tracing::error!(
                        offset = self.offset,
                        remaining,
                        available,
                        "playback spool failed before the requested range was available"
                    );
                }
                return Err(if conversion {
                    DeliveryError::Conversion
                } else {
                    DeliveryError::Spool
                });
            }

            self.wait_for_update().await?;
        }
    }

    fn handle_eof(
        &mut self,
        complete: bool,
        conversion: bool,
        available: u64,
        failed: bool,
    ) -> Result<Option<Bytes>, DeliveryError> {
        if let ReadBound::Padded(_) = self.bound
            && complete
            && !failed
        {
            return Ok(Some(self.next_pad_chunk()));
        }
        if matches!(self.bound, ReadBound::OpenEnded) && complete && !failed {
            return Ok(None);
        }
        if conversion {
            tracing::debug!(
                offset = self.offset,
                remaining = self.bound.remaining(),
                available,
                complete,
                "playback conversion ended before the requested range was available"
            );
        } else {
            tracing::error!(
                offset = self.offset,
                remaining = self.bound.remaining(),
                available,
                complete,
                failed,
                "playback spool reached EOF before the requested bytes were available"
            );
        }

        Err(if conversion {
            DeliveryError::Conversion
        } else {
            DeliveryError::Spool
        })
    }

    fn handle_complete_at_eof(&mut self, available: u64) -> Result<Option<Bytes>, DeliveryError> {
        match self.bound {
            ReadBound::OpenEnded => Ok(None),
            ReadBound::Padded(0) | ReadBound::Exact(0) => Ok(None),
            ReadBound::Padded(_) => Ok(Some(self.next_pad_chunk())),
            ReadBound::Exact(remaining) => {
                tracing::error!(
                    offset = self.offset,
                    remaining,
                    available,
                    "playback spool completed before the requested range was available"
                );
                Err(DeliveryError::Spool)
            }
        }
    }

    fn next_pad_chunk(&mut self) -> Bytes {
        let size = self.bound.remaining().min(READ_CHUNK_BYTES);
        self.offset += size;
        self.bound.consume(size);
        Bytes::from(vec![0u8; size as usize])
    }

    async fn wait_for_update(&mut self) -> Result<(), DeliveryError> {
        if self.updates.changed().await.is_ok() {
            return Ok(());
        }

        match self.updates.borrow().clone() {
            SpoolStatus::Complete { .. } => Ok(()),
            SpoolStatus::Failed { available, failure } => {
                if failure == SpoolFailure::Conversion {
                    tracing::debug!(
                        available,
                        "playback conversion failed while reader was waiting"
                    );
                    Err(DeliveryError::Conversion)
                } else {
                    tracing::error!(available, "playback spool failed while reader was waiting");
                    Err(DeliveryError::Spool)
                }
            }
            SpoolStatus::Downloading { available } => {
                tracing::error!(
                    available,
                    "playback spool stopped updating while reader was waiting"
                );
                Err(DeliveryError::Spool)
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use std::time::{SystemTime, UNIX_EPOCH};

    use tokio::{fs, io::AsyncWriteExt, sync::watch};

    use super::*;

    async fn keepalive_spool() -> std::sync::Arc<crate::features::playback::delivery::ActiveSpool> {
        use crate::features::playback::media::MediaBody;

        let sessions = std::sync::Arc::new(tokio::sync::Semaphore::new(1));
        let permit = sessions.try_acquire_owned().unwrap();
        let body = MediaBody {
            content_length: Some(0),
            chunks: Box::pin(tokio_stream::iter(Vec::<
                Result<bytes::Bytes, crate::features::playback::media::MediaFetchError>,
            >::new())),
        };
        crate::features::playback::delivery::ActiveSpool::start(&std::env::temp_dir(), body, permit)
            .await
            .unwrap()
    }

    fn test_path() -> std::path::PathBuf {
        let suffix = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap()
            .as_nanos();

        std::env::temp_dir().join(format!("whio-reader-{suffix}.part"))
    }

    #[tokio::test]
    async fn seeks_to_offset_and_stops_at_requested_length() {
        let path = test_path();
        let mut writer = fs::File::create(&path).await.unwrap();
        writer.write_all(b"0123456789").await.unwrap();
        writer.flush().await.unwrap();
        drop(writer);

        let reader_file = fs::File::open(&path).await.unwrap();
        let (_, updates) = watch::channel(SpoolStatus::Complete { length: 10 });
        let spool = keepalive_spool().await;
        let mut reader = SpoolReader::new(reader_file, updates, spool, 2, 4)
            .await
            .unwrap();

        assert_eq!(
            reader.next_chunk().await.unwrap().unwrap(),
            Bytes::from("2345")
        );
        assert_eq!(reader.next_chunk().await.unwrap(), None);

        fs::remove_file(path).await.unwrap();
    }

    #[tokio::test]
    async fn open_ended_reader_streams_growing_file_to_completion() {
        let path = test_path();
        let mut writer = fs::File::create(&path).await.unwrap();
        writer.write_all(b"hello ").await.unwrap();
        writer.flush().await.unwrap();

        let reader_file = fs::File::open(&path).await.unwrap();
        let (tx, updates) = watch::channel(SpoolStatus::Downloading { available: 6 });
        let spool = keepalive_spool().await;
        let mut reader = SpoolReader::new_open_ended(reader_file, updates, spool, 0)
            .await
            .unwrap();

        assert_eq!(
            reader.next_chunk().await.unwrap().unwrap(),
            Bytes::from_static(b"hello ")
        );

        writer.write_all(b"world!").await.unwrap();
        writer.flush().await.unwrap();
        tx.send_replace(SpoolStatus::Complete { length: 12 });

        assert_eq!(
            reader.next_chunk().await.unwrap().unwrap(),
            Bytes::from_static(b"world!")
        );
        assert_eq!(reader.next_chunk().await.unwrap(), None);

        drop(writer);
        fs::remove_file(path).await.unwrap();
    }

    #[tokio::test]
    async fn padded_reader_fills_short_completed_spool_with_zeros() {
        let path = test_path();
        let mut writer = fs::File::create(&path).await.unwrap();
        writer.write_all(b"abc").await.unwrap();
        writer.flush().await.unwrap();
        drop(writer);

        let reader_file = fs::File::open(&path).await.unwrap();
        let (_, updates) = watch::channel(SpoolStatus::Complete { length: 3 });
        let spool = keepalive_spool().await;
        let mut reader = SpoolReader::new_padded(reader_file, updates, spool, 1, 5)
            .await
            .unwrap();

        let mut out = Vec::new();
        while let Some(chunk) = reader.next_chunk().await.unwrap() {
            out.extend_from_slice(&chunk);
        }
        assert_eq!(out, b"bc\0\0\0");

        fs::remove_file(path).await.unwrap();
    }
}
