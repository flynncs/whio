use axum::{
    body::Body,
    http::{HeaderMap, StatusCode},
};

use super::range::RangeError;
use crate::playback::TrackDurationError;
use crate::playback::media::MediaFetchError;

/// one resolved representation, delivered to the client.
pub struct DeliveryResult {
    pub status: StatusCode,
    pub headers: HeaderMap,
    pub body: Body,
}

/// failures raised while moving bytes: upstream media, spool and resource limits.
#[derive(Debug, thiserror::Error)]
pub enum DeliveryError {
    #[error("media fetch failed")]
    Media(#[from] MediaFetchError),

    #[error("playback spool failed")]
    Spool,

    #[error("local media could not be read")]
    Local(#[source] std::io::Error),

    #[error("client range was not satisfiable")]
    Range {
        content_length: u64,
        #[source]
        error: RangeError,
    },

    #[error("media duration is unknown")]
    MissingDuration,

    #[error("audio conversion is not available")]
    ConversionUnavailable,

    #[error("audio conversion failed")]
    Conversion,

    #[error("track duration lookup failed")]
    Duration(#[source] TrackDurationError),

    #[error("playback resource limit reached")]
    Overloaded,

    #[error("requested playback segment was not found")]
    SegmentNotFound,
}

impl DeliveryError {
    pub fn allows_fallback(&self) -> bool {
        !matches!(
            self,
            Self::Spool
                | Self::Range { .. }
                | Self::Overloaded
                | Self::ConversionUnavailable
                | Self::Conversion
                | Self::Duration(_)
                | Self::SegmentNotFound
        )
    }

    /// the same source may be retried on the same request.
    pub fn allows_retry(&self) -> bool {
        match self {
            Self::Media(MediaFetchError::Request(error)) => {
                error.is_connect() || error.is_timeout()
            }
            Self::Media(MediaFetchError::UnexpectedStatus(status)) => {
                matches!(
                    *status,
                    StatusCode::FORBIDDEN | StatusCode::TOO_MANY_REQUESTS
                ) || status.is_server_error()
            }
            _ => false,
        }
    }
}

use axum::response::Response;

pub fn into_response(delivery: DeliveryResult) -> Response {
    let mut response = Response::new(delivery.body);
    *response.status_mut() = delivery.status;
    *response.headers_mut() = delivery.headers;
    response
}

use axum::body::BodyDataStream;
use std::{
    pin::Pin,
    task::{Context, Poll},
};
use tokio::sync::OwnedSemaphorePermit;
use tokio_stream::Stream;

struct SessionStream {
    inner: BodyDataStream,
    _permit: OwnedSemaphorePermit,
}

impl Stream for SessionStream {
    type Item = Result<bytes::Bytes, axum::Error>;

    fn poll_next(mut self: Pin<&mut Self>, cx: &mut Context<'_>) -> Poll<Option<Self::Item>> {
        Pin::new(&mut self.inner).poll_next(cx)
    }
}

pub(super) fn hold(body: Body, permit: OwnedSemaphorePermit) -> Body {
    Body::from_stream(SessionStream {
        inner: body.into_data_stream(),
        _permit: permit,
    })
}

use std::time::{Duration, Instant};

pub(crate) struct TransferStats {
    bytes: u64,
    elapsed: Duration,
}

impl TransferStats {
    pub(crate) fn since(bytes: u64, started_at: Instant) -> Self {
        Self {
            bytes,
            elapsed: started_at.elapsed(),
        }
    }

    pub(crate) fn elapsed_ms(&self) -> u128 {
        self.elapsed.as_millis()
    }

    pub(crate) fn average_mbps(&self) -> f64 {
        let seconds = self.elapsed.as_secs_f64();
        if seconds == 0.0 {
            return 0.0;
        }

        self.bytes as f64 * 8.0 / seconds / 1_000_000.0
    }
}
