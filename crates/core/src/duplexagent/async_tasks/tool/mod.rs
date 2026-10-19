//! Async MCP tool (duplex extension of `McpTool`). Mirrors Java
//! `com.openjiuwen.core.duplexagent.async.tool`.

pub mod async_mcp_tool;

pub use async_mcp_tool::{invoke_mcp_task_tool, AsyncMcpTool, AsyncTaskKwargs};
