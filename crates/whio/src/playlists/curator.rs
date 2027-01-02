//! Port for LLM-assisted or deterministic playlist curation.

use std::collections::HashMap;

use async_trait::async_trait;
use thiserror::Error;
use uuid::Uuid;

use crate::library::catalogue::CatalogueCandidate;
use crate::library::domain::TrackId;
use crate::playlists::managed::ManagedPlaylistKind;
use crate::playlists::taste::UserTasteProfile;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CuratedCandidateRef {
    pub handle: String,
    pub track_id: Option<TrackId>,
    pub external_id: Option<String>,
    pub title: String,
    pub primary_artist: String,
    pub familiar: bool,
}

#[derive(Debug, Clone)]
pub struct CurationRequest {
    pub user_id: Uuid,
    pub playlist_name: String,
    pub kind: ManagedPlaylistKind,
    pub prompt: Option<String>,
    pub target_tracks: usize,
    pub min_tracks: usize,
    pub familiarity_ratio: Option<(f64, f64)>,
    pub obscurity_level: f64,
    pub taste_profile: Option<UserTasteProfile>,
    pub initial_crate: Vec<CuratedCandidateRef>,
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct CurationMetrics {
    pub llm_model: Option<String>,
    pub llm_tokens_in: u32,
    pub llm_tokens_out: u32,
    pub tool_calls_count: u32,
    pub degraded_to_fallback: bool,
}

#[derive(Debug, Clone)]
pub struct CurationResult {
    pub title: Option<String>,
    pub description: Option<String>,
    pub selected: Vec<CuratedCandidateRef>,
    pub provider_candidates: HashMap<String, CatalogueCandidate>,
    pub metrics: CurationMetrics,
    pub rationale: serde_json::Value,
}

#[derive(Debug, Clone, PartialEq, Eq, Error)]
pub enum CurationError {
    #[error("curator is disabled")]
    Disabled,

    #[error("curator failed: {0}")]
    Failed(String),

    #[error("curator returned too few valid tracks ({found}, minimum {min})")]
    TooFewTracks { found: usize, min: usize },
}

#[async_trait]
pub trait PlaylistCuratorPort: Send + Sync {
    async fn curate(&self, request: &CurationRequest) -> Result<CurationResult, CurationError>;
}
