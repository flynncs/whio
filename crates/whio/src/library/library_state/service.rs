use std::sync::Arc;

use uuid::Uuid;

use crate::library::{
    domain::{AlbumId, ArtistId, Starred, StateTarget, TrackId},
    storage::{PostgresTrackRepository, TrackRepositoryError},
};

#[derive(Debug, thiserror::Error)]
pub enum LibraryStateError {
    #[error("track repository failed")]
    Repository(#[source] TrackRepositoryError),
}

pub struct LibraryStateService {
    store: Option<Arc<PostgresTrackRepository>>,
}

impl LibraryStateService {
    pub fn new(store: Arc<PostgresTrackRepository>) -> Self {
        Self { store: Some(store) }
    }

    pub fn disabled() -> Self {
        Self { store: None }
    }

    pub async fn starred(&self, user: Uuid) -> Result<Starred, LibraryStateError> {
        let Some(store) = &self.store else {
            return Ok(Starred::new(Vec::new(), Vec::new(), Vec::new()));
        };
        store
            .starred(user)
            .await
            .map_err(LibraryStateError::Repository)
    }

    pub async fn set_starred(
        &self,
        user: Uuid,
        target: StateTarget<'_>,
        starred: bool,
    ) -> Result<(), LibraryStateError> {
        let Some(store) = &self.store else {
            return Ok(());
        };
        let exists = match target {
            StateTarget::Track(id) => store
                .find_track(id)
                .await
                .map_err(LibraryStateError::Repository)?
                .is_some(),
            StateTarget::Album(id) => store
                .find_album(id)
                .await
                .map_err(LibraryStateError::Repository)?
                .is_some(),
            StateTarget::Artist(id) => store
                .find_artist(id, Some(user))
                .await
                .map_err(LibraryStateError::Repository)?
                .is_some(),
        };
        if !exists {
            return Ok(());
        }
        store
            .set_starred(user, target, starred)
            .await
            .map_err(LibraryStateError::Repository)
    }

    pub async fn set_rating(
        &self,
        user: Uuid,
        target: StateTarget<'_>,
        rating: Option<u8>,
    ) -> Result<(), LibraryStateError> {
        let Some(store) = &self.store else {
            return Ok(());
        };
        store
            .set_rating(user, target, rating)
            .await
            .map_err(LibraryStateError::Repository)
    }

    pub async fn rate_id(
        &self,
        user: Uuid,
        raw_id: &str,
        rating: Option<u8>,
    ) -> Result<bool, LibraryStateError> {
        let Some(store) = &self.store else {
            return Ok(false);
        };
        if let Ok(id) = raw_id.parse::<TrackId>()
            && store
                .find_track(&id)
                .await
                .map_err(LibraryStateError::Repository)?
                .is_some()
        {
            self.set_rating(user, StateTarget::Track(&id), rating)
                .await?;
            return Ok(true);
        }
        if let Ok(id) = raw_id.parse::<AlbumId>()
            && store
                .find_album(&id)
                .await
                .map_err(LibraryStateError::Repository)?
                .is_some()
        {
            self.set_rating(user, StateTarget::Album(&id), rating)
                .await?;
            return Ok(true);
        }
        if let Ok(id) = raw_id.parse::<ArtistId>()
            && store
                .find_artist(&id, Some(user))
                .await
                .map_err(LibraryStateError::Repository)?
                .is_some()
        {
            self.set_rating(user, StateTarget::Artist(&id), rating)
                .await?;
            return Ok(true);
        }
        Ok(false)
    }
}
