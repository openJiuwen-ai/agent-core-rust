//! Async MCP tool (duplex extension of `McpTool`). Mirrors Java
//! `com.openjiuwen.core.duplexagent.async.tool`.
//!
//! `AsyncTaskKwargs` is always compiled; the MCP tool implementation is gated
//! on `tools-mcp` so the no-MCP device profile can keep the local dispatch
//! path without `rmcp`.

mod async_task_kwargs;
pub mod async_mcp_tool;
#[cfg(feature = "tools-mcp")]
mod async_mcp_tool_impl;

pub use async_task_kwargs::AsyncTaskKwargs;
#[cfg(feature = "tools-mcp")]
pub use async_mcp_tool_impl::{invoke_mcp_task_tool, AsyncMcpTool};
