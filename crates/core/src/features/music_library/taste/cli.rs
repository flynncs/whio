//! `whio-cli taste ...`: recompute, inspect, and import taste history.

use std::{path::Path, sync::Arc};

use sqlx::PgPool;

use crate::{
    features::{
        managed_playlists::ManagedPlaylistKind,
        music_library::playlists::templates::all_personalized_provisions_for_user,
    },
    integrations::llm::client::LlmChatClient,
    platform::clock::Clock,
};

use super::{TasteError, TasteProfileService};

pub async fn recompute(
    pool: &PgPool,
    user: &str,
    llm: Option<Arc<dyn LlmChatClient>>,
) -> Result<(), TasteError> {
    let mut service = TasteProfileService::from_pool(pool.clone(), Clock::system());
    if let Some(client) = llm {
        service = service.with_llm(client);
    }
    let user_id = service.resolve_user_id(user).await?;
    let clusters = service.recompute_clusters_for_user(user_id).await?;
    let profile = match service.get_profile(user_id).await? {
        Some(existing) => existing,
        None => service.recompute_for_user(user_id).await?,
    };

    let playlists =
        crate::features::managed_playlists::ManagedPlaylistService::from_pool(pool.clone());
    let mut provisioned = 0_usize;
    match all_personalized_provisions_for_user(profile.user_id, Some(&profile), profile.computed_at)
    {
        Ok(items) => {
            let daily_mix_count = items
                .iter()
                .filter(|item| item.kind == ManagedPlaylistKind::DailyMix)
                .count();
            for item in items {
                match playlists.provision(&item).await {
                    Ok(_) => provisioned += 1,
                    Err(error) => tracing::warn!(
                        %error,
                        template_key = item.template_key.as_str(),
                        "failed to provision personalized playlist"
                    ),
                }
            }
            if let Err(error) = playlists
                .disable_excess_daily_mixes(profile.user_id, daily_mix_count)
                .await
            {
                tracing::warn!(
                    %error,
                    user_id = %profile.user_id,
                    "failed to disable excess daily mix playlists"
                );
            }
        }
        Err(error) => {
            tracing::warn!(%error, "failed to construct personalized playlist provisions")
        }
    }

    println!(
        "recomputed taste profile for {} ({}) at {} [short_tracks={}, long_tracks={}, buckets={}, clusters={}, provisioned_playlists={}, cooldowns={}, suppressed={}, cold_start={}]",
        user,
        profile.user_id,
        profile.computed_at.to_rfc3339(),
        profile.short_term.top_tracks.len(),
        profile.long_term.top_tracks.len(),
        profile.time_buckets.len(),
        clusters.len(),
        provisioned,
        profile.cooldown_track_ids.len(),
        profile.suppressed_track_ids.len(),
        profile.source_stats.cold_start,
    );

    Ok(())
}

pub async fn show(pool: &PgPool, user: &str) -> Result<(), TasteError> {
    let service = TasteProfileService::from_pool(pool.clone(), Clock::system());
    let user_id = service.resolve_user_id(user).await?;

    let Some(profile) = service.get_profile(user_id).await? else {
        println!("no taste profile computed yet for {user} ({user_id})");
        return Ok(());
    };

    let json = serde_json::to_string_pretty(&profile)
        .map_err(|error| TasteError::Store(error.to_string()))?;
    println!("{json}");

    Ok(())
}

pub async fn import_history(pool: &PgPool, user: &str, file: &Path) -> Result<(), TasteError> {
    let service = TasteProfileService::from_pool(pool.clone(), Clock::system());
    let user_id = service.resolve_user_id(user).await?;
    let bytes = std::fs::read(file).map_err(|error| {
        TasteError::InvalidImportPayload(format!("failed to read {}: {error}", file.display()))
    })?;

    let summary = service.import_history(user_id, &bytes).await?;
    let profile = service.recompute_for_user(user_id).await?;

    println!(
        "imported history for {} ({}): imported={}, duplicates={}, unmatched={}; profile tracks={}",
        user,
        user_id,
        summary.imported,
        summary.duplicates,
        summary.unmatched,
        profile.long_term.top_tracks.len(),
    );

    Ok(())
}
