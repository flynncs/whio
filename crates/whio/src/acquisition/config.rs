use std::{
    path::{Path, PathBuf},
    time::Duration,
};

use crate::platform::config::{ConfigError, Vars, invalid, parse_timeout};

const ENABLED: &str = "WHIO_ACQUISITION_ENABLED";
const STAGING_DIR: &str = "WHIO_ACQUISITION_STAGING_DIR";
const LIBRARY_DIR: &str = "WHIO_ACQUISITION_LIBRARY_DIR";
const CANDIDATE_BUDGET: &str = "WHIO_ACQUISITION_CANDIDATE_BUDGET";
const TRANSFER_TIMEOUT: &str = "WHIO_ACQUISITION_TRANSFER_TIMEOUT_SECONDS";
const POLL: &str = "WHIO_ACQUISITION_POLL_SECONDS";
const RACE_WIDTH: &str = "WHIO_ACQUISITION_RACE_WIDTH";
const START_TIMEOUT: &str = "WHIO_ACQUISITION_START_TIMEOUT_SECONDS";

#[derive(Debug, Clone)]
pub struct AcquisitionConfig {
    pub enabled: bool,
    pub staging_dir: Option<PathBuf>,
    pub library_dir: Option<PathBuf>,
    pub candidate_budget: usize,
    pub race_width: usize,
    pub start_timeout: Duration,
    pub transfer_timeout: Duration,
    pub poll: Duration,
}

impl AcquisitionConfig {
    pub fn enabled_from_vars(vars: &Vars) -> Result<bool, ConfigError> {
        match vars.get(ENABLED).map(|s| s.trim()) {
            None | Some("false") => Ok(false),
            Some("true") => Ok(true),
            Some(raw) => Err(invalid(ENABLED, raw, "must be true or false")),
        }
    }

    pub fn from_vars(
        vars: &Vars,
        slskd_enabled: bool,
        musicbrainz_enabled: bool,
        media_roots: &[PathBuf],
    ) -> Result<Self, ConfigError> {
        let enabled = Self::enabled_from_vars(vars)?;
        let candidate_budget = bounded_usize(vars, CANDIDATE_BUDGET, 6, 1, 20)?;
        let race_width = bounded_usize(vars, RACE_WIDTH, 3, 1, 5)?;
        let start_timeout = bounded_seconds(vars, START_TIMEOUT, 600, 30, 7200)?;
        let transfer_timeout = bounded_seconds(vars, TRANSFER_TIMEOUT, 1800, 60, 86_400)?;
        let poll = bounded_seconds(vars, POLL, 10, 1, 300)?;

        if !enabled {
            return Ok(Self {
                enabled: false,
                staging_dir: None,
                library_dir: None,
                candidate_budget,
                race_width,
                start_timeout,
                transfer_timeout,
                poll,
            });
        }

        if !slskd_enabled {
            return Err(ConfigError::Missing {
                name: "WHIO_SLSKD_ENABLED",
            });
        }
        if !musicbrainz_enabled {
            return Err(ConfigError::Missing {
                name: "WHIO_MUSICBRAINZ_ENABLED",
            });
        }

        let staging_dir = absolute(vars, STAGING_DIR)?;
        let library_dir = absolute(vars, LIBRARY_DIR)?;
        if !root_is_trusted(&staging_dir) {
            return Err(invalid(
                STAGING_DIR,
                &staging_dir.display().to_string(),
                "must have a canonical directory ancestor and no symlinks",
            ));
        }
        if !media_roots.contains(&library_dir) {
            return Err(invalid(
                LIBRARY_DIR,
                &library_dir.display().to_string(),
                "must equal one of WHIO_MEDIA_ROOTS",
            ));
        }
        if media_roots
            .iter()
            .any(|r| staging_dir.starts_with(r) || r.starts_with(&staging_dir))
        {
            return Err(invalid(
                STAGING_DIR,
                &staging_dir.display().to_string(),
                "must not overlap a media root",
            ));
        }

        Ok(Self {
            enabled: true,
            staging_dir: Some(staging_dir),
            library_dir: Some(library_dir),
            candidate_budget,
            race_width,
            start_timeout,
            transfer_timeout,
            poll,
        })
    }

    pub fn staging_dir(&self) -> Option<&Path> {
        self.staging_dir.as_deref()
    }

    pub fn library_dir(&self) -> Option<&Path> {
        self.library_dir.as_deref()
    }
}

fn absolute(vars: &Vars, name: &'static str) -> Result<PathBuf, ConfigError> {
    let raw = vars.get(name).ok_or(ConfigError::Missing { name })?;
    let path = PathBuf::from(raw);
    if !path.is_absolute() {
        return Err(invalid(name, raw, "must be an absolute path"));
    }
    Ok(path)
}

