//! `whio-cli playlists ...`: provision the starter catalog, refresh managed
//! playlists now, and show a playlist's refresh runs.

use chrono::{TimeDelta, Utc};

use crate::features::music_library::domain::PlaylistId;

use super::{
    EditorialRefresher, ManagedPlaylistError, ManagedPlaylistService, RefreshError, RefreshOutcome,
    refresh::is_editorial,
};

/// Runs shown by `playlists runs` when no count is given.
pub const DEFAULT_RUNS: u32 = 20;
/// The most playlists `playlists refresh all` reads.
const REFRESH_ALL_LIMIT: u32 = 1_000;

/// Which playlists `playlists refresh` refreshes.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum RefreshTarget {
    All,
    One(PlaylistId),
}

impl RefreshTarget {
    pub fn parse(raw: &str) -> Option<Self> {
        if raw == "all" {
            return Some(Self::All);
        }
        raw.parse::<uuid::Uuid>()
            .ok()
            .map(|id| Self::One(PlaylistId::from_uuid(id)))
    }
}

pub async fn provision_starter(
    service: &ManagedPlaylistService,
) -> Result<(), ManagedPlaylistError> {
    for playlist in service.provision_starter().await? {
        println!(
            "{}\t{}\t{}\tnext refresh {}",
            playlist.playlist_id,
            playlist.template_key.as_str(),
            playlist.name,
            playlist.next_refresh_at.to_rfc3339(),
        );
    }
    Ok(())
}

/// Refreshes now, regardless of when each playlist is next due. Every
/// playlist is attempted; the error is the last one, after all have run.
pub async fn refresh(
    refresher: &EditorialRefresher,
    target: RefreshTarget,
) -> Result<(), RefreshError> {
    let ids = match target {
        RefreshTarget::One(id) => vec![id],
        RefreshTarget::All => refresher
            .playlists()
            .list_due_at(Utc::now() + TimeDelta::days(36_500), REFRESH_ALL_LIMIT)
            .await?
            .into_iter()
            .filter(|playlist| is_editorial(playlist.kind))
            .map(|playlist| playlist.playlist_id)
            .collect(),
    };

    let mut failure = None;
    for id in ids {
        match refresher.refresh(&id).await {
            Ok(RefreshOutcome::Refreshed { tracks, status }) => {
                println!("{id}\t{}\t{tracks} tracks", status.as_str());
            }
            Ok(RefreshOutcome::Skipped(reason)) => println!("{id}\tskipped\t{reason:?}"),
            Err(error) => {
                println!("{id}\tfailed\t{error}");
                failure = Some(error);
            }
        }
    }
    failure.map_or(Ok(()), Err)
}

pub async fn runs(
    service: &ManagedPlaylistService,
    playlist_id: &PlaylistId,
    limit: u32,
) -> Result<(), ManagedPlaylistError> {
    for run in service.list_runs(playlist_id, limit).await? {
        println!(
            "{}\t{}\t{}\t{}\t{}",
            run.started_at.to_rfc3339(),
            run.status.as_str(),
            run.tracks_written
                .map_or_else(|| "-".to_owned(), |count| format!("{count} tracks")),
            run.summary_json
                .map_or_else(|| "-".to_owned(), |summary| summary.to_string()),
            run.error_message.unwrap_or_default(),
        );
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn refresh_targets_are_all_or_a_playlist_id() {
        assert_eq!(RefreshTarget::parse("all"), Some(RefreshTarget::All));
        let id = uuid::Uuid::now_v7();
        assert_eq!(
            RefreshTarget::parse(&id.to_string()),
            Some(RefreshTarget::One(PlaylistId::from_uuid(id)))
        );
        assert_eq!(RefreshTarget::parse("everything"), None);
    }
}
