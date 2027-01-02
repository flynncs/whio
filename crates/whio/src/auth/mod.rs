//! Native users, sessions (OIDC + web cookies), and per-app facade logins.

pub mod app_logins;
pub mod sessions;
pub mod users;

use std::sync::Arc;

use app_logins::FacadeCredentialService;
use sessions::NativeAuthService;
use users::service::UserDirectory;

#[derive(Clone)]
pub struct Access {
    pub directory: Arc<UserDirectory>,
    pub native: Arc<NativeAuthService>,
    pub facades: Arc<FacadeCredentialService>,
}