pub(crate) fn root_is_trusted(path: &Path) -> bool {
    let mut current = PathBuf::new();
    let mut deepest = None;
    for component in path.components() {
        if !matches!(
            component,
            std::path::Component::Normal(_)
                | std::path::Component::RootDir
                | std::path::Component::Prefix(_)
        ) {
            return false;
        }
        current.push(component);
        match std::fs::symlink_metadata(&current) {
            Ok(meta) if meta.is_dir() && !meta.file_type().is_symlink() => {
                deepest = Some(current.clone());
            }
            Ok(_) => return false,
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => {}
            Err(_) => return false,
        }
    }
    deepest.is_some_and(|dir| std::fs::canonicalize(&dir).is_ok_and(|c| c == dir))
}

fn bounded_usize(
    vars: &Vars,
    name: &'static str,
    default: usize,
    min: usize,
    max: usize,
) -> Result<usize, ConfigError> {
    let value = match vars.get(name) {
        Some(raw) => raw
            .parse::<usize>()
            .map_err(|_| invalid(name, raw, "must be a positive integer"))?,
        None => default,
    };
    if !(min..=max).contains(&value) {
        return Err(invalid(
            name,
            &value.to_string(),
            "must be within the allowed range",
        ));
    }
    Ok(value)
}

fn bounded_seconds(
    vars: &Vars,
    name: &'static str,
    default_seconds: u64,
    min: u64,
    max: u64,
) -> Result<Duration, ConfigError> {
    let value = parse_timeout(vars, name, default_seconds)?;
    if !(min..=max).contains(&value.as_secs()) {
        return Err(invalid(
            name,
            &value.as_secs().to_string(),
            "must be within the allowed range",
        ));
    }
    Ok(value)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn vars(values: &[(&str, &str)]) -> Vars {
        values
            .iter()
            .map(|(k, v)| ((*k).to_owned(), (*v).to_owned()))
            .collect()
    }

    fn media() -> Vec<PathBuf> {
        vec![PathBuf::from("/music")]
    }

    fn enabled() -> Vars {
        vars(&[
            ("WHIO_ACQUISITION_ENABLED", "true"),
            ("WHIO_ACQUISITION_STAGING_DIR", "/staging"),
            ("WHIO_ACQUISITION_LIBRARY_DIR", "/music"),
        ])
    }

    #[test]
    fn disabled_by_default_and_validates_dependencies_and_paths() {
        let cfg = AcquisitionConfig::from_vars(&Vars::new(), false, false, &[]).unwrap();
        assert!(!cfg.enabled);
        assert_eq!(cfg.candidate_budget, 6);
        assert_eq!(cfg.race_width, 3);
        assert!(
            AcquisitionConfig::from_vars(
                &vars(&[("WHIO_ACQUISITION_ENABLED", "maybe")]),
                true,
                true,
                &media()
            )
            .is_err()
        );
        assert!(AcquisitionConfig::from_vars(&enabled(), false, true, &media()).is_err());
        assert!(AcquisitionConfig::from_vars(&enabled(), true, false, &media()).is_err());
        assert!(AcquisitionConfig::from_vars(&enabled(), true, true, &media()).is_ok());

        for staging in ["/music/staging", "/", "/music/../staging-aq"] {
            let v = vars(&[
                ("WHIO_ACQUISITION_ENABLED", "true"),
                ("WHIO_ACQUISITION_STAGING_DIR", staging),
                ("WHIO_ACQUISITION_LIBRARY_DIR", "/music"),
            ]);
            assert!(AcquisitionConfig::from_vars(&v, true, true, &media()).is_err());
        }
    }

    #[test]
    fn numeric_bounds_are_enforced() {
        for (name, ok, bad) in [
            (CANDIDATE_BUDGET, ["1", "20"], ["0", "21"]),
            (RACE_WIDTH, ["1", "5"], ["0", "6"]),
            (START_TIMEOUT, ["30", "7200"], ["29", "7201"]),
            (TRANSFER_TIMEOUT, ["60", "86400"], ["59", "86401"]),
            (POLL, ["1", "300"], ["0", "301"]),
        ] {
            for val in ok {
                let mut v = enabled();
                v.insert(name.to_owned(), val.to_owned());
                assert!(AcquisitionConfig::from_vars(&v, true, true, &media()).is_ok());
            }
            for val in bad {
                let mut v = enabled();
                v.insert(name.to_owned(), val.to_owned());
                assert!(AcquisitionConfig::from_vars(&v, true, true, &media()).is_err());
            }
        }
    }
}
