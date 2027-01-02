use std::sync::Arc;

use crate::library::{
    domain::{SourceIdentity, TrackId},
    storage::{PostgresTrackRepository, TrackRepositoryError},
};

#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error)]
pub enum SourceQueryError {
    #[error("music library is unavailable")]
    Unavailable,
    #[error("music library contains invalid source data")]
    InvalidData,
}

impl From<TrackRepositoryError> for SourceQueryError {
    fn from(error: TrackRepositoryError) -> Self {
        match error {
            TrackRepositoryError::Unavailable => Self::Unavailable,
            TrackRepositoryError::Unsupported
            | TrackRepositoryError::InvalidData
            | TrackRepositoryError::UnknownLibraryId { .. } => Self::InvalidData,
        }
    }
}

/// Recorded library facts, not a promise that a file can still be opened.
pub struct RecordedLocalFile {
    pub path: Option<String>,
    pub missing: bool,
    pub content_type: Option<String>,
    pub suffix: Option<String>,
    pub container: Option<String>,
    pub codec: Option<String>,
    pub bitrate_kbps: Option<u32>,
    pub sample_rate_hz: Option<u32>,
    pub bit_depth: Option<u8>,
    pub channels: Option<u8>,
}

pub struct SourceQueries {
    store: Option<Arc<PostgresTrackRepository>>,
    #[cfg(test)]
    test_facts: Option<(
        SourceIdentity,
        Option<crate::library::storage::SourceFileFacts>,
    )>,
}

impl SourceQueries {
    pub fn new(store: Arc<PostgresTrackRepository>) -> Self {
        Self {
            store: Some(store),
            #[cfg(test)]
            test_facts: None,
        }
    }

    #[cfg(test)]
    pub fn with_test_facts(
        source: SourceIdentity,
        facts: Option<crate::library::storage::SourceFileFacts>,
    ) -> Self {
        Self {
            store: None,
            test_facts: Some((source, facts)),
        }
    }

    pub async fn candidates(
        &self,
        track: &TrackId,
    ) -> Result<Vec<SourceIdentity>, SourceQueryError> {
        let Some(store) = &self.store else {
            return Err(SourceQueryError::Unavailable);
        };
        store.find_sources(track).await.map_err(Into::into)
    }

    pub async fn recorded_local_file(
        &self,
        source: &SourceIdentity,
    ) -> Result<Option<RecordedLocalFile>, SourceQueryError> {
        #[cfg(test)]
        if let Some((expected, facts)) = &self.test_facts {
            assert_eq!(source, expected);
            return Ok(facts.clone().map(to_recorded_local_file));
        }
        let Some(store) = &self.store else {
            return Err(SourceQueryError::Unavailable);
        };
        store
            .find_source_file_facts(source)
            .await
            .map(|facts| facts.map(to_recorded_local_file))
            .map_err(Into::into)
    }
}

fn to_recorded_local_file(facts: crate::library::storage::SourceFileFacts) -> RecordedLocalFile {
    RecordedLocalFile {
        path: facts.path,
        missing: facts.missing_at.is_some(),
        content_type: facts.content_type,
        suffix: facts.suffix,
        container: facts.container,
        codec: facts.codec,
        bitrate_kbps: facts.bitrate_kbps,
        sample_rate_hz: facts.sample_rate_hz,
        bit_depth: facts.bit_depth,
        channels: facts.channels,
    }
}
