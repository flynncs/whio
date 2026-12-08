use std::env;

use crate::{
    app::database::Database,
    features::{
        auth::{
            app_logins::{
                Facade, FacadeAccountId, api::cli as facade_cli,
                provisioning::FacadeProvisioningError,
            },
            sessions::cli as native_auth_cli,
            users::{api::cli as identity_cli, provisioning, secrets::CredentialKey},
        },
        music_library::{api::cli as music_cli, maintenance::MaintenanceError},
        playlists::{managed::cli as playlists_cli, taste as taste_cli},
    },
};
use thiserror::Error;
use uuid::Uuid;

const DEFAULT_DUPLICATE_LIMIT: u32 = 50;

#[derive(Debug, Error)]
pub enum CliError {
    #[error("{0}")]
    Usage(String),

    #[error("missing {0} (expected a flag, environment variable, or .env entry)")]
    MissingConfig(&'static str),

    #[error("cannot read .env: {0}")]
    Dotenv(#[from] std::io::Error),

    #[error("invalid WHIO_CREDENTIAL_KEY: {0}")]
    CredentialKey(#[from] crate::features::auth::users::secrets::SecretError),

    #[error(transparent)]
    Database(#[from] crate::app::database::DatabaseError),

    #[error(transparent)]
    Provisioning(#[from] provisioning::ProvisioningError),

    #[error(transparent)]
    FacadeProvisioning(#[from] FacadeProvisioningError),

    #[error(transparent)]
    NativeAuth(#[from] crate::features::auth::sessions::NativeAuthStoreError),

    #[error("id is not a valid UUID")]
    InvalidCredentialId,

    #[error(transparent)]
    Maintenance(#[from] MaintenanceError),

    #[error(transparent)]
    Acquisition(#[from] crate::features::acquisition::service::AcquisitionError),

    #[error(transparent)]
    Provider(#[from] crate::features::playback::providers::ProviderError),

    #[error(transparent)]
    ManagedPlaylist(#[from] crate::features::playlists::managed::ManagedPlaylistError),

    #[error(transparent)]
    PlaylistRefresh(#[from] crate::features::playlists::managed::RefreshError),

    #[error(transparent)]
    PlaylistControl(#[from] playlists_cli::PlaylistControlCliError),

    #[error(transparent)]
    Taste(#[from] taste_cli::TasteError),
}

impl From<crate::platform::config::ConfigError> for CliError {
    fn from(error: crate::platform::config::ConfigError) -> Self {
        use crate::platform::config::ConfigError;
        match error {
            ConfigError::Missing { name } => Self::MissingConfig(name),
            ConfigError::Invalid { name, reason, .. }
            | ConfigError::InvalidDatabaseUrl { name, reason } => {
                Self::Usage(format!("invalid {name}: {reason}"))
            }
        }
    }
}

pub async fn run() -> Result<(), CliError> {
    let dotenv = load_dotenv()?;
    let mut args = env::args().skip(1).peekable();

    let mut database_url_flag = None;
    let mut credential_key_flag = None;
    while let Some(flag) = args.peek() {
        match flag.as_str() {
            "--database-url" => {
                args.next();
                database_url_flag =
                    Some(required_arg(&mut args, "--database-url requires a value")?);
            }
            "--credential-key" => {
                args.next();
                credential_key_flag = Some(required_arg(
                    &mut args,
                    "--credential-key requires a value",
                )?);
            }
            _ => break,
        }
    }

    let Some(command) = args.next() else {
        print_help();
        return Ok(());
    };

    if command == "--help" || command == "-h" {
        print_help();
        return Ok(());
    }

    let operation = match command.as_str() {
        "create-user" => {
            let username = required_arg(&mut args, "create-user requires a username")?;
            let display_name = args.next().unwrap_or_else(|| username.clone());
            ensure_no_extra_args(&mut args)?;
            Operation::CreateUser {
                username,
                display_name,
            }
        }
        "create-facade-account" => {
            let owner = required_arg(&mut args, "create-facade-account requires a username")?;
            let raw_facade = required_arg(
                &mut args,
                "create-facade-account requires a facade (subsonic or navidrome)",
            )?;
            let facade = Facade::parse(&raw_facade).ok_or_else(|| {
                CliError::Usage(format!(
                    "unknown facade `{raw_facade}` (try subsonic or navidrome)"
                ))
            })?;
            let account_username = required_arg(
                &mut args,
                "create-facade-account requires the account's login username",
            )?;
            let label = args.next().unwrap_or_else(|| account_username.clone());
            ensure_no_extra_args(&mut args)?;
            Operation::CreateFacadeAccount {
                owner,
                facade,
                account_username,
                label,
            }
        }
        "add-facade-password" => {
            let raw_id = required_arg(&mut args, "add-facade-password requires an account id")?;
            let label = args.next().unwrap_or_else(|| "rotated".to_string());
            ensure_no_extra_args(&mut args)?;
            let account = FacadeAccountId::from_uuid(
                raw_id.parse().map_err(|_| CliError::InvalidCredentialId)?,
            );
            Operation::AddFacadePassword { account, label }
        }
        "list-facade-accounts" => {
            let owner = required_arg(&mut args, "list-facade-accounts requires a username")?;
            ensure_no_extra_args(&mut args)?;
            Operation::ListFacadeAccounts { owner }
        }
        "mint-app-password" => {
            return Err(CliError::Usage(
                "mint-app-password was replaced by create-facade-account \
                 <username> <subsonic|navidrome> <account-username> [label]"
                    .to_owned(),
            ));
        }
        "revoke" => {
            let raw_id = required_arg(&mut args, "revoke requires an account or credential id")?;
            ensure_no_extra_args(&mut args)?;
            let id = raw_id.parse().map_err(|_| CliError::InvalidCredentialId)?;
            Operation::Revoke { id }
        }
        "link-identity" => {
            let username = required_arg(&mut args, "link-identity requires a username")?;
            let issuer = required_arg(&mut args, "link-identity requires the provider's issuer")?;
            let subject = required_arg(&mut args, "link-identity requires the identity's subject")?;
            ensure_no_extra_args(&mut args)?;
            Operation::LinkIdentity {
                username,
                issuer,
                subject,
            }
        }
        "unlink-identity" => {
            let issuer = required_arg(&mut args, "unlink-identity requires the provider's issuer")?;
            let subject =
                required_arg(&mut args, "unlink-identity requires the identity's subject")?;
            ensure_no_extra_args(&mut args)?;
            Operation::UnlinkIdentity { issuer, subject }
        }
        "list-identities" => {
            let username = required_arg(&mut args, "list-identities requires a username")?;
            ensure_no_extra_args(&mut args)?;
            Operation::ListIdentities { username }
        }
        "end-sessions" => {
            let username = required_arg(&mut args, "end-sessions requires a username")?;
            ensure_no_extra_args(&mut args)?;
            Operation::EndSessions { username }
        }
        "assign-admin" => {
            let username = required_arg(&mut args, "assign-admin requires a username")?;
            ensure_no_extra_args(&mut args)?;
            Operation::AssignAdmin { username }
        }
        "duplicates" => {
            let limit = match args.next() {
                Some(raw) => raw.parse().map_err(|_| {
                    CliError::Usage(format!("duplicates limit `{raw}` is not a number"))
                })?,
                None => DEFAULT_DUPLICATE_LIMIT,
            };
            ensure_no_extra_args(&mut args)?;
            Operation::Duplicates { limit }
        }
        "prune-provider-duplicates" => {
            let apply = parse_prune_provider_duplicates(&mut args)?;
            Operation::PruneProviderDuplicates { apply }
        }
        "retention" => {
            let evict = match args.next() {
                Some(flag) if flag == "--evict" => true,
                Some(other) => {
                    return Err(CliError::Usage(format!(
                        "unknown retention flag `{other}` (try --evict)"
                    )));
                }
                None => false,
            };
            ensure_no_extra_args(&mut args)?;
            Operation::Retention { evict }
        }
        "playlists" => parse_playlists(&mut args)?,
        "taste" => parse_taste(&mut args)?,
        _ => {
            return Err(CliError::Usage(format!(
                "unknown command `{command}` (try --help)"
            )));
        }
    };

    let database_url = resolve_config(&dotenv, database_url_flag, "WHIO_DATABASE_URL")?;
    let database = Database::connect(&database_url).await?;
    match operation {
        Operation::CreateUser {
            username,
            display_name,
        } => {
            identity_cli::create_user(
                &crate::features::auth::users::provision(database.pool()),
                &username,
                &display_name,
            )
            .await?;
        }
        Operation::CreateFacadeAccount {
            owner,
            facade,
            account_username,
            label,
        } => {
            let raw_key = resolve_config(&dotenv, credential_key_flag, "WHIO_CREDENTIAL_KEY")?;
            let key = CredentialKey::from_base64(&raw_key)?;
            facade_cli::create_account(
                &crate::features::auth::app_logins::provision(database.pool()),
                &key,
                &owner,
                facade,
                &account_username,
                &label,
            )
            .await?;
        }
        Operation::AddFacadePassword { account, label } => {
            let raw_key = resolve_config(&dotenv, credential_key_flag, "WHIO_CREDENTIAL_KEY")?;
            let key = CredentialKey::from_base64(&raw_key)?;
            facade_cli::add_password(
                &crate::features::auth::app_logins::provision(database.pool()),
                &key,
                account,
                &label,
            )
            .await?;
        }
        Operation::ListFacadeAccounts { owner } => {
            facade_cli::list_accounts(
                &crate::features::auth::app_logins::provision(database.pool()),
                &owner,
            )
            .await?;
        }
        Operation::Revoke { id } => {
            if !facade_cli::revoke(
                &crate::features::auth::app_logins::provision(database.pool()),
                id,
            )
            .await?
            {
                return Err(CliError::Usage(format!(
                    "active facade account or credential {id} was not found"
                )));
            }
        }
        Operation::LinkIdentity {
            username,
            issuer,
            subject,
        } => {
            native_auth_cli::link_identity(
                &crate::features::auth::sessions::service(database.pool()),
                &username,
                &issuer,
                &subject,
            )
            .await?;
        }
        Operation::UnlinkIdentity { issuer, subject } => {
            if !native_auth_cli::unlink_identity(
                &crate::features::auth::sessions::service(database.pool()),
                &issuer,
                &subject,
            )
            .await?
            {
                return Err(CliError::Usage(format!(
                    "no linked identity {subject} at {issuer}"
                )));
            }
        }
        Operation::ListIdentities { username } => {
            native_auth_cli::list_identities(
                &crate::features::auth::sessions::service(database.pool()),
                &username,
            )
            .await?;
        }
        Operation::EndSessions { username } => {
            native_auth_cli::end_sessions(
                &crate::features::auth::sessions::service(database.pool()),
                &username,
            )
            .await?;
        }
        Operation::AssignAdmin { username } => {
            identity_cli::assign_admin(
                &crate::features::auth::users::provision(database.pool()),
                &username,
            )
            .await?;
        }
        Operation::Duplicates { limit } => {
            music_cli::duplicates(
                &crate::features::music_library::maintenance(database.pool()),
                limit,
            )
            .await?
        }
        Operation::Retention { evict } => {
            music_cli::retention(
                &crate::features::music_library::maintenance(database.pool()),
                evict,
            )
            .await?
        }
        Operation::PruneProviderDuplicates { apply } => {
            let mut vars: crate::platform::config::Vars = dotenv.into_iter().collect();
            vars.extend(env::vars());
            vars.insert("WHIO_DATABASE_URL".to_owned(), database_url);
            if let Some(key) = credential_key_flag {
                vars.insert("WHIO_CREDENTIAL_KEY".to_owned(), key);
            }
            let protected = prune_protected_origins(&vars, database.pool()).await?;
            music_cli::prune_provider_duplicates(
                &crate::features::music_library::maintenance(database.pool()),
                apply,
                &protected,
            )
            .await?
        }
        Operation::ProvisionStarter => {
            playlists_cli::provision_starter(&crate::app::playlists::service(database.pool()))
                .await?
        }
        Operation::PlaylistsSyncPersonalized { user } => {
            playlists_cli::sync_personalized(&database.pool(), &user).await?
        }
        Operation::RefreshPlaylists { target } => {
            let mut vars: crate::platform::config::Vars = dotenv.into_iter().collect();
            vars.extend(env::vars());
            vars.insert("WHIO_DATABASE_URL".to_owned(), database_url);
            if let Some(key) = credential_key_flag {
                vars.insert("WHIO_CREDENTIAL_KEY".to_owned(), key);
            }
            let config = crate::app::config::Config::from_map(&vars)?;
            let jobs = crate::app::startup::worker_state(&config, database.pool())?
                .playlists
                .ok_or_else(|| {
                    CliError::Usage(
                        "refreshing playlists needs the YouTube Music resolver (WHIO_YOUTUBE_ENABLED)"
                            .to_owned(),
                    )
                })?;
            playlists_cli::refresh(&jobs.refresher, Some(&jobs.personalized), target).await?
        }
        Operation::PlaylistRuns { playlist_id, limit } => {
            playlists_cli::runs(
                &crate::app::playlists::service(database.pool()),
                &playlist_id,
                limit,
            )
            .await?
        }
        Operation::PlaylistsGenerate {
            user,
            prompt,
            name,
            cadence_seconds,
        } => {
            playlists_cli::generate(
                &database.pool(),
                &user,
                &prompt,
                name.as_deref(),
                cadence_seconds,
            )
            .await?
        }
        Operation::PlaylistsFork {
            user,
            playlist_id,
            name,
        } => playlists_cli::fork(&database.pool(), &user, &playlist_id, name.as_deref()).await?,
        Operation::PlaylistsDiscover { user, query } => {
            playlists_cli::discover(&database.pool(), &user, query.as_deref()).await?
        }
        Operation::PlaylistsSubscribe {
            user,
            playlist_id,
            subscribed,
        } => playlists_cli::subscribe(&database.pool(), &user, &playlist_id, subscribed).await?,
        Operation::TasteRecompute { user } => {
            let mut vars: crate::platform::config::Vars = dotenv.into_iter().collect();
            vars.extend(env::vars());
            let llm = match crate::integrations::llm::config::from_vars(&vars)? {
                Some(cfg) => Some(std::sync::Arc::new(
                    crate::integrations::llm::client::OpenAiCompatClient::new(cfg)
                        .map_err(crate::features::playback::providers::ProviderError::request)?,
                )
                    as std::sync::Arc<dyn crate::integrations::llm::client::LlmChatClient>),
                None => None,
            };
            taste_cli::recompute(&database.pool(), &user, llm).await?
        }
        Operation::TasteShow { user } => taste_cli::show(&database.pool(), &user).await?,
        Operation::TasteImportHistory { user, file } => {
            taste_cli::import_history(&database.pool(), &user, &file).await?
        }
    }

    Ok(())
}

async fn prune_protected_origins(
    vars: &crate::platform::config::Vars,
    pool: sqlx::PgPool,
) -> Result<Vec<crate::features::music_library::domain::TrackId>, CliError> {
    if !crate::features::acquisition::config::AcquisitionConfig::enabled_from_vars(vars)? {
        return Ok(Vec::new());
    }
    let config = crate::app::config::Config::from_map(vars)?;
    let state = crate::app::startup::worker_state(&config, pool)?;
    let acquisition = state.acquisition.ok_or_else(|| {
        CliError::Usage("enabled acquisition could not be constructed".to_owned())
    })?;
    Ok(acquisition.live_track_origins().await?)
}

enum Operation {
    CreateUser {
        username: String,
        display_name: String,
    },
    CreateFacadeAccount {
        owner: String,
        facade: Facade,
        account_username: String,
        label: String,
    },
    AddFacadePassword {
        account: FacadeAccountId,
        label: String,
    },
    ListFacadeAccounts {
        owner: String,
    },
    Revoke {
        id: Uuid,
    },
    AssignAdmin {
        username: String,
    },
    LinkIdentity {
        username: String,
        issuer: String,
        subject: String,
    },
    UnlinkIdentity {
        issuer: String,
        subject: String,
    },
    ListIdentities {
        username: String,
    },
    EndSessions {
        username: String,
    },
    Duplicates {
        limit: u32,
    },
    Retention {
        evict: bool,
    },
    PruneProviderDuplicates {
        apply: bool,
    },
    ProvisionStarter,
    PlaylistsSyncPersonalized {
        user: String,
    },
    RefreshPlaylists {
        target: playlists_cli::RefreshTarget,
    },
    PlaylistRuns {
        playlist_id: crate::features::music_library::domain::PlaylistId,
        limit: u32,
    },
    PlaylistsGenerate {
        user: String,
        prompt: String,
        name: Option<String>,
        cadence_seconds: Option<u64>,
    },
    PlaylistsFork {
        user: String,
        playlist_id: crate::features::music_library::domain::PlaylistId,
        name: Option<String>,
    },
    PlaylistsDiscover {
        user: String,
        query: Option<String>,
    },
    PlaylistsSubscribe {
        user: String,
        playlist_id: crate::features::music_library::domain::PlaylistId,
        subscribed: bool,
    },
    TasteRecompute {
        user: String,
    },
    TasteShow {
        user: String,
    },
    TasteImportHistory {
        user: String,
        file: std::path::PathBuf,
    },
}

fn parse_taste(args: &mut impl Iterator<Item = String>) -> Result<Operation, CliError> {
    let subcommand = required_arg(args, "taste requires recompute, show or import-history")?;
    let operation = match subcommand.as_str() {
        "recompute" => {
            let user = required_arg(args, "taste recompute requires a user (id or username)")?;
            Operation::TasteRecompute { user }
        }
        "show" => {
            let user = required_arg(args, "taste show requires a user (id or username)")?;
            Operation::TasteShow { user }
        }
        "import-history" => {
            let user = required_arg(
                args,
                "taste import-history requires a user (id or username)",
            )?;
            let file = required_arg(args, "taste import-history requires a JSON file path")?;
            Operation::TasteImportHistory {
                user,
                file: std::path::PathBuf::from(file),
            }
        }
        other => {
            return Err(CliError::Usage(format!(
                "unknown taste command `{other}` (try recompute, show or import-history)"
            )));
        }
    };
    ensure_no_extra_args(args)?;
    Ok(operation)
}

fn parse_playlists(args: &mut impl Iterator<Item = String>) -> Result<Operation, CliError> {
    let subcommand = required_arg(
        args,
        "playlists requires provision-starter, sync-personalized, refresh, runs, generate, fork, discover, subscribe or unsubscribe",
    )?;
    let operation = match subcommand.as_str() {
        "provision-starter" => Operation::ProvisionStarter,
        "sync-personalized" => {
            let user = required_arg(
                args,
                "playlists sync-personalized requires a user (id or username)",
            )?;
            Operation::PlaylistsSyncPersonalized { user }
        }
        "refresh" => {
            let raw = required_arg(args, "playlists refresh requires a playlist id or `all`")?;
            let target = playlists_cli::RefreshTarget::parse(&raw)
                .ok_or_else(|| CliError::Usage(format!("`{raw}` is not a playlist id or `all`")))?;
            Operation::RefreshPlaylists { target }
        }
        "runs" => {
            let playlist_id = parse_cli_playlist_id(&required_arg(
                args,
                "playlists runs requires a playlist id",
            )?)?;
            let limit = match args.next() {
                Some(raw) => raw
                    .parse()
                    .map_err(|_| CliError::Usage(format!("runs limit `{raw}` is not a number")))?,
                None => playlists_cli::DEFAULT_RUNS,
            };
            Operation::PlaylistRuns { playlist_id, limit }
        }
        "generate" => {
            let user = required_arg(args, "playlists generate requires a user (id or username)")?;
            let prompt = required_arg(args, "playlists generate requires a prompt")?;
            let mut name = None;
            let mut cadence_seconds = None;
            while let Some(flag) = args.next() {
                match flag.as_str() {
                    "--name" => {
                        name = Some(required_arg(args, "--name requires a value")?);
                    }
                    "--cadence" => {
                        let raw = required_arg(args, "--cadence requires seconds")?;
                        let secs = raw.parse::<u64>().map_err(|_| {
                            CliError::Usage(format!("cadence `{raw}` is not a valid number"))
                        })?;
                        cadence_seconds = Some(secs);
                    }
                    other => {
                        return Err(CliError::Usage(format!("unknown generate flag `{other}`")));
                    }
                }
            }
            Operation::PlaylistsGenerate {
                user,
                prompt,
                name,
                cadence_seconds,
            }
        }
        "fork" => {
            let user = required_arg(args, "playlists fork requires a user (id or username)")?;
            let playlist_id = parse_cli_playlist_id(&required_arg(
                args,
                "playlists fork requires a playlist id",
            )?)?;
            let name = args.next();
            Operation::PlaylistsFork {
                user,
                playlist_id,
                name,
            }
        }
        "discover" => {
            let user = required_arg(args, "playlists discover requires a user (id or username)")?;
            let query = args.next();
            Operation::PlaylistsDiscover { user, query }
        }
        "subscribe" => {
            let user = required_arg(args, "playlists subscribe requires a user (id or username)")?;
            let playlist_id = parse_cli_playlist_id(&required_arg(
                args,
                "playlists subscribe requires a playlist id",
            )?)?;
            Operation::PlaylistsSubscribe {
                user,
                playlist_id,
                subscribed: true,
            }
        }
        "unsubscribe" => {
            let user = required_arg(
                args,
                "playlists unsubscribe requires a user (id or username)",
            )?;
            let playlist_id = parse_cli_playlist_id(&required_arg(
                args,
                "playlists unsubscribe requires a playlist id",
            )?)?;
            Operation::PlaylistsSubscribe {
                user,
                playlist_id,
                subscribed: false,
            }
        }
        other => {
            return Err(CliError::Usage(format!(
                "unknown playlists command `{other}` (try provision-starter, sync-personalized, refresh, runs, generate, fork, discover, subscribe or unsubscribe)"
            )));
        }
    };
    ensure_no_extra_args(args)?;
    Ok(operation)
}

fn parse_cli_playlist_id(
    raw: &str,
) -> Result<crate::features::music_library::domain::PlaylistId, CliError> {
    raw.parse::<Uuid>()
        .map(crate::features::music_library::domain::PlaylistId::from_uuid)
        .map_err(|_| CliError::Usage(format!("`{raw}` is not a playlist id")))
}

fn load_dotenv() -> Result<Vec<(String, String)>, CliError> {
    let content = match std::fs::read_to_string(".env") {
        Ok(content) => content,
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => return Ok(Vec::new()),
        Err(error) => return Err(CliError::Dotenv(error)),
    };
    let mut entries = Vec::new();
    for raw in content.lines() {
        let line = raw
            .trim()
            .strip_prefix("export ")
            .unwrap_or(raw.trim())
            .trim();
        if line.is_empty() || line.starts_with('#') {
            continue;
        }
        let Some((name, value)) = line.split_once('=') else {
            continue;
        };
        let name = name.trim();
        if name.is_empty() {
            continue;
        }
        entries.push((name.to_string(), value.trim().to_string()));
    }
    Ok(entries)
}

fn resolve_config(
    dotenv: &[(String, String)],
    flag: Option<String>,
    name: &'static str,
) -> Result<String, CliError> {
    if let Some(value) = flag {
        return Ok(value);
    }
    if let Ok(value) = env::var(name) {
        return Ok(value);
    }
    if let Some(value) = dotenv
        .iter()
        .rev()
        .find(|(key, _)| key == name)
        .map(|(_, value)| value.clone())
    {
        return Ok(value);
    }
    Err(CliError::MissingConfig(name))
}

fn parse_prune_provider_duplicates(
    args: &mut impl Iterator<Item = String>,
) -> Result<bool, CliError> {
    let apply = match args.next() {
        Some(flag) if flag == "--apply" => true,
        Some(other) => {
            return Err(CliError::Usage(format!(
                "unknown prune-provider-duplicates flag `{other}` (try --apply)"
            )));
        }
        None => false,
    };
    ensure_no_extra_args(args)?;
    Ok(apply)
}

fn required_arg(
    args: &mut impl Iterator<Item = String>,
    message: &str,
) -> Result<String, CliError> {
    args.next()
        .ok_or_else(|| CliError::Usage(message.to_string()))
}

fn ensure_no_extra_args(args: &mut impl Iterator<Item = String>) -> Result<(), CliError> {
    if let Some(extra) = args.next() {
        return Err(CliError::Usage(format!("unexpected argument `{extra}`")));
    }
    Ok(())
}

fn print_help() {
    println!(
        "whio-cli\n\n\
         Usage:\n\
         \\twhio-cli [--database-url <url>] [--credential-key <key>] create-user <username> [display-name]\n\
         \\twhio-cli [--database-url <url>] [--credential-key <key>] create-facade-account <username> <subsonic|navidrome> <account-username> [label]\n\
         \\twhio-cli [--database-url <url>] [--credential-key <key>] add-facade-password <account-id> [label]\n\
         \\twhio-cli [--database-url <url>] list-facade-accounts <username>\n\
         \\twhio-cli [--database-url <url>] revoke <account-or-credential-id>\n\
         \\twhio-cli [--database-url <url>] assign-admin <username>\n\
         \\twhio-cli [--database-url <url>] link-identity <username> <issuer> <subject>\n\
         \\twhio-cli [--database-url <url>] unlink-identity <issuer> <subject>\n\
         \\twhio-cli [--database-url <url>] list-identities <username>\n\
         \\twhio-cli [--database-url <url>] end-sessions <username>\n\
         \\twhio-cli [--database-url <url>] duplicates [limit]\n\
         \\twhio-cli [--database-url <url>] retention [--evict]\n\
         \\twhio-cli [--database-url <url>] prune-provider-duplicates [--apply]\n\
         \\twhio-cli [--database-url <url>] playlists provision-starter\n\
         \\twhio-cli [--database-url <url>] playlists sync-personalized <user>\n\
         \\twhio-cli [--database-url <url>] playlists refresh <playlist-id|all>\n\
         \twhio-cli [--database-url <url>] playlists runs <playlist-id> [limit]\n\
         \twhio-cli [--database-url <url>] playlists generate <user> <prompt> [--name <name>] [--cadence <seconds>]\n\
         \twhio-cli [--database-url <url>] playlists fork <user> <playlist-id> [new-name]\n\
         \twhio-cli [--database-url <url>] playlists discover <user> [query]\n\
         \twhio-cli [--database-url <url>] playlists subscribe <user> <playlist-id>\n\
         \twhio-cli [--database-url <url>] playlists unsubscribe <user> <playlist-id>\n\\
         \twhio-cli [--database-url <url>] taste recompute <user>\n\
         \twhio-cli [--database-url <url>] taste show <user>\n\
         \twhio-cli [--database-url <url>] taste import-history <user> <file>\n\n\
         Configuration (first match wins):\n\
         \\t--database-url / --credential-key flags\n\
         \\tWHIO_DATABASE_URL / WHIO_CREDENTIAL_KEY environment variables\n\
         \t.env in the current directory"
    );
}

#[cfg(test)]
#[path = "cli_tests.rs"]
mod tests;
