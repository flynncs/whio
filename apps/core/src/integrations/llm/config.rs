use std::{fmt, time::Duration};

use reqwest::Url;

use crate::platform::config::{ConfigError, Vars, invalid, parse_timeout, secret};

const LLM_ENABLED: &str = "WHIO_LLM_ENABLED";
const LLM_BASE_URL: &str = "WHIO_LLM_BASE_URL";
const LLM_MODEL: &str = "WHIO_LLM_MODEL";
const LLM_API_KEY: &str = "WHIO_LLM_API_KEY";
const LLM_API_KEY_FILE: &str = "WHIO_LLM_API_KEY_FILE";
const LLM_TIMEOUT: &str = "WHIO_LLM_TIMEOUT";
const LLM_MAX_TURNS: &str = "WHIO_LLM_MAX_TURNS";
const LLM_MAX_TOKENS: &str = "WHIO_LLM_MAX_TOKENS";

pub const DEFAULT_LLM_TIMEOUT_SECONDS: u64 = 30;
pub const MAX_LLM_TIMEOUT_SECONDS: u64 = 300;
pub const DEFAULT_LLM_MAX_TURNS: u32 = 8;
pub const MAX_LLM_MAX_TURNS: u32 = 20;
pub const DEFAULT_LLM_MAX_TOKENS: u32 = 2048;
pub const MIN_LLM_MAX_TOKENS: u32 = 64;
pub const MAX_LLM_MAX_TOKENS: u32 = 32_768;

/// Secret-safe wrapper around the LLM API bearer token.
#[derive(Clone, PartialEq, Eq)]
pub struct LlmApiKey(String);

impl LlmApiKey {
    pub fn new(raw: String) -> Option<Self> {
        let trimmed = raw.trim();
        if trimmed.is_empty() {
            return None;
        }
        Some(Self(trimmed.to_owned()))
    }

    pub(crate) fn expose(&self) -> &str {
        &self.0
    }
}

impl fmt::Debug for LlmApiKey {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("<redacted>")
    }
}

#[derive(Clone)]
pub struct Config {
    pub base_url: Url,
    pub model: String,
    pub api_key: Option<LlmApiKey>,
    pub timeout: Duration,
    pub max_turns: u32,
    pub max_tokens: u32,
}

impl fmt::Debug for Config {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Config")
            .field("base_url", &self.base_url.as_str())
            .field("model", &self.model)
            .field("api_key", &self.api_key.as_ref().map(|_| "<redacted>"))
            .field("timeout", &self.timeout)
            .field("max_turns", &self.max_turns)
            .field("max_tokens", &self.max_tokens)
            .finish()
    }
}

pub(crate) fn from_vars(vars: &Vars) -> Result<Option<Config>, ConfigError> {
    let enabled = match vars.get(LLM_ENABLED) {
        Some(raw) => raw
            .parse()
            .map_err(|_| invalid(LLM_ENABLED, raw, "must be true or false"))?,
        None => false,
    };
    if !enabled {
        return Ok(None);
    }

    let raw_url = vars
        .get(LLM_BASE_URL)
        .ok_or(ConfigError::Missing { name: LLM_BASE_URL })?;
    let base_url = raw_url
        .parse::<Url>()
        .map_err(|_| invalid(LLM_BASE_URL, raw_url, "must be an absolute HTTP(S) URL"))?;
    if !matches!(base_url.scheme(), "http" | "https") || base_url.host_str().is_none() {
        return Err(invalid(
            LLM_BASE_URL,
            raw_url,
            "must be an absolute HTTP(S) URL",
        ));
    }

    let raw_model = vars
        .get(LLM_MODEL)
        .ok_or(ConfigError::Missing { name: LLM_MODEL })?;
    let model = raw_model.trim();
    if model.is_empty() || model.chars().count() > 200 {
        return Err(invalid(LLM_MODEL, raw_model, "must be 1 to 200 characters"));
    }

    let api_key = secret(vars, LLM_API_KEY, LLM_API_KEY_FILE)?
        .map(|raw| {
            LlmApiKey::new(raw)
                .ok_or_else(|| invalid(LLM_API_KEY, "<redacted>", "must not be blank"))
        })
        .transpose()?;

    let timeout = parse_timeout(vars, LLM_TIMEOUT, DEFAULT_LLM_TIMEOUT_SECONDS)?;
    if timeout > Duration::from_secs(MAX_LLM_TIMEOUT_SECONDS) {
        return Err(invalid(
            LLM_TIMEOUT,
            &timeout.as_secs().to_string(),
            "must be at most 300 seconds",
        ));
    }

    let max_turns = parse_bounded_u32(
        vars,
        LLM_MAX_TURNS,
        DEFAULT_LLM_MAX_TURNS,
        1,
        MAX_LLM_MAX_TURNS,
    )?;
    let max_tokens = parse_bounded_u32(
        vars,
        LLM_MAX_TOKENS,
        DEFAULT_LLM_MAX_TOKENS,
        MIN_LLM_MAX_TOKENS,
        MAX_LLM_MAX_TOKENS,
    )?;

    Ok(Some(Config {
        base_url,
        model: model.to_owned(),
        api_key,
        timeout,
        max_turns,
        max_tokens,
    }))
}

