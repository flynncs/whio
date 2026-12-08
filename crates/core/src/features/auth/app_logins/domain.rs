use std::fmt;

use uuid::Uuid;

use crate::features::auth::users::domain::{Principal, UserId, UserRole};

/// A compatibility surface that facade accounts are bound to. A credential
/// issued for one facade is refused by every other facade and by native routes.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Facade {
    /// `/rest` and `/compat/subsonic/rest`
    Subsonic,
    /// `/compat/navidrome` and `/compat/navidrome/rest`
    Navidrome,
}

impl Facade {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Subsonic => "subsonic",
            Self::Navidrome => "navidrome",
        }
    }

    pub fn parse(value: &str) -> Option<Self> {
        match value {
            "subsonic" => Some(Self::Subsonic),
            "navidrome" => Some(Self::Navidrome),
            _ => None,
        }
    }
}

impl fmt::Display for Facade {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.as_str())
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct FacadeAccountId(Uuid);

impl FacadeAccountId {
    pub fn from_uuid(value: Uuid) -> Self {
        Self(value)
    }

    pub fn as_uuid(self) -> Uuid {
        self.0
    }
}

impl fmt::Display for FacadeAccountId {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        self.0.fmt(f)
    }
}

/// A per-app login owned by one native user and bound to one facade.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FacadeAccount {
    pub id: FacadeAccountId,
    pub user_id: UserId,
    pub facade: Facade,
    pub username: String,
    pub label: String,
    pub migrated: bool,
}

/// A recoverable app password. `secret_context` is the associated data the
/// secret was sealed with.
#[derive(Debug, Clone)]
pub struct StoredAppPassword {
    pub id: Uuid,
    pub account_id: FacadeAccountId,
    pub secret_context: Uuid,
    pub encrypted_secret: Vec<u8>,
}

/// The authenticated caller of a facade route.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FacadePrincipal {
    pub user_id: UserId,
    pub account_id: FacadeAccountId,
    pub facade: Facade,
    pub username: String,
}

impl FacadePrincipal {
    pub(crate) fn of(account: &FacadeAccount) -> Self {
        Self {
            user_id: account.user_id,
            account_id: account.id,
            facade: account.facade,
            username: account.username.clone(),
        }
    }

    /// The actor application services see. Facade logins never carry admin
    /// rights, whatever the owning user's role.
    pub fn actor(&self) -> Principal {
        Principal {
            user_id: self.user_id,
            role: UserRole::Member,
        }
    }
}

/// Credentials as a facade client presents them.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum PresentedAuth {
    Password {
        username: String,
        password: String,
    },
    Token {
        username: String,
        token: String,
        salt: String,
    },
    ApiKey {
        secret: String,
    },
}
