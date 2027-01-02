use std::{
    collections::HashMap,
    net::{IpAddr, SocketAddr},
    num::NonZeroU32,
    path::{Path, PathBuf},
    str::FromStr,
    time::Duration,
};

use reqwest::Url;

use crate::auth::users::secrets;
use crate::core::source_tags::SourceTags;
use crate::library::library::{
    DEFAULT_LABEL, LibraryRegistration, deduplicated_roots, is_label_token,
};
use crate::metadata::{
    ARTIST_DISPLAY_PROFILE, MetadataProfile, domain::FieldId, selection::FieldOrder,
};
use crate::platform::config::{invalid, parse_timeout};
use crate::playlists::PlaylistNaming;

pub use crate::platform::config::ConfigError;

const KNOWN_METADATA_SOURCES: [&str; 8] = [
    crate::metadata::selection::YOUTUBE_MUSIC,
    crate::metadata::selection::THEAUDIODB,
    crate::metadata::selection::MUSICBRAINZ,
    crate::metadata::selection::WIKIPEDIA,
    crate::metadata::selection::COMMONS,
    crate::metadata::selection::LISTENBRAINZ,
    crate::metadata::selection::LASTFM,
    crate::metadata::selection::LOCAL,
];

#[derive(Debug)]
pub struct Config {
    pub bind_address: SocketAddr,
    pub trusted_proxies: Vec<IpAddr>,
    pub auth_failure_throttle: crate::auth::users::LoginThrottleConfig,
    pub database_url: String,
    pub credential_key: secrets::CredentialKey,
    pub oidc: Option<crate::oidc::Config>,
    pub telemetry: crate::platform::telemetry::TelemetryConfig,
    pub integrations: crate::integrations::IntegrationsConfig,
    pub metadata_store_budget_bytes: u64,
    pub metadata_artist_profile: MetadataProfile,
    pub metadata_language: String,
    pub metadata_source_order: FieldOrder,
    pub artwork_cache_dir: Option<PathBuf>,
    pub artwork_cache_bytes: u64,
    pub spool_dir: PathBuf,
    pub max_playback_sessions: usize,
    pub max_playback_conversions: usize,
    pub ffmpeg_binary: PathBuf,
    pub client_formats: crate::playback::ClientFormats,
    pub playback_exact_length_wait: Duration,
    pub playback_prefetch_tracks: usize,
    pub playback_spool_idle_seconds: u64,
    pub max_spool_bytes: u64,
    pub spool_budget_bytes: u64,
    pub playback_cache: Option<PlaybackCacheConfig>,
    pub web_dir: Option<PathBuf>,
    pub youtube_media_suffix: String,
    pub artwork_host_suffixes: Vec<String>,
    pub source_tags: SourceTags,
    pub playlist_naming: PlaylistNaming,
    pub dedup_mode: crate::library::catalogue::DedupMode,
    pub search_response_budget: Duration,
    pub libraries: Vec<LibraryRegistration>,
    pub acquisition: crate::acquisition::config::AcquisitionConfig,
    pub worker: WorkerConfig,
}

#[derive(Debug, Clone, PartialEq)]
pub struct PlaybackCacheConfig {
    pub dir: PathBuf,
    pub ttl: Duration,
    pub max_bytes: u64,
}

#[derive(Debug, Clone)]
pub struct WorkerConfig {
    pub queues: Vec<String>,
    pub bind_address: SocketAddr,
    pub max_workers: u32,
    pub poll_interval: Duration,
    pub promote_interval: Duration,
    pub drain_timeout: Duration,
    pub heartbeat_rescue_interval: Duration,
    pub heartbeat_interval: Option<Duration>,
    pub heartbeat_staleness: Option<Duration>,
    pub retry_policy: crate::platform::jobs::RetryPolicy,
}

struct Env<'a>(&'a HashMap<String, String>);

