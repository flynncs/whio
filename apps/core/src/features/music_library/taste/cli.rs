//! `whio-cli taste ...`: recompute, inspect, and import taste history.

use std::path::Path;

use sqlx::PgPool;

use crate::platform::clock::Clock;

use super::{TasteError, TasteProfileService};

pub async fn recompute(pool: &PgPool, user: &str) -> Result<(), TasteError> {
    let service = TasteProfileService::from_pool(pool.clone(), Clock::system());
    let user_id = service.resolve_user_id(user).await?;
    let profile = service.recompute_for_user(user_id).await?;

    println!(
        "recomputed taste profile for {} ({}) at {} [short_tracks={}, long_tracks={}, buckets={}, cooldowns={}, suppressed={}, cold_start={}]",
        user,
        profile.user_id,
        profile.computed_at.to_rfc3339(),
        profile.short_term.top_tracks.len(),
        profile.long_term.top_tracks.len(),
        profile.time_buckets.len(),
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
