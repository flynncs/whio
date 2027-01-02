use std::sync::Arc;

use tokio::sync::Semaphore;
use uuid::Uuid;

use crate::library::domain::TrackId;
use crate::platform::request::RequestContext;
use crate::playback::{ResolvedPlayback, SourceKey, StreamDelivery};

use super::{next::CatalogueNextTracks, service::SourceResolver};

const MAX_IN_FLIGHT: usize = 2;

pub(super) struct Prefetch {
    next: Arc<CatalogueNextTracks>,
    resolver: SourceResolver,
    delivery: Arc<StreamDelivery>,
    count: usize,
    in_flight: Arc<Semaphore>,
}

impl Prefetch {
    pub(super) fn new(
        next: Arc<CatalogueNextTracks>,
        resolver: SourceResolver,
        delivery: Arc<StreamDelivery>,
        count: usize,
    ) -> Self {
        Self {
            next,
            resolver,
            delivery,
            count,
            in_flight: Arc::new(Semaphore::new(MAX_IN_FLIGHT)),
        }
    }

    pub(super) fn after(
        self: &Arc<Self>,
        track_id: TrackId,
        user: Option<Uuid>,
        context: RequestContext,
    ) {
        if self.count == 0 {
            return;
        }
        let prefetch = Arc::clone(self);
        tokio::spawn(async move {
            prefetch.warm_next(track_id, user, context).await;
        });
    }

    async fn warm_next(
        self: &Arc<Self>,
        track_id: TrackId,
        user: Option<Uuid>,
        context: RequestContext,
    ) {
        for next in self.next.next(user, &track_id, self.count).await {
            let Ok(permit) = Arc::clone(&self.in_flight).try_acquire_owned() else {
                continue;
            };
            let prefetch = Arc::clone(self);
            let context = context.clone();
            tokio::spawn(async move {
                prefetch.warm_track(next, user, context).await;
                drop(permit);
            });
        }
    }

    #[tracing::instrument(skip_all, fields(track_id = %track_id, count = self.count, outcome))]
    async fn warm_track(&self, track_id: TrackId, user: Option<Uuid>, context: RequestContext) {
        let outcome = self.warm_source(&track_id, user, &context).await;
        tracing::Span::current().record("outcome", outcome);
    }

    async fn warm_source(
        &self,
        track_id: &TrackId,
        user: Option<Uuid>,
        context: &RequestContext,
    ) -> &'static str {
        let candidates = match self.resolver.candidates(track_id).await {
            Ok(candidates) => candidates,
            Err(error) => {
                tracing::debug!(error = %error, "playback prefetch could not list sources");
                return "candidates_failed";
            }
        };
        let Some(source) = candidates.first() else {
            return "no_source";
        };
        let key = SourceKey::new(source);
        if self.delivery.is_cached(&key) {
            return "cached";
        }
        let resolved = match self
            .resolver
            .resolve_source(source, user.as_ref(), context)
            .await
        {
            Ok(Some(resolved)) => resolved,
            Ok(None) => return "unresolved",
            Err(error) => {
                tracing::debug!(error = %error, "playback prefetch could not resolve the source");
                return "resolve_failed";
            }
        };
        if !matches!(resolved, ResolvedPlayback::Remote(_)) {
            return "local";
        }
        match self.delivery.warm(&key, &resolved).await {
            Ok(()) => "warmed",
            Err(error) => {
                tracing::debug!(error = %error, "playback prefetch could not warm the source");
                "warm_failed"
            }
        }
    }
}