impl<'a> Env<'a> {
    fn str(&self, name: &str) -> Option<&'a str> {
        self.0.get(name).map(String::as_str)
    }

    fn parse<T: FromStr>(
        &self,
        name: &'static str,
        default: T,
        reason: &'static str,
    ) -> Result<T, ConfigError> {
        match self.str(name) {
            None => Ok(default),
            Some(raw) => raw.trim().parse().map_err(|_| invalid(name, raw, reason)),
        }
    }

    fn bounded<T: FromStr + PartialOrd + ToString>(
        &self,
        name: &'static str,
        default: T,
        min: T,
        max: T,
        reason: &'static str,
    ) -> Result<T, ConfigError> {
        let val = self.parse(name, default, reason)?;
        if val < min || val > max {
            return Err(invalid(name, &val.to_string(), reason));
        }
        Ok(val)
    }

    fn millis(&self, name: &'static str, default_ms: u64) -> Result<Duration, ConfigError> {
        let ms = self.bounded(
            name,
            default_ms,
            1,
            u64::MAX,
            "must be a positive integer number of milliseconds",
        )?;
        Ok(Duration::from_millis(ms))
    }
}

impl Config {
    pub fn from_env() -> Result<Self, ConfigError> {
        let vars: HashMap<String, String> = std::env::vars().collect();
        Self::from_map(&vars)
    }

