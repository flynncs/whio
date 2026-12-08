use axum::{
    body::Body,
    http::{HeaderMap, StatusCode},
};

use super::range::RangeError;
use crate::features::playback::TrackDurationError;
use crate::features::playback::media::MediaFetchError;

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
