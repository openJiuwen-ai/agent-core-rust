//! MCP async task API contracts. Mirrors Java
//! `com.openjiuwen.core.duplexagent.async.api`.

pub mod mcp_async_task_contracts;
pub mod mcp_async_task_operations;
pub mod mcp_async_task_progress_payload;
pub mod mcp_async_task_progress_query_formatter;
pub mod mcp_async_task_progress_support;
pub mod mcp_async_task_prompt_config;
pub mod mcp_async_task_result_sink;
pub mod mcp_async_task_result_sink_source;

pub use mcp_async_task_contracts::McpAsyncTaskContracts;
pub use mcp_async_task_progress_payload::{
    McpAsyncTaskProgressPayload, McpAsyncTaskProgressPayloadBuilder,
};
pub use mcp_async_task_progress_support::{
    after_progress_settled, resolve_progress_payload,
};
pub use mcp_async_task_prompt_config::McpAsyncTaskPromptConfig;
pub use mcp_async_task_result_sink::McpAsyncTaskResultSink;
pub use mcp_async_task_result_sink_source::McpAsyncTaskResultSinkSource;