    pub fn from_map(vars: &HashMap<String, String>) -> Result<Self, ConfigError> {
        let env = Env(vars);
        let bind_address = env.parse(
            "WHIO_BIND_ADDRESS",
            "127.0.0.1:3000".parse().unwrap(),
            "must be a socket address",
        )?;
        let trusted_proxies = match env.str("WHIO_TRUSTED_PROXIES").map(str::trim) {
            None | Some("") => Vec::new(),
            Some(raw) => raw
                .split(',')
                .map(|s| {
                    s.trim().parse().map_err(|_| {
                        invalid(
                            "WHIO_TRUSTED_PROXIES",
                            raw,
                            "must be comma-separated IP addresses",
                        )
                    })
                })
                .collect::<Result<_, _>>()?,
        };
        let auth_failure_throttle = crate::auth::users::LoginThrottleConfig {
            burst: NonZeroU32::new(env.bounded(
                "WHIO_AUTH_FAILURE_BURST",
                10u32,
                1,
                u32::MAX,
                "must be a positive integer",
            )?)
            .unwrap(),
            replenish: Duration::from_secs(env.bounded(
                "WHIO_AUTH_FAILURE_REPLENISH_SECONDS",
                60u64,
                1,
                u64::MAX,
                "must be a positive number of seconds",
            )?),
        };

        let database_raw = env.str("WHIO_DATABASE_URL").ok_or(ConfigError::Missing {
            name: "WHIO_DATABASE_URL",
        })?;
        let db_url = database_raw
            .parse::<Url>()
            .map_err(|_| ConfigError::InvalidDatabaseUrl {
                name: "WHIO_DATABASE_URL",
                reason: "must be a valid PostgreSQL URL",
            })?;
        if !matches!(db_url.scheme(), "postgres" | "postgresql") || db_url.host_str().is_none() {
            return Err(ConfigError::InvalidDatabaseUrl {
                name: "WHIO_DATABASE_URL",
                reason: "must be a PostgreSQL URL with a host",
            });
        }

        let cred_raw = env.str("WHIO_CREDENTIAL_KEY").ok_or(ConfigError::Missing {
            name: "WHIO_CREDENTIAL_KEY",
        })?;
        let credential_key =
            secrets::CredentialKey::from_base64(cred_raw).map_err(|err| ConfigError::Invalid {
                name: "WHIO_CREDENTIAL_KEY",
                value: cred_raw.to_owned(),
                reason: match err {
                    secrets::SecretError::InvalidKeyLength => "must decode to exactly 32 bytes",
                    secrets::SecretError::InvalidKeyEncoding => "must be valid base64",
                    _ => "invalid credential key",
                },
            })?;

        let format = match env.str("WHIO_LOG_FORMAT").unwrap_or("text") {
            "text" => crate::platform::telemetry::LogFormat::Text,
            "json" => crate::platform::telemetry::LogFormat::Json,
            raw => return Err(invalid("WHIO_LOG_FORMAT", raw, "must be text or json")),
        };
        let filter_raw = env
            .str("WHIO_LOG")
            .or_else(|| env.str("WHIO_LOG_LEVEL"))
            .unwrap_or("info");
        if vars.contains_key("WHIO_LOG") {
            tracing_subscriber::EnvFilter::try_new(filter_raw)
                .map_err(|_| invalid("WHIO_LOG", filter_raw, "must be valid tracing directives"))?;
        } else {
            filter_raw
                .parse::<tracing::Level>()
                .map_err(|_| invalid("WHIO_LOG_LEVEL", filter_raw, "must be a tracing level"))?;
        }
        let telemetry = crate::platform::telemetry::TelemetryConfig {
            format,
            filter: filter_raw.to_owned(),
        };

        let integrations = crate::integrations::IntegrationsConfig::from_vars(vars)?;
        let oidc = crate::oidc::from_vars(vars)?;

        let metadata_store_budget_bytes = env.bounded(
            "WHIO_METADATA_STORE_BUDGET_BYTES",
            33_554_432u64,
            1_048_576,
            u64::MAX,
            "must be at least 1 MiB",
        )?;
        let profile_raw = env
            .str("WHIO_METADATA_ARTIST_PROFILE")
            .unwrap_or(ARTIST_DISPLAY_PROFILE);
        let metadata_artist_profile = MetadataProfile::parse(profile_raw).ok_or_else(|| {
            invalid(
                "WHIO_METADATA_ARTIST_PROFILE",
                profile_raw,
                "must be a known metadata profile",
            )
        })?;
        let metadata_language = env
            .str("WHIO_METADATA_LANGUAGE")
            .unwrap_or("en")
            .trim()
            .to_owned();
        if metadata_language.is_empty() || metadata_language.chars().count() > 35 {
            return Err(invalid(
                "WHIO_METADATA_LANGUAGE",
                &metadata_language,
                "must be a language tag of at most 35 characters",
            ));
        }
        let metadata_source_order = match env.str("WHIO_METADATA_SOURCE_ORDER") {
            None => FieldOrder::defaults(),
            Some(raw) => parse_source_order(raw)?,
        };

        let artwork_cache_dir = env.str("WHIO_ARTWORK_CACHE_DIR").map(PathBuf::from);
        let artwork_cache_bytes = env.bounded(
            "WHIO_ARTWORK_CACHE_BYTES",
            2 * 1024 * 1024 * 1024u64,
            1,
            u64::MAX,
            "must be a positive byte count",
        )?;
        let spool_dir = env
            .str("WHIO_SPOOL_DIR")
            .map(PathBuf::from)
            .unwrap_or_else(|| std::env::temp_dir().join("whio-spools"));
        let max_playback_sessions = env.bounded(
            "WHIO_PLAYBACK_MAX_SESSIONS",
            16usize,
            1,
            usize::MAX,
            "must be a positive session count",
        )?;
        let max_playback_conversions = env.bounded(
            "WHIO_PLAYBACK_MAX_CONVERSIONS",
            crate::playback::media::DEFAULT_FFMPEG_MAX_CONVERSIONS,
            1,
            usize::MAX,
            "must be a positive conversion count",
        )?;
        let ffmpeg_binary = PathBuf::from(env.str("WHIO_FFMPEG").unwrap_or("ffmpeg"));
        let client_formats = match env.str("WHIO_PLAYBACK_CLIENT_FORMATS") {
            None => crate::playback::ClientFormats::default(),
            Some(raw) => crate::playback::ClientFormats::parse(raw).ok_or_else(|| {
                invalid(
                    "WHIO_PLAYBACK_CLIENT_FORMATS",
                    raw,
                    "must be a comma-separated list of name=raw|aac|m4a|mp3|opus|flac|alac",
                )
            })?,
        };
        let playback_exact_length_wait = Duration::from_millis(env.bounded(
            "WHIO_PLAYBACK_EXACT_LENGTH_WAIT_MS",
            crate::playback::delivery::DEFAULT_EXACT_LENGTH_WAIT_MS,
            0,
            crate::playback::delivery::MAX_EXACT_LENGTH_WAIT_MS,
            "must be a wait budget in milliseconds between 0 and 30000",
        )?);
        let playback_prefetch_tracks = env.bounded(
            "WHIO_PLAYBACK_PREFETCH_TRACKS",
            1usize,
            0,
            3,
            "must be a track count between 0 and 3",
        )?;
        let playback_spool_idle_seconds = env.bounded(
            "WHIO_PLAYBACK_SPOOL_IDLE_SECONDS",
            crate::playback::delivery::DEFAULT_SPOOL_IDLE_SECONDS,
            0,
            86_400,
            "must be a number of seconds between 0 and 86400",
        )?;
        let max_spool_bytes = env.bounded(
            "WHIO_SPOOL_MAX_BYTES",
            crate::playback::delivery::DEFAULT_MAX_SPOOL_BYTES,
            65_536,
            (u32::MAX as u64) * 65_536,
            "must be between 64 KiB and 256 TiB",
        )?;
        let spool_budget_bytes = env.bounded(
            "WHIO_SPOOL_BUDGET_BYTES",
            crate::playback::delivery::DEFAULT_SPOOL_BUDGET_BYTES,
            65_536,
            (u32::MAX as u64) * 65_536,
            "must be between 64 KiB and 256 TiB",
        )?;
        if max_spool_bytes > spool_budget_bytes {
            return Err(invalid(
                "WHIO_SPOOL_MAX_BYTES",
                &max_spool_bytes.to_string(),
                "must not exceed WHIO_SPOOL_BUDGET_BYTES",
            ));
        }

        let youtube_media_suffix = env
            .str("WHIO_YOUTUBE_MEDIA_SUFFIX")
            .map(|s| s.trim().to_ascii_lowercase())
            .filter(|s| !s.is_empty())
            .unwrap_or_else(|| crate::playback::media::DEFAULT_YOUTUBE_MEDIA_SUFFIX.to_owned());
        let default_suffixes = crate::library::artwork::DEFAULT_HOST_SUFFIXES.join(",");
        let artwork_host_suffixes = parse_suffixes(
            env.str("WHIO_ARTWORK_HOST_SUFFIXES")
                .unwrap_or(&default_suffixes),
            "WHIO_ARTWORK_HOST_SUFFIXES",
        )?;
        let source_tags = match env.str("WHIO_SOURCE_TAGS") {
            None => SourceTags::Off,
            Some(raw) => SourceTags::parse(raw)
                .ok_or_else(|| invalid("WHIO_SOURCE_TAGS", raw, "must be `off` or `artist`"))?,
        };
        let playlist_naming = match env.str("WHIO_PLAYLIST_NAMING") {
            None => PlaylistNaming::Flat,
            Some(raw) => PlaylistNaming::parse(raw).ok_or_else(|| {
                invalid("WHIO_PLAYLIST_NAMING", raw, "must be `flat` or `grouped`")
            })?,
        };
        let libraries = match env.str("WHIO_MEDIA_ROOTS") {
            None => Vec::new(),
            Some(raw) => parse_media_roots(raw)?,
        };
        let media_roots = deduplicated_roots(&libraries);
        let acquisition = crate::acquisition::config::AcquisitionConfig::from_vars(
            vars,
            integrations.slskd.is_some(),
            integrations.musicbrainz.is_some(),
            &media_roots,
        )?;
        let dedup_mode = match env.str("WHIO_DEDUP_MODE").unwrap_or("suppress") {
            "off" => crate::library::catalogue::DedupMode::Off,
            "shadow" => crate::library::catalogue::DedupMode::Shadow,
            "suppress" => crate::library::catalogue::DedupMode::Suppress,
            raw => {
                return Err(invalid(
                    "WHIO_DEDUP_MODE",
                    raw,
                    "must be off, shadow or suppress",
                ));
            }
        };
        let search_response_budget = Duration::from_millis(env.bounded(
            "WHIO_SEARCH_RESPONSE_BUDGET_MS",
            3_000u64,
            100,
            60_000,
            "must be between 100 and 60000 milliseconds",
        )?);
        let worker = WorkerConfig {
            queues: match env.str("WHIO_WORKER_QUEUES") {
                None => Vec::new(),
                Some(raw) => parse_queues(raw)?,
            },
            bind_address: env.parse(
                "WHIO_WORKER_BIND_ADDRESS",
                "127.0.0.1:3001".parse().unwrap(),
                "must be a socket address",
            )?,
            max_workers: env.bounded(
                "WHIO_WORKER_MAX_WORKERS",
                4u32,
                1,
                u32::MAX,
                "must be a positive worker count",
            )?,
            poll_interval: env.millis("WHIO_WORKER_POLL_INTERVAL_MILLISECONDS", 30_000)?,
            promote_interval: env.millis("WHIO_WORKER_PROMOTE_INTERVAL_MILLISECONDS", 30_000)?,
            drain_timeout: if vars.contains_key("WHIO_WORKER_DRAIN_TIMEOUT_MILLISECONDS") {
                env.millis("WHIO_WORKER_DRAIN_TIMEOUT_MILLISECONDS", 30_000)?
            } else {
                parse_timeout(vars, "WHIO_WORKER_DRAIN_TIMEOUT_SECONDS", 30)?
            },
            heartbeat_rescue_interval: env
                .millis("WHIO_WORKER_HEARTBEAT_RESCUE_INTERVAL_MILLISECONDS", 30_000)?,
            heartbeat_interval: vars
                .contains_key("WHIO_WORKER_HEARTBEAT_INTERVAL_MILLISECONDS")
                .then(|| env.millis("WHIO_WORKER_HEARTBEAT_INTERVAL_MILLISECONDS", 1))
                .transpose()?,
            heartbeat_staleness: vars
                .contains_key("WHIO_WORKER_HEARTBEAT_STALENESS_MILLISECONDS")
                .then(|| env.millis("WHIO_WORKER_HEARTBEAT_STALENESS_MILLISECONDS", 1))
                .transpose()?,
            retry_policy: crate::platform::jobs::RetryPolicy::new(
                env.millis("WHIO_WORKER_RETRY_BASE_DELAY_MILLISECONDS", 1_000)?,
                env.millis("WHIO_WORKER_RETRY_MAX_DELAY_MILLISECONDS", 86_400_000)?,
            ),
        };
        let playback_cache = parse_playback_cache(&env, &spool_dir, &media_roots)?;
        let web_dir = env
            .str("WHIO_WEB_DIR")
            .filter(|raw| !raw.trim().is_empty())
            .map(PathBuf::from);

        Ok(Self {
            web_dir,
            dedup_mode,
            bind_address,
            trusted_proxies,
            auth_failure_throttle,
            database_url: database_raw.to_owned(),
            telemetry,
            credential_key,
            oidc,
            integrations,
            metadata_store_budget_bytes,
            metadata_artist_profile,
            metadata_language,
            metadata_source_order,
            artwork_cache_dir,
            artwork_cache_bytes,
            spool_dir,
            max_playback_sessions,
            max_playback_conversions,
            ffmpeg_binary,
            client_formats,
            playback_exact_length_wait,
            playback_prefetch_tracks,
            playback_spool_idle_seconds,
            max_spool_bytes,
            spool_budget_bytes,
            playback_cache,
            youtube_media_suffix,
            artwork_host_suffixes,
            source_tags,
            playlist_naming,
            libraries,
            search_response_budget,
            acquisition,
            worker,
        })
    }

