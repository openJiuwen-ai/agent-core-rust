//! Deep-path compatibility shim for the duplex MCP async tool.
//!
//! `AsyncTaskKwargs` is always available (the duplex local tool dispatch path
//! threads it even without MCP). The MCP implementation (`AsyncMcpTool` and
//! `invoke_mcp_task_tool`) is only compiled with `tools-mcp`; the
//! `cockipt_device_no_mcp` profile omits it.
//!
//! The historical deep path
//! `duplexagent::async_tasks::tool::async_mcp_tool::AsyncTaskKwargs` remains
//! valid for external consumers (e.g. jiuwen-va).

pub use super::async_task_kwargs::AsyncTaskKwargs;

#[cfg(feature = "tools-mcp")]
pub use super::async_mcp_tool_impl::{invoke_mcp_task_tool, AsyncMcpTool};
