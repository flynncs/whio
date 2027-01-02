//! plumbing every whio crate shares: config parsing, the clock, http clients
//! and responses, the job queue, request context and telemetry.

pub mod client_ip;
pub mod clock;
pub mod config;
pub mod http;
pub mod http_response;
pub mod jobs;
pub mod pacing;
pub mod raw_query;
pub mod redact;
pub mod request;
pub mod source_path;
pub mod telemetry;
pub mod timer;