    pub fn media_roots(&self) -> Vec<PathBuf> {
        deduplicated_roots(&self.libraries)
    }
}

fn parse_playback_cache(
    env: &Env<'_>,
    spool_dir: &Path,
    media_roots: &[PathBuf],
) -> Result<Option<PlaybackCacheConfig>, ConfigError> {
    let enabled = match env.str("WHIO_PLAYBACK_CACHE_ENABLED").map(str::trim) {
        None | Some("true") => true,
        Some("false") => false,
        Some(raw) => {
            return Err(invalid(
                "WHIO_PLAYBACK_CACHE_ENABLED",
                raw,
                "must be true or false",
            ));
        }
    };
    if !enabled {
        return Ok(None);
    }
    let dir = match env.str("WHIO_PLAYBACK_CACHE_DIR").map(str::trim) {
        Some("") => {
            return Err(invalid(
                "WHIO_PLAYBACK_CACHE_DIR",
                "",
                "must be a directory path",
            ));
        }
        Some(raw) => PathBuf::from(raw),
        None => spool_dir
            .parent()
            .filter(|p| !p.as_os_str().is_empty())
            .map(|p| p.join("cache").join("playback"))
            .unwrap_or_else(|| std::env::temp_dir().join("whio-playback-cache")),
    };
    let overlaps = |other: &Path| dir.starts_with(other) || other.starts_with(&dir);
    if overlaps(spool_dir) {
        return Err(invalid(
            "WHIO_PLAYBACK_CACHE_DIR",
            &dir.display().to_string(),
            "must not overlap WHIO_SPOOL_DIR",
        ));
    }
    if media_roots.iter().any(|r| overlaps(r)) {
        return Err(invalid(
            "WHIO_PLAYBACK_CACHE_DIR",
            &dir.display().to_string(),
            "must not overlap a media root",
        ));
    }
    let ttl_days = env.bounded(
        "WHIO_PLAYBACK_CACHE_TTL_DAYS",
        30u64,
        1,
        365,
        "must be a number of days between 1 and 365",
    )?;
    let max_bytes = env.bounded(
        "WHIO_PLAYBACK_CACHE_MAX_BYTES",
        10 * 1024 * 1024 * 1024u64,
        64 * 1024 * 1024,
        u64::MAX,
        "must be a byte count of at least 64 MiB",
    )?;
    Ok(Some(PlaybackCacheConfig {
        dir,
        ttl: Duration::from_secs(ttl_days * 86_400),
        max_bytes,
    }))
}

