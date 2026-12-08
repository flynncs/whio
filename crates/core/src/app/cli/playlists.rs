//! `whio-cli playlists ...`: provision the starter catalog, refresh managed
//! playlists now, and show a playlist's refresh runs.

use std::time::Duration;

use chrono::{TimeDelta, Utc};
use sqlx::PgPool;

use crate::{
    app::music::{LibraryWiring, W4Dependencies, construct},
    features::{
        music_library::{catalogue::DedupMode, domain::PlaylistId},
        playlists::{
            PlaylistError,
            curators::{PersonalizedRefresher, is_personalized},
            managed::control::{
                DiscoverFilter, GeneratePromptInput, ManagedControlError,
                ManagedPlaylistControlService,
            },
            taste::{TasteError, TasteProfileService},
            templates::all_personalized_provisions_for_user,
        },
    },
};
use whio_platform::clock::Clock;

use crate::features::playlists::managed::{
    EditorialRefresher, ManagedPlaylistError, ManagedPlaylistKind, ManagedPlaylistService,
    ManagedPlaylistValidationError, RefreshError, RefreshOutcome, refresh::is_editorial,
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
    personalized: Option<&PersonalizedRefresher>,
    target: RefreshTarget,
) -> Result<(), RefreshError> {
    let ids = match target {
        RefreshTarget::One(id) => vec![id],
        RefreshTarget::All => refresher
            .playlists()
            .list_due_at(Utc::now() + TimeDelta::days(36_500), REFRESH_ALL_LIMIT)
            .await?
            .into_iter()
            .filter(|playlist| {
                is_editorial(playlist.kind)
                    || (personalized.is_some() && is_personalized(playlist.kind))
            })
            .map(|playlist| playlist.playlist_id)
            .collect(),
    };

    let mut failure = None;
    for id in ids {
        let managed = refresher.playlists().find(&id).await?;
        let use_personalized = managed.as_ref().is_some_and(|p| is_personalized(p.kind));
        let result = if use_personalized {
            match personalized {
                Some(p) => p.refresh(&id).await,
                None => Err(RefreshError::Failed(
                    "personalized refresher is not configured".to_owned(),
                )),
            }
        } else {
            refresher.refresh(&id).await
        };
        match result {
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

#[derive(Debug, thiserror::Error)]
pub enum PlaylistControlCliError {
    #[error(transparent)]
    Taste(#[from] TasteError),

    #[error(transparent)]
    Control(#[from] ManagedControlError),

    #[error(transparent)]
    Playlist(#[from] PlaylistError),

    #[error(transparent)]
    Managed(#[from] ManagedPlaylistError),

    #[error(transparent)]
    ManagedValidation(#[from] ManagedPlaylistValidationError),

    #[error("playlist `{0}` was not found")]
    NotFound(String),
}

pub async fn sync_personalized(pool: &PgPool, user: &str) -> Result<(), PlaylistControlCliError> {
    let taste = TasteProfileService::from_pool(pool.clone(), Clock::system());
    let user_id = taste.resolve_user_id(user).await?;
    let profile = taste.get_profile(user_id).await?;
    let playlists =
        crate::features::playlists::managed::ManagedPlaylistService::from_pool(pool.clone());

    let provisions = all_personalized_provisions_for_user(user_id, profile.as_ref(), Utc::now())?;
    let daily_mix_count = provisions
        .iter()
        .filter(|item| item.kind == ManagedPlaylistKind::DailyMix)
        .count();

    let mut synced = 0_usize;
    for item in &provisions {
        playlists.provision(item).await?;
        synced += 1;
    }
    let disabled_excess = playlists
        .disable_excess_daily_mixes(user_id, daily_mix_count)
        .await?;

    println!("synced={synced}\tdisabled_excess={disabled_excess}");
    Ok(())
}

pub async fn discover(
    pool: &PgPool,
    user: &str,
    query: Option<&str>,
) -> Result<(), PlaylistControlCliError> {
    let user_id = TasteProfileService::from_pool(pool.clone(), Clock::system())
        .resolve_user_id(user)
        .await?;
    let svc = ManagedPlaylistControlService::new(pool.clone(), Clock::system());
    let (items, total) = svc
        .discover(
            user_id,
            &DiscoverFilter {
                query: query.map(str::to_owned),
                kind: None,
                subscribed: None,
                limit: 50,
                offset: 0,
            },
        )
        .await?;
    println!("total={total}");
    for item in items {
        println!(
            "{}\t{}\t{}\ttracks={}\tsubscribed={}",
            item.playlist_id,
            item.kind.as_str(),
            item.name,
            item.entry_count,
            item.subscribed
        );
    }
    Ok(())
}

pub async fn generate(
    pool: &PgPool,
    user: &str,
    prompt: &str,
    name: Option<&str>,
    cadence_seconds: Option<u64>,
) -> Result<(), PlaylistControlCliError> {
    let user_id = TasteProfileService::from_pool(pool.clone(), Clock::system())
        .resolve_user_id(user)
        .await?;
    let svc = ManagedPlaylistControlService::new(pool.clone(), Clock::system());
    let created = svc
        .generate_prompt_playlist(
            user_id,
            GeneratePromptInput {
                prompt: prompt.to_owned(),
                name: name.map(str::to_owned),
                cadence_seconds,
                max_tracks: None,
            },
        )
        .await?;
    println!(
        "{}\t{}\tcadence={}s\tqueued",
        created.playlist_id, created.name, created.cadence_seconds
    );
    Ok(())
}

pub async fn fork(
    pool: &PgPool,
    user: &str,
    source_id: &PlaylistId,
    name: Option<&str>,
) -> Result<(), PlaylistControlCliError> {
    let user_id = TasteProfileService::from_pool(pool.clone(), Clock::system())
        .resolve_user_id(user)
        .await?;
    let music = construct(LibraryWiring {
        pool: pool.clone(),
        providers: Vec::new(),
        enabled_providers: Vec::new(),
        dedup_mode: DedupMode::Off,
        search_response_budget: Duration::from_secs(2),
        media_roots: Vec::new(),
        artwork_host_suffixes: Vec::new(),
        w4: W4Dependencies {
            metadata: None,
            artwork_cache: None,
            delivery: None,
        },
    });
    let detail = music
        .playlists
        .fork(user_id, source_id, name)
        .await?
        .ok_or_else(|| PlaylistControlCliError::NotFound(source_id.to_string()))?;
    println!(
        "{}\t{}\ttracks={}\teditable={}",
        detail.playlist.id(),
        detail.playlist.name(),
        detail.entries.len(),
        detail.editable
    );
    Ok(())
}

pub async fn subscribe(
    pool: &PgPool,
    user: &str,
    playlist_id: &PlaylistId,
    subscribed: bool,
) -> Result<(), PlaylistControlCliError> {
    let user_id = TasteProfileService::from_pool(pool.clone(), Clock::system())
        .resolve_user_id(user)
        .await?;
    let svc = ManagedPlaylistControlService::new(pool.clone(), Clock::system());
    let updated = svc
        .set_subscription(user_id, playlist_id, subscribed)
        .await?;
    println!("{playlist_id}\tsubscribed={updated}");
    Ok(())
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
