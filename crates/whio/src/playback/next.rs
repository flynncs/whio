use std::sync::Arc;

use async_trait::async_trait;
use uuid::Uuid;

use crate::library::{
    catalogue::{LibraryService, MAX_PAGE_LIMIT, PageLimit, TrackListFilter, TrackOrder},
    domain::{AlbumId, TrackId},
};
use crate::queue::{RestoreQueueService, RestoreQueueSnapshot};

#[async_trait]
pub trait NextTracks: Send + Sync {
    async fn next(&self, user: Option<Uuid>, track_id: &TrackId, count: usize) -> Vec<TrackId>;
}

pub struct CatalogueNextTracks {
    queue: Arc<RestoreQueueService>,
    library: Arc<LibraryService>,
}

enum QueueSelection {
    Selected(Vec<TrackId>),
    Absent,
    Failed,
}

impl CatalogueNextTracks {
    pub fn new(queue: Arc<RestoreQueueService>, library: Arc<LibraryService>) -> Self {
        Self { queue, library }
    }

    async fn next_in_queue(
        &self,
        user: Option<Uuid>,
        track_id: &TrackId,
        count: usize,
    ) -> QueueSelection {
        let Some(user) = user else {
            return QueueSelection::Absent;
        };
        match self.queue.read(user).await {
            Ok(Some(snapshot)) => match queue_successors(&snapshot, track_id, count) {
                Some(successors) => QueueSelection::Selected(successors),
                None => QueueSelection::Absent,
            },
            Ok(None) => QueueSelection::Absent,
            Err(error) => {
                tracing::debug!(error = %error, "playback prefetch could not read the restore queue");
                QueueSelection::Failed
            }
        }
    }

    async fn next_in_album(
        &self,
        user: Option<Uuid>,
        track_id: &TrackId,
        count: usize,
    ) -> Vec<TrackId> {
        let Some(album_id) = self.album_id(user, track_id).await else {
            return Vec::new();
        };
        let limit = PageLimit::new(MAX_PAGE_LIMIT).expect("album page limit");
        let mut successors = Vec::new();
        let mut offset = 0u32;
        let mut found = false;
        loop {
            let page = match self
                .library
                .album_track_page(
                    &album_id,
                    offset,
                    limit,
                    TrackOrder::Track,
                    &TrackListFilter::new(),
                    user.as_ref(),
                )
                .await
            {
                Ok(page) => page,
                Err(error) => {
                    tracing::debug!(error = %error, "playback prefetch could not read the album");
                    return Vec::new();
                }
            };

            let items = page.items();
            if found {
                successors.extend(items.iter().map(|view| view.track().id().clone()));
            } else if let Some(index) = items.iter().position(|view| view.track().id() == track_id)
            {
                found = true;
                successors.extend(
                    items[index + 1..]
                        .iter()
                        .map(|view| view.track().id().clone()),
                );
            }

            if found && successors.len() >= count {
                successors.truncate(count);
                return successors;
            }
            offset += items.len() as u32;
            if items.is_empty() || offset >= page.total() {
                return successors;
            }
        }
    }

    async fn album_id(&self, user: Option<Uuid>, track_id: &TrackId) -> Option<AlbumId> {
        match self
            .library
            .track_views(std::slice::from_ref(track_id), user.as_ref())
            .await
        {
            Ok(views) => views
                .into_iter()
                .next()?
                .album()
                .map(|album| album.id().clone()),
            Err(error) => {
                tracing::debug!(error = %error, "playback prefetch could not read the track");
                None
            }
        }
    }
}

#[async_trait]
impl NextTracks for CatalogueNextTracks {
    async fn next(&self, user: Option<Uuid>, track_id: &TrackId, count: usize) -> Vec<TrackId> {
        if count == 0 {
            return Vec::new();
        }
        match self.next_in_queue(user, track_id, count).await {
            QueueSelection::Selected(successors) => successors,
            QueueSelection::Failed => Vec::new(),
            QueueSelection::Absent => self.next_in_album(user, track_id, count).await,
        }
    }
}

fn queue_successors(
    snapshot: &RestoreQueueSnapshot,
    track_id: &TrackId,
    count: usize,
) -> Option<Vec<TrackId>> {
    let entries = snapshot.entries();
    let current = snapshot
        .current_index()
        .and_then(|index| usize::try_from(index).ok())
        .filter(|index| {
            entries
                .get(*index)
                .is_some_and(|entry| entry.track_id() == track_id)
        });
    let start = current.or_else(|| {
        entries
            .iter()
            .position(|entry| entry.track_id() == track_id)
    })?;
    Some(
        entries[start + 1..]
            .iter()
            .take(count)
            .map(|entry| entry.track_id().clone())
            .collect(),
    )
}
