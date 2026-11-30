//! MCP client capability helpers for the async task path. Mirrors Java
//! `com.openjiuwen.core.duplexagent.async.client`.

#[cfg(feature = "tools-mcp")]
pub mod async_mcp_clients;

#[cfg(feature = "tools-mcp")]
pub use async_mcp_clients::require_capabilities;
