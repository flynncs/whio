//! the bundle of credential services the http layer hands to each route.

use std::sync::Arc;

use crate::features::{
    facade_access::FacadeCredentialService, identity::service::UserDirectory,
    native_auth::NativeAuthService,
};

/// The two credential planes the HTTP layer needs: native users with their
/// sign-in sessions, and facade accounts that only the compatibility facades
/// consult.
#[derive(Clone)]
pub struct Access {
    pub directory: Arc<UserDirectory>,
    pub native: Arc<NativeAuthService>,
    pub facades: Arc<FacadeCredentialService>,
}