fn parse_queues(raw: &str) -> Result<Vec<String>, ConfigError> {
    let mut queues = Vec::new();
    for entry in raw.split(',').map(str::trim).filter(|s| !s.is_empty()) {
        if queues.iter().any(|q| q == entry) {
            return Err(invalid(
                "WHIO_WORKER_QUEUES",
                entry,
                "must list each queue once",
            ));
        }
        queues.push(entry.to_owned());
    }
    if queues.is_empty() {
        return Err(invalid(
            "WHIO_WORKER_QUEUES",
            raw,
            "must list at least one queue",
        ));
    }
    Ok(queues)
}

fn parse_source_order(raw: &str) -> Result<FieldOrder, ConfigError> {
    let mut order = FieldOrder::new();
    let mut fields = Vec::new();
    for entry in raw.split(';').map(str::trim).filter(|s| !s.is_empty()) {
        let Some((field_raw, sources_raw)) = entry.split_once('=') else {
            return Err(invalid(
                "WHIO_METADATA_SOURCE_ORDER",
                entry,
                "must be `field=source,source`",
            ));
        };
        let field_raw = field_raw.trim();
        let field = FieldId::parse(field_raw).ok_or_else(|| {
            invalid(
                "WHIO_METADATA_SOURCE_ORDER",
                field_raw,
                "must name a known metadata field",
            )
        })?;
        if fields.contains(&field) {
            return Err(invalid(
                "WHIO_METADATA_SOURCE_ORDER",
                field_raw,
                "must list each field once",
            ));
        }
        let mut sources = Vec::new();
        for src in sources_raw
            .split(',')
            .map(str::trim)
            .filter(|s| !s.is_empty())
        {
            if !KNOWN_METADATA_SOURCES.contains(&src) {
                return Err(invalid(
                    "WHIO_METADATA_SOURCE_ORDER",
                    src,
                    "must name a known metadata source",
                ));
            }
            if sources.iter().any(|s| s == src) {
                return Err(invalid(
                    "WHIO_METADATA_SOURCE_ORDER",
                    src,
                    "must list each source once",
                ));
            }
            sources.push(src.to_owned());
        }
        if sources.is_empty() {
            return Err(invalid(
                "WHIO_METADATA_SOURCE_ORDER",
                field_raw,
                "must list at least one source",
            ));
        }
        fields.push(field);
        order.set(field, sources);
    }
    if fields.is_empty() {
        return Err(invalid(
            "WHIO_METADATA_SOURCE_ORDER",
            raw,
            "must list at least one field",
        ));
    }
    Ok(order)
}

