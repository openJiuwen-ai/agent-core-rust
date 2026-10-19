//! MCP client capability helpers for the async task path. Mirrors Java
//! `com.openjiuwen.core.duplexagent.async.client`.

pub mod async_mcp_clients;

pub use async_mcp_clients::require_capabilities;
