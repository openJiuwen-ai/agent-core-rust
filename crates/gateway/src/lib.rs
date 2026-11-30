//! Host-owned platform ingress and calendar scheduling.
//!
//! Gateway is an embedded library, not a separate server or execution engine.
//! It owns channel adapters, inbound de-duplication, delivery retries and
//! cron schedule computation. Agent creation, session management and query
//! execution belong to the Host UI: gateway hands work out via
//! `ChannelService::poll_inbound` / `CronService::poll_due` and the Host writes
//! results back with `complete_inbound` / `complete_due`.
pub mod channel;
pub mod cron;
// Compatibility paths; implementations belong to channel/adapters and cron.
#[cfg(feature = "feishu")]
pub use channel::adapters::feishu;
pub mod deps;
pub mod lifecycle;
pub mod management;
pub mod model;
pub use cron::schedule;
pub mod store;
pub mod types;
pub use cron::due;
mod work;

#[derive(Debug, thiserror::Error)]
pub enum Error {
    #[error("invalid input: {0}")]
    Invalid(String),
    #[error("conflict: {0}")]
    Conflict(String),
    #[error("not authorized: {0}")]
    Denied(String),
    #[error("not found: {0}")]
    NotFound(String),
    #[error("storage: {0}")]
    Io(#[from] std::io::Error),
    #[error("JSON: {0}")]
    Json(#[from] serde_json::Error),
    #[error("service: {0}")]
    Service(String),
}
pub type Result<T> = std::result::Result<T, Error>;