fn parse_media_roots(raw: &str) -> Result<Vec<LibraryRegistration>, ConfigError> {
    let mut grouped: Vec<(String, Vec<PathBuf>)> = Vec::new();
    for entry in raw.split(',').map(str::trim).filter(|s| !s.is_empty()) {
        let (label, path) = match entry.split_once('=') {
            Some((prefix, rest)) if is_label_token(prefix) => (prefix.to_owned(), rest.trim()),
            _ => (DEFAULT_LABEL.to_owned(), entry),
        };
        let root = PathBuf::from(path);
        if !root.is_absolute() {
            return Err(invalid(
                "WHIO_MEDIA_ROOTS",
                &root.display().to_string(),
                "must be an absolute path",
            ));
        }
        match grouped.iter_mut().find(|(l, _)| *l == label) {
            Some((_, roots)) => {
                if roots.contains(&root) {
                    return Err(invalid(
                        "WHIO_MEDIA_ROOTS",
                        &root.display().to_string(),
                        "must not list the same directory twice",
                    ));
                }
                roots.push(root);
            }
            None => grouped.push((label, vec![root])),
        }
    }
    if grouped.is_empty() {
        return Err(invalid(
            "WHIO_MEDIA_ROOTS",
            raw,
            "must list at least one directory",
        ));
    }
    Ok(grouped
        .into_iter()
        .map(|(label, roots)| LibraryRegistration::new(label, roots))
        .collect())
}

fn parse_suffixes(raw: &str, name: &'static str) -> Result<Vec<String>, ConfigError> {
    let suffixes: Vec<String> = raw
        .split(',')
        .map(|s| s.trim().to_ascii_lowercase())
        .filter(|s| !s.is_empty())
        .collect();
    if suffixes.is_empty() {
        return Err(invalid(name, raw, "must list at least one host suffix"));
    }
    Ok(suffixes)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn minimal() -> HashMap<String, String> {
        HashMap::from([
            (
                "WHIO_DATABASE_URL".into(),
                "postgres://whio:pw@localhost/whio".into(),
            ),
            (
                "WHIO_CREDENTIAL_KEY".into(),
                "AAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAA=".into(),
            ),
        ])
    }

    #[test]
    fn minimal_config_parses_with_expected_defaults() {
        let cfg = Config::from_map(&minimal()).unwrap();
        assert_eq!(cfg.bind_address, "127.0.0.1:3000".parse().unwrap());
        assert_eq!(cfg.worker.poll_interval, Duration::from_secs(30));
        assert!(cfg.artwork_host_suffixes.iter().any(|s| s == "ggpht.com"));
    }
}
