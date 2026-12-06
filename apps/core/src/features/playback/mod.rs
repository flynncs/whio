pub mod activity;
pub(crate) mod api;
pub mod cache;
pub mod delivery;
mod domain;
pub mod media;
mod next;
mod ports;
mod prefetch;
pub mod providers;
mod service;
mod source;
pub mod transcode;

pub use activity::{ActivityError, PlaybackActivityService};
pub use delivery::{DeliveryError, DeliveryResult};
pub use domain::{
    ActivityInputError, ActivitySession, LocalMedia, MediaMetadata, PlayableMedia, PlaybackClient,
    PlaybackRate, PlaybackReport, PlaybackState, PlaybackUrl, ValidationError,
};
pub use next::{CatalogueNextTracks, NextTracks};
pub use ports::{PlaybackDelivery, PlaybackProvider, TrackDurationError, TrackDurations};
pub use service::{PlaybackError, ResolvedPlayback, StreamingService};
pub use source::{LocalSource, PlaybackSource, SourceKey, YoutubeSource};
pub use transcode::{
    AudioCodec, ClientCapabilities, ClientFormat, ClientFormats, CodecLimitation, CodecProfileRule,
    Container, DecisionOutcome, DeliveryProtocol, DirectPlayProfileRule, LimitationComparison,
    LimitationName, Representation, SourceAudio, StreamInfo, StreamRequest, TokenError,
    TranscodeSigner, TranscodeSpec, TranscodeTokenClaims, TranscodingProfileRule,
    evaluate_decision,
};
