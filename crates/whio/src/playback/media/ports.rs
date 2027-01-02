use std::{path::PathBuf, pin::Pin, sync::Arc};

use async_trait::async_trait;
use bytes::Bytes;
use tokio::sync::{Notify, watch};
use tokio_stream::Stream;

use crate::platform::http::FetchError as MediaFetchError;
use crate::playback::PlayableMedia;
use crate::playback::{DeliveryError, Representation, TranscodeSpec};

#[derive(Debug, Clone)]
pub struct MediaInfo {
    pub content_length: u64,
    pub supports_ranges: bool,
    pub content_type: Option<String>,
}

pub type MediaByteStream = Pin<Box<dyn Stream<Item = Result<Bytes, MediaFetchError>> + Send>>;

pub struct MediaBody {
    pub content_length: Option<u64>,
    pub chunks: MediaByteStream,
}

pub type ConversionByteStream = Pin<Box<dyn Stream<Item = Result<Bytes, DeliveryError>> + Send>>;

pub enum ConversionInput {
    Stream(ConversionByteStream),
    Path(std::path::PathBuf),
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ConversionTarget {
    pub representation: Representation,
    pub time_offset_seconds: Option<u32>,
    pub rate_constrained: bool,
}

impl ConversionTarget {
    pub fn new(representation: Representation) -> Self {
        Self {
            representation,
            time_offset_seconds: None,
            rate_constrained: false,
        }
    }
}

#[async_trait]
pub trait MediaFetcher: Send + Sync {
    async fn probe(&self, media: &PlayableMedia) -> Result<MediaInfo, MediaFetchError>;

    async fn open_continuous(&self, media: &PlayableMedia) -> Result<MediaBody, MediaFetchError>;
}

#[async_trait]
pub trait Converter: Send + Sync {
    fn available(&self) -> bool;

    async fn start(
        &self,
        input: ConversionInput,
        target: ConversionTarget,
    ) -> Result<MediaBody, DeliveryError>;
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum HlsRunState {
    Running,
    Complete,
    Failed,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct HlsSegmentRequest {
    pub spec: TranscodeSpec,
    pub start_segment: u32,
    pub segment_duration_seconds: u32,
    pub output_dir: PathBuf,
    pub init_filename: String,
    pub playlist_filename: String,
}

pub struct HlsSegmentRun {
    state: watch::Receiver<HlsRunState>,
    cancel: Arc<Notify>,
}

impl HlsSegmentRun {
    pub fn new(state: watch::Receiver<HlsRunState>, cancel: Arc<Notify>) -> Self {
        Self { state, cancel }
    }

    pub fn state(&self) -> HlsRunState {
        *self.state.borrow()
    }

    pub fn subscribe(&self) -> watch::Receiver<HlsRunState> {
        self.state.clone()
    }
}

impl Drop for HlsSegmentRun {
    fn drop(&mut self) {
        self.cancel.notify_one();
    }
}

#[derive(Debug, PartialEq, Eq, Clone)]
pub struct ByteRange {
    pub start: u64,
    pub end: u64,
}

impl ByteRange {
    pub fn start(&self) -> u64 {
        self.start
    }

    pub fn end(&self) -> u64 {
        self.end
    }

    pub fn is_empty(&self) -> bool {
        self.start > self.end
    }

    pub fn len(&self) -> u64 {
        self.end - self.start + 1
    }
}
