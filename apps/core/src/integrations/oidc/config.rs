use reqwest::Url;

use crate::platform::config::{ConfigError, Vars, invalid, secret};

const ISSUER_URL: &str = "WHIO_OIDC_ISSUER_URL";
const CLIENT_ID: &str = "WHIO_OIDC_CLIENT_ID";
const CLIENT_SECRET: &str = "WHIO_OIDC_CLIENT_SECRET";
const CLIENT_SECRET_FILE: &str = "WHIO_OIDC_CLIENT_SECRET_FILE";
const PUBLIC_URL: &str = "WHIO_PUBLIC_URL";

/// Native sign-in through an OpenID Connect provider. Enabled by setting the
/// issuer; the client and the public URL are then required.
#[derive(Clone)]
pub struct Config {
    /// Exactly as the provider states it in its tokens (no added slash).
    pub issuer_url: String,
    pub client_id: String,
    pub client_secret: String,
    /// Where users reach whio; the callback is `<public_url>/auth/callback`.
    pub public_url: Url,
}

impl std::fmt::Debug for Config {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Config")
            .field("issuer_url", &self.issuer_url)
            .field("client_id", &self.client_id)
            .field("client_secret", &"<redacted>")
            .field("public_url", &self.public_url.as_str())
            .finish()
    }
}

impl Config {
    pub fn redirect_url(&self) -> Url {
        self.public_url
            .join("auth/callback")
            .expect("callback path joins a base URL")
    }

    pub fn secure_cookies(&self) -> bool {
        self.public_url.scheme() == "https"
    }
}

pub(crate) fn from_vars(vars: &Vars) -> Result<Option<Config>, ConfigError> {
    let Some(raw_issuer) = vars.get(ISSUER_URL).filter(|raw| !raw.trim().is_empty()) else {
        return Ok(None);
    };
    http_url(ISSUER_URL, raw_issuer)?;
    let issuer_url = raw_issuer.trim().to_owned();
    let client_id = vars
        .get(CLIENT_ID)
        .map(|raw| raw.trim())
        .filter(|raw| !raw.is_empty())
        .ok_or(ConfigError::Missing { name: CLIENT_ID })?
        .to_owned();
    let client_secret =
        secret(vars, CLIENT_SECRET, CLIENT_SECRET_FILE)?.ok_or(ConfigError::Missing {
            name: CLIENT_SECRET,
        })?;
    let raw_public = vars
        .get(PUBLIC_URL)
        .ok_or(ConfigError::Missing { name: PUBLIC_URL })?;
    let mut public_url = http_url(PUBLIC_URL, raw_public)?;
    if public_url.query().is_some() || public_url.fragment().is_some() {
        return Err(invalid(
            PUBLIC_URL,
            raw_public,
            "must not carry a query or fragment",
        ));
    }
    if !public_url.path().ends_with('/') {
        let path = format!("{}/", public_url.path());
        public_url.set_path(&path);
    }

    Ok(Some(Config {
        issuer_url,
        client_id,
        client_secret,
        public_url,
    }))
}

fn http_url(name: &'static str, raw: &str) -> Result<Url, ConfigError> {
    let url = raw
        .trim()
        .parse::<Url>()
        .map_err(|_| invalid(name, raw, "must be an absolute HTTP(S) URL"))?;
    if !matches!(url.scheme(), "http" | "https") || url.host_str().is_none() {
        return Err(invalid(name, raw, "must be an absolute HTTP(S) URL"));
    }
    Ok(url)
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

    const COMPLETE: [(&str, &str); 4] = [
        (ISSUER_URL, "https://auth.example.test"),
        (CLIENT_ID, "whio"),
        (CLIENT_SECRET, "s3cret"),
        (PUBLIC_URL, "https://whio.example.test"),
    ];

    #[test]
    fn absent_or_blank_issuer_disables_sign_in() {
        assert!(from_vars(&vars(&[])).unwrap().is_none());
        assert!(from_vars(&vars(&[(ISSUER_URL, " ")])).unwrap().is_none());
    }

    #[test]
    fn a_complete_configuration_derives_the_callback() {
        let config = from_vars(&vars(&COMPLETE)).unwrap().unwrap();
        assert_eq!(
            config.redirect_url().as_str(),
            "https://whio.example.test/auth/callback"
        );
        assert!(config.secure_cookies());
        assert!(!format!("{config:?}").contains("s3cret"));
    }

    #[test]
    fn a_public_url_with_a_path_keeps_it() {
        let mut values = COMPLETE.to_vec();
        values[3] = (PUBLIC_URL, "http://lan.test:3000/whio");
        let config = from_vars(&vars(&values)).unwrap().unwrap();
        assert_eq!(
            config.redirect_url().as_str(),
            "http://lan.test:3000/whio/auth/callback"
        );
        assert!(!config.secure_cookies());
    }

    #[test]
    fn each_required_value_is_reported_when_missing() {
        for missing in [CLIENT_ID, CLIENT_SECRET, PUBLIC_URL] {
            let values: Vec<_> = COMPLETE
                .iter()
                .copied()
                .filter(|(name, _)| *name != missing)
                .collect();
            assert!(
                matches!(from_vars(&vars(&values)), Err(ConfigError::Missing { name }) if name == missing),
                "missing: {missing}"
            );
        }
    }

    #[test]
    fn non_http_urls_are_rejected() {
        for (name, value) in [(ISSUER_URL, "ftp://auth.test"), (PUBLIC_URL, "whio.test")] {
            let mut values = COMPLETE.to_vec();
            values.retain(|(n, _)| *n != name);
            values.push((name, value));
            assert!(from_vars(&vars(&values)).is_err(), "{name}");
        }
    }
}