fn parse_bounded_u32(
    vars: &Vars,
    name: &'static str,
    default: u32,
    min: u32,
    max: u32,
) -> Result<u32, ConfigError> {
    let default_str = default.to_string();
    let raw = vars.get(name).map(String::as_str).unwrap_or(&default_str);
    let value = raw
        .parse::<u32>()
        .map_err(|_| invalid(name, raw, "must be a positive integer"))?;
    if !(min..=max).contains(&value) {
        return Err(invalid(name, raw, "is out of allowed range"));
    }
    Ok(value)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn vars(entries: &[(&str, &str)]) -> Vars {
        entries
            .iter()
            .map(|(k, v)| ((*k).to_owned(), (*v).to_owned()))
            .collect()
    }

    #[test]
    fn disabled_by_default_even_when_url_and_key_are_set() {
        assert!(
            from_vars(&vars(&[
                (LLM_BASE_URL, "https://api.example.test/v1"),
                (LLM_API_KEY, "sk-super-secret"),
                (LLM_MODEL, "gpt-4o-mini"),
                (LLM_TIMEOUT, "not-a-number"),
            ]))
            .unwrap()
            .is_none()
        );
        assert!(
            from_vars(&vars(&[
                (LLM_ENABLED, "false"),
                (LLM_BASE_URL, "https://api.example.test/v1"),
                (LLM_API_KEY, "sk-super-secret"),
            ]))
            .unwrap()
            .is_none()
        );
    }

    #[test]
    fn enabled_config_uses_defaults_and_redacts_api_key_in_debug() {
        let cfg = from_vars(&vars(&[
            (LLM_ENABLED, "true"),
            (LLM_BASE_URL, "https://api.example.test/v1"),
            (LLM_MODEL, "gpt-4o-mini"),
            (LLM_API_KEY, "sk-super-secret-value"),
        ]))
        .unwrap()
        .unwrap();

        assert_eq!(cfg.base_url.as_str(), "https://api.example.test/v1");
        assert_eq!(cfg.model, "gpt-4o-mini");
        assert_eq!(cfg.timeout, Duration::from_secs(30));
        assert_eq!(cfg.max_turns, 8);
        assert_eq!(cfg.max_tokens, 2048);
        assert_eq!(
            cfg.api_key.as_ref().map(LlmApiKey::expose),
            Some("sk-super-secret-value")
        );

        let dbg = format!("{cfg:?}");
        assert!(!dbg.contains("sk-super-secret-value"));
        assert!(dbg.contains("<redacted>"));
    }

    #[test]
    fn enabled_config_validates_url_model_and_bounds() {
        assert!(from_vars(&vars(&[(LLM_ENABLED, "true")])).is_err());
        assert!(
            from_vars(&vars(&[
                (LLM_ENABLED, "true"),
                (LLM_BASE_URL, "file:///etc/passwd"),
                (LLM_MODEL, "m"),
            ]))
            .is_err()
        );
        assert!(
            from_vars(&vars(&[
                (LLM_ENABLED, "true"),
                (LLM_BASE_URL, "https://api.example.test/v1"),
                (LLM_MODEL, "   "),
            ]))
            .is_err()
        );
        assert!(
            from_vars(&vars(&[
                (LLM_ENABLED, "true"),
                (LLM_BASE_URL, "https://api.example.test/v1"),
                (LLM_MODEL, "m"),
                (LLM_MAX_TURNS, "0"),
            ]))
            .is_err()
        );
        assert!(
            from_vars(&vars(&[
                (LLM_ENABLED, "true"),
                (LLM_BASE_URL, "https://api.example.test/v1"),
                (LLM_MODEL, "m"),
                (LLM_MAX_TOKENS, "10"),
            ]))
            .is_err()
        );
    }
}
