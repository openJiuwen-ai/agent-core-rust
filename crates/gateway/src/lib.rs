//! Host-owned platform ingress and calendar scheduling, directly using Core's
//! per-run ReactRuntime. Gateway is an embedded library, not a separate server
//! or execution engine.
pub mod channel;
pub mod core_run;
pub mod cron;
// Compatibility paths; implementations belong to channel/adapters and cron.
#[cfg(feature = "feishu")]
pub use channel::adapters::feishu;
pub mod lifecycle;
pub mod model;
pub use cron::schedule;
pub mod store;
pub use cron::tools;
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
    #[error("Core: {0}")]
    Core(#[from] openjiuwen_core::agents::runtime::RuntimeError),
    #[error("service: {0}")]
    Service(String),
}
pub type Result<T> = std::result::Result<T, Error>;
