use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicU32, Ordering};

use rayon::prelude::*;

use crate::library::{
    domain::{
        AlbumMetadata, AlbumTrack, ArtistCredit, ProviderId, SourceIdentity, SourceScope,
        TrackMetadata, ValidationError,
    },
    storage::contracts::{CatalogueWrite, SourceFileFacts, SourceLookup, TrackRepositoryError},
};

use super::tags::{TagError, content_type_for_container, read_tags};

const AUDIO_EXTENSIONS: &[&str] = &[
    "flac", "mp3", "m4a", "mp4", "ogg", "oga", "opus", "wav", "aiff", "aif", "ape", "wv", "mpc",
];

pub const LOCAL_PROVIDER: &str = "local";

const SOURCE_FACTS_VERSION: u16 = 3;

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct ScanReport {
    pub indexed: usize,
    pub unchanged: usize,
    pub untagged: usize,
    pub failed: usize,
    pub missing: usize,
    pub unwalked: usize,
    pub empty: usize,
}

#[derive(Debug, thiserror::Error)]
pub enum ScanError {
    #[error("media root could not be read")]
    Unreadable,

    #[error("track repository failed: {0}")]
    Repository(#[from] TrackRepositoryError),
}

struct FoundFile {
    absolute: PathBuf,
    relative: String,
    size_bytes: u64,
    modified_at: Option<chrono::DateTime<chrono::Utc>>,
    suffix: Option<String>,
}

enum Prepared {
    Unchanged {
        relative: String,
    },
    Untagged {
        relative: String,
        reason: SkipReason,
    },
    Failed {
        relative: String,
        reason: SkipReason,
    },
    Ready(Box<PreparedTrack>),
}

#[derive(Debug, Clone, Copy)]
enum SkipReason {
    NoTags,
    MissingTitle,
    MissingArtist,
    Unreadable,
}

struct PreparedTrack {
    relative: String,
    facts: SourceFileFacts,
    external_id: String,
    metadata: TrackMetadata,
    album: Option<AlbumMetadata>,
    membership: Option<AlbumTrack>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ScanMode {
    Incremental,
    Full,
}

pub async fn scan(
    catalogue: &Arc<dyn CatalogueWrite>,
    sources: &Arc<dyn SourceLookup>,
    roots: &[PathBuf],
) -> Result<ScanReport, ScanError> {
    let progress = AtomicU32::new(0);

    scan_with(catalogue, sources, roots, ScanMode::Incremental, &progress).await
}

pub async fn scan_with(
    catalogue: &Arc<dyn CatalogueWrite>,
    sources: &Arc<dyn SourceLookup>,
    roots: &[PathBuf],
    mode: ScanMode,
    progress: &AtomicU32,
) -> Result<ScanReport, ScanError> {
    let provider = ProviderId::new(LOCAL_PROVIDER.to_owned())
        .expect("the local provider id is a valid identifier");
    let now = chrono::Utc::now();
    let mut report = ScanReport::default();
    let mut processed = 0u32;

    for root in roots {
        let scope = SourceScope::Named(root.display().to_string());
        let known = if mode == ScanMode::Full {
            HashMap::new()
        } else {
            known_paths(sources, &provider, &scope).await?
        };
        let root_path = root.clone();
        let prepared = tokio::task::spawn_blocking(move || {
            let found = walk(&root_path).ok()?;
            if found.is_empty() {
                return Some(Vec::new());
            }
            Some(
                found
                    .into_par_iter()
                    .map(|file| prepare(&known, file))
                    .collect::<Vec<Prepared>>(),
            )
        })
        .await
        .ok()
        .flatten();
        let Some(prepared) = prepared else {
            report.unwalked += 1;
            continue;
        };
        if prepared.is_empty() {
            report.empty += 1;
            continue;
        }
        let mut seen = Vec::with_capacity(prepared.len());

        for item in prepared {
            processed = processed.saturating_add(1);
            progress.store(processed, Ordering::SeqCst);

            match item {
                Prepared::Unchanged { relative } => {
                    seen.push(relative);
                    report.unchanged += 1;
                }
                Prepared::Untagged { relative, reason } => {
                    tracing::warn!(path = %relative, reason = ?reason, "library scan skipped an untagged file");
                    seen.push(relative);
                    report.untagged += 1;
                }
                Prepared::Failed { relative, reason } => {
                    tracing::warn!(path = %relative, reason = ?reason, "library scan failed to read a file");
                    seen.push(relative);
                    report.failed += 1;
                }
                Prepared::Ready(track) => {
                    let PreparedTrack {
                        relative,
                        facts,
                        external_id,
                        metadata,
                        album,
                        membership,
                    } = *track;

                    let source = SourceIdentity::new(provider.clone(), scope.clone(), external_id)
                        .expect("scanned identity is non-empty");

                    match index_track(catalogue, &source, &facts, metadata, album, membership).await
                    {
                        Ok(()) => {
                            seen.push(relative);
                            report.indexed += 1;
                        }
                        Err(error) => {
                            tracing::warn!(path = %relative, error = ?error, "library scan could not index a file");
                            seen.push(relative);
                            if matches!(
                                error,
                                ScanError::Repository(TrackRepositoryError::Unavailable)
                            ) {
                                return Err(error);
                            }
                            report.failed += 1;
                        }
                    }
                }
            }
        }

        report.missing += catalogue
            .reconcile_missing(&provider, &scope, &seen, now)
            .await?
            .marked_missing;
    }

    if !roots.is_empty() && report.unwalked == roots.len() {
        return Err(ScanError::Unreadable);
    }

    Ok(report)
}

async fn index_track(
    catalogue: &Arc<dyn CatalogueWrite>,
    source: &SourceIdentity,
    facts: &SourceFileFacts,
    metadata: TrackMetadata,
    album: Option<AlbumMetadata>,
    membership: Option<AlbumTrack>,
) -> Result<(), ScanError> {
    let stored = catalogue
        .index_source(source.clone(), metadata, facts)
        .await?;

    if let Some(album) = &album {
        let album = catalogue.resolve_or_create_album(album).await?;
        if let Some(membership) = membership {
            catalogue
                .set_album_track(album.id(), stored.id(), &membership)
                .await?;
        }
        catalogue.set_album_source(album.id(), source).await?;
    } else {
        catalogue.clear_album_track(stored.id()).await?;
    }

    Ok(())
}

fn prepare(known: &HashMap<String, SourceFileFacts>, file: FoundFile) -> Prepared {
    let mut facts = SourceFileFacts {
        path: Some(file.relative.clone()),
        size_bytes: file.size_bytes,
        modified_at: file.modified_at,
        missing_at: None,
        content_type: None,
        suffix: file.suffix,
        container: None,
        codec: None,
        bitrate_kbps: None,
        sample_rate_hz: None,
        bit_depth: None,
        channels: None,
        facts_version: SOURCE_FACTS_VERSION,
        acoustid_fingerprint: None,
    };

    if let Some(previous) = known.get(&file.relative)
        && previous.size_bytes == file.size_bytes
        && previous.modified_at.map(|time| time.timestamp_micros())
            == file.modified_at.map(|time| time.timestamp_micros())
        && previous.facts_version >= SOURCE_FACTS_VERSION
    {
        return Prepared::Unchanged {
            relative: file.relative,
        };
    }

    match read_tags(&file.absolute) {
        Ok(tags) => {
            let external_id = file.relative.clone();
            if tags.invalid_isrc {
                tracing::warn!(path = %file.relative, field = "isrc", "library scan dropped an invalid optional tag");
            }
            let album = match album_metadata(&tags) {
                Ok(album) => album,
                Err(()) => {
                    tracing::warn!(path = %file.relative, field = "album", "library scan dropped invalid album metadata");
                    None
                }
            };
            let membership = album.as_ref().and_then(|_| album_track(&tags));
            let acoustid_fingerprint = tags.acoustid_fingerprint.clone();
            let (primary, roles) = track_credits(&tags);

            if primary.is_empty() {
                return Prepared::Untagged {
                    relative: file.relative,
                    reason: SkipReason::MissingArtist,
                };
            }
            let base = match TrackMetadata::new(tags.title, primary, tags.duration_ms) {
                Ok(metadata) => metadata,
                Err(_) => {
                    return Prepared::Untagged {
                        relative: file.relative,
                        reason: SkipReason::MissingTitle,
                    };
                }
            };
            let metadata = optional_fact(base, &file.relative, "recording_id", |metadata| {
                metadata.with_recording_id(tags.recording_id)
            });
            let metadata = optional_fact(metadata, &file.relative, "isrc", |metadata| {
                metadata.with_isrc(tags.isrc)
            });
            let metadata = metadata
                .with_genres(tags.genres)
                .with_credits(roles)
                .with_recording_date(tags.recording_date)
                .with_original_date(tags.original_date);

            facts.acoustid_fingerprint = acoustid_fingerprint;
            facts.content_type = tags
                .container
                .as_deref()
                .and_then(content_type_for_container)
                .map(str::to_owned);
            facts.container = tags.container;
            facts.codec = tags.codec;
            facts.bitrate_kbps = tags.bitrate_kbps;
            facts.sample_rate_hz = tags.sample_rate_hz;
            facts.bit_depth = tags.bit_depth;
            facts.channels = tags.channels;

            Prepared::Ready(Box::new(PreparedTrack {
                relative: file.relative,
                facts,
                external_id,
                metadata,
                album,
                membership,
            }))
        }
        Err(TagError::Untagged) => Prepared::Untagged {
            relative: file.relative,
            reason: SkipReason::NoTags,
        },
        Err(TagError::MissingTitle) => Prepared::Untagged {
            relative: file.relative,
            reason: SkipReason::MissingTitle,
        },
        Err(TagError::Unreadable) => Prepared::Failed {
            relative: file.relative,
            reason: SkipReason::Unreadable,
        },
    }
}

fn album_metadata(tags: &super::TrackTags) -> Result<Option<AlbumMetadata>, ()> {
    let Some(title) = &tags.album else {
        return Ok(None);
    };

    let mut album = AlbumMetadata::new(title.clone()).map_err(|_| ())?;

    if let Some(album_artist) = &tags.album_artist {
        let credit = ArtistCredit::new(album_artist.clone(), tags.album_artist_id.clone())
            .map_err(|_| ())?;
        album = album.with_album_artist(credit);
    }

    album
        .with_year(tags.year)
        .and_then(|album| album.with_release_type(tags.release_type.clone()))
        .and_then(|album| album.with_label(tags.label.clone()))
        .and_then(|album| album.with_release_group_id(tags.release_group_id.clone()))
        .and_then(|album| album.with_release_id(tags.release_id.clone()))
        .map(|album| {
            album
                .with_release_date(tags.release_date)
                .with_release_country(tags.country.clone())
                .with_compilation(tags.compilation)
        })
        .map(Some)
        .map_err(|_| ())
}

fn album_track(tags: &super::TrackTags) -> Option<AlbumTrack> {
    let track_number = tags
        .track_number
        .and_then(|number| u16::try_from(number).ok())
        .filter(|number| *number >= 1);
    let disc_number = tags
        .disc_number
        .and_then(|number| u16::try_from(number).ok())
        .filter(|number| *number >= 1);
    let position = track_number.map_or(0, |number| u32::from(number) - 1);

    AlbumTrack::new(disc_number, track_number, position)
        .ok()
        .map(|membership| membership.with_totals(total(tags.disc_total), total(tags.track_total)))
}

fn total(value: Option<u32>) -> Option<u16> {
    value.and_then(|value| u16::try_from(value).ok())
}

fn track_credits(tags: &super::TrackTags) -> (Vec<ArtistCredit>, Vec<ArtistCredit>) {
    let primary = if !tags.artists.is_empty() {
        let ids = if tags.artists.len() == tags.artist_ids.len() {
            tags.artist_ids.as_slice()
        } else {
            &[]
        };
        tags.artists
            .iter()
            .enumerate()
            .filter_map(|(index, name)| {
                ArtistCredit::new(name.clone(), ids.get(index).cloned()).ok()
            })
            .collect()
    } else {
        tags.album_artist
            .as_ref()
            .and_then(|name| ArtistCredit::new(name.clone(), tags.album_artist_id.clone()).ok())
            .into_iter()
            .collect()
    };

    let roles = tags
        .credits
        .iter()
        .filter_map(|credit| {
            ArtistCredit::new(credit.name.clone(), credit.musicbrainz_artist_id.clone())
                .ok()
                .map(|artist| artist.with_role(credit.role))
        })
        .collect();

    (primary, roles)
}

fn optional_fact(
    metadata: TrackMetadata,
    path: &str,
    field: &'static str,
    apply: impl FnOnce(TrackMetadata) -> Result<TrackMetadata, ValidationError>,
) -> TrackMetadata {
    match apply(metadata.clone()) {
        Ok(applied) => applied,
        Err(_) => {
            tracing::warn!(path = %path, field, "library scan dropped an invalid optional tag");
            metadata
        }
    }
}

async fn known_paths(
    sources: &Arc<dyn SourceLookup>,
    provider: &ProviderId,
    scope: &SourceScope,
) -> Result<HashMap<String, SourceFileFacts>, ScanError> {
    let recorded = sources.list_scanned_paths(provider, scope).await?;
    Ok(recorded
        .into_iter()
        .filter_map(|(_, facts)| facts.path.clone().map(|path| (path, facts)))
        .collect())
}

fn walk(root: &Path) -> Result<Vec<FoundFile>, ScanError> {
    let mut found = Vec::new();

    for entry in jwalk::WalkDir::new(root) {
        let entry = entry.map_err(|_| ScanError::Unreadable)?;
        if !entry.file_type().is_file() {
            continue;
        }
        let absolute = entry.path();
        if !is_audio(&absolute) {
            continue;
        }

        let Ok(metadata) = entry.metadata() else {
            continue;
        };
        let relative = absolute
            .strip_prefix(root)
            .unwrap_or(&absolute)
            .to_string_lossy()
            .into_owned();

        found.push(FoundFile {
            relative,
            size_bytes: metadata.len(),
            modified_at: metadata.modified().ok().map(chrono::DateTime::from),
            suffix: absolute
                .extension()
                .and_then(|extension| extension.to_str())
                .map(|extension| extension.to_ascii_lowercase()),
            absolute,
        });
    }

    found.sort_by(|left, right| left.relative.cmp(&right.relative));
    Ok(found)
}

fn is_audio(path: &Path) -> bool {
    path.extension()
        .and_then(|extension| extension.to_str())
        .map(|extension| extension.to_ascii_lowercase())
        .is_some_and(|extension| AUDIO_EXTENSIONS.contains(&extension.as_str()))
}

#[cfg(test)]
mod tests {}
