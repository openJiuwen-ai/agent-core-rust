//! MCP async task module. Mirrors Java
//! `com.openjiuwen.core.duplexagent.async`.
//!
//! Named `async_tasks` (not `async`) because `async` is a Rust keyword.

pub mod api;
pub mod client;
pub mod input;
pub mod progress;
pub mod rails;
pub mod runner;
pub mod tool;
