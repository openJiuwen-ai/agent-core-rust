//! Runner-internal helpers for MCP async task lifecycle rounds. Mirrors Java
//! `com.openjiuwen.core.duplexagent.async.runner`.

pub mod mcp_async_task_context;
pub mod mcp_async_task_prompt_builder;
#[cfg(feature = "tools-mcp")]
pub mod mcp_async_task_runner;
