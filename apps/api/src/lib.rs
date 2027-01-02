//! whio-api: the http server. native api, subsonic and navidrome facades.

pub mod facades;
pub mod http;
pub mod startup;
mod state;

pub use state::*;

pub mod cli;
pub mod worker;
