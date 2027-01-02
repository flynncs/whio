use std::{
    collections::{BTreeMap, BTreeSet},
    sync::{Arc, Mutex},
    time::Duration,
};

use async_trait::async_trait;
use chrono::{DateTime, Utc};

use crate::library::domain::SourceIdentity;
use crate::metadata::{
    domain::FieldId,
    service::{DocumentError, DocumentOutcome, MetadataProfile},
};

pub const CAPABILITY_TTL: Duration = Duration::from_secs(5 * 60);

#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum CapabilityError {
    #[error("the resolver is not configured")]
    Disabled,
    #[error("the resolver could not be reached")]
    Unavailable,
    #[error("the resolver answered malformed capabilities")]
    InvalidData,
}

#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct Snapshot {
    providers: BTreeSet<String>,
}

impl Snapshot {
    pub fn new(providers: impl IntoIterator<Item = String>) -> Self {
        Self {
            providers: providers.into_iter().collect(),
        }
    }

    pub fn advertised(&self, provider_id: &str) -> bool {
        self.providers.contains(provider_id)
    }

    pub fn enabled_sources(&self, order: &[String]) -> Vec<String> {
        order
            .iter()
            .filter(|id| self.advertised(id))
            .cloned()
            .collect()
    }
}

#[async_trait]
pub trait DocumentProvider: Send + Sync {
    fn provider_id(&self) -> &str;
    async fn advertised(&self) -> Result<bool, CapabilityError>;
    async fn fetch(
        &self,
        source: &SourceIdentity,
        profile: &MetadataProfile,
        language: &str,
        fields: &[FieldId],
    ) -> Result<DocumentOutcome, DocumentError>;
}

#[derive(Debug, thiserror::Error)]
#[error("document provider `{0}` is registered twice")]
pub struct DuplicateProvider(pub String);

pub struct DocumentProviders {
    providers: BTreeMap<String, Arc<dyn DocumentProvider>>,
}

impl DocumentProviders {
    pub fn new(providers: Vec<Arc<dyn DocumentProvider>>) -> Result<Self, DuplicateProvider> {
        let mut registered = BTreeMap::new();
        for provider in providers {
            let id = provider.provider_id().to_owned();
            if registered.insert(id.clone(), provider).is_some() {
                return Err(DuplicateProvider(id));
            }
        }
        Ok(Self {
            providers: registered,
        })
    }

    pub async fn fetch(
        &self,
        source: &SourceIdentity,
        profile: &MetadataProfile,
        language: &str,
        fields: &[FieldId],
    ) -> Result<DocumentOutcome, DocumentError> {
        self.providers
            .get(source.provider_id().as_str())
            .ok_or(DocumentError::Unsupported)?
            .fetch(source, profile, language, fields)
            .await
    }

    pub async fn advertised_snapshot(&self) -> Result<Snapshot, CapabilityError> {
        if self.providers.is_empty() {
            return Err(CapabilityError::Disabled);
        }
        let mut advertised = Vec::new();
        let mut reached = false;
        for (id, provider) in &self.providers {
            match provider.advertised().await {
                Ok(true) => {
                    reached = true;
                    advertised.push(id.clone());
                }
                Ok(false) => reached = true,
                Err(_) => {}
            }
        }
        if reached {
            Ok(Snapshot::new(advertised))
        } else {
            Err(CapabilityError::Unavailable)
        }
    }
}

pub struct CapabilitySnapshot {
    providers: Arc<DocumentProviders>,
    ttl: Duration,
    held: Mutex<Option<(DateTime<Utc>, Snapshot)>>,
}

impl CapabilitySnapshot {
    pub fn new(providers: Arc<DocumentProviders>, ttl: Duration) -> Self {
        Self {
            providers,
            ttl,
            held: Mutex::new(None),
        }
    }

    pub fn held(&self, now: DateTime<Utc>) -> Option<Snapshot> {
        let guard = self.held.lock().ok()?;
        let (fetched_at, snapshot) = guard.as_ref()?;
        let age = now.signed_duration_since(*fetched_at).num_seconds();
        (age >= 0 && age < self.ttl.as_secs() as i64).then(|| snapshot.clone())
    }

    pub async fn current(&self, now: DateTime<Utc>) -> Result<Snapshot, CapabilityError> {
        if let Some(snapshot) = self.held(now) {
            return Ok(snapshot);
        }
        let snapshot = self.providers.advertised_snapshot().await?;
        if let Ok(mut guard) = self.held.lock() {
            *guard = Some((now, snapshot.clone()));
        }
        Ok(snapshot)
    }

    pub async fn advertised(&self, provider_id: &str, now: DateTime<Utc>) -> bool {
        self.current(now)
            .await
            .is_ok_and(|s| s.advertised(provider_id))
    }

    pub async fn enabled_sources(&self, order: &[String], now: DateTime<Utc>) -> Vec<String> {
        self.current(now)
            .await
            .map(|s| s.enabled_sources(order))
            .unwrap_or_default()
    }
}
