use std::sync::Arc;

use sqlx::PgPool;

use crate::library::availability::ProviderRegistry;

mod catalogue;
pub mod decode;
mod enrichment;
mod libraries;
mod library;
mod reports;
pub(crate) mod schema;
mod sources;
mod state;
mod track_merge;

pub use libraries::PostgresLibraryStore;

#[cfg(all(test, feature = "postgres-integration"))]
#[path = "test_migrations.rs"]
mod test_migrations;
pub struct PostgresTrackRepository {
    pool: PgPool,
    providers: Arc<ProviderRegistry>,
}

pub(crate) type PgStore = PostgresTrackRepository;

impl PostgresTrackRepository {
    pub fn new(pool: PgPool) -> Self {
        Self {
            pool,
            providers: Arc::new(ProviderRegistry::builtin()),
        }
    }
    pub fn with_registry(mut self, registry: ProviderRegistry) -> Self {
        self.providers = Arc::new(registry);
        self
    }

    pub fn pool(&self) -> &PgPool {
        &self.pool
    }

    pub(crate) fn library_provider_ids(&self) -> Vec<String> {
        self.providers
            .library_ids()
            .into_iter()
            .map(str::to_owned)
            .collect()
    }
}
