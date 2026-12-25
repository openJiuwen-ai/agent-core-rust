//! Typed kwargs for the duplex MCP async-task direct chain.
//!
//! Kept in an always-compiled module (not behind `tools-mcp`) because the
//! duplex ability manager and the local tool dispatch path thread this type
//! even when no MCP tool is available. The deep compatibility path
//! `async_tasks::tool::async_mcp_tool::AsyncTaskKwargs` re-exports this type.

use std::sync::{Arc, Mutex};

use serde_json::{Map, Value};

use crate::duplexagent::async_tasks::api::mcp_async_task_prompt_config::McpAsyncTaskPromptConfig;
use crate::duplexagent::async_tasks::api::mcp_async_task_result_sink::McpAsyncTaskResultSink;
use crate::duplexagent::duplex_controller::DuplexController;
use crate::session::agent_session::TaskScopedAgentSessionApi;

/// Typed kwargs for the MCP async-task direct chain. Mirrors the Java `kwargs`
/// map: object kwargs (controller / sink / session / prompts) become `Arc<…>`
/// fields; `Value`-shaped kwargs (`mcp_request_meta`, `mcp_response_meta_sink`,
/// `mcp_timeout`, `force_mcp_tasks`) become native Rust types. All fields
/// mirror the java `kwargsValue(kwargs, KEY, type)` lookups in
/// `AsyncMcpTool.invoke`.
#[derive(Clone)]
pub struct AsyncTaskKwargs {
    /// `_mcp_async_task_controller` (java `Controller`).
    pub controller: Option<Arc<DuplexController>>,
    /// `_mcp_async_task_sink` (java `McpAsyncTaskResultSink`).
    pub sink: Option<Arc<dyn McpAsyncTaskResultSink>>,
    /// `_mcp_async_task_prompts` (java `McpAsyncTaskPromptConfig`).
    pub prompts: Option<McpAsyncTaskPromptConfig>,
    /// `session` (java `AgentSessionApi`).
    pub session: Option<Arc<TaskScopedAgentSessionApi>>,
    /// `mcp_request_meta` (java `Map`).
    pub request_meta: Option<Value>,
    /// `mcp_response_meta_sink` (java mutable `Map` sink). Java's
    /// `drainIntoSink` mutates this live map; rust threads it as a shared
    /// `Arc<Mutex<Map>>` so the drain can write back. `None` == absent (java
    /// `drainIntoSink` no-ops on a non-`Map`/empty sink).
    pub response_meta_sink: Option<Arc<Mutex<Map<String, Value>>>>,
    /// `mcp_timeout` 的秒数。未提供时不设置本次调用的超时。
    pub timeout: Option<f32>,
    /// `force_mcp_tasks` (java `Boolean.TRUE`).
    pub force_mcp_tasks: bool,
    /// `skip_inputs_validate` (java `Boolean.TRUE`).
    pub skip_inputs_validate: bool,
    /// `skip_none_value` presence+value (java: `!containsKey ||
    /// TRUE`). Defaults to `true` (the java default when absent).
    pub skip_none_value: bool,
}

impl Default for AsyncTaskKwargs {
    fn default() -> Self {
        Self {
            controller: None,
            sink: None,
            prompts: None,
            session: None,
            request_meta: None,
            response_meta_sink: None,
            timeout: None,
            force_mcp_tasks: false,
            skip_inputs_validate: false,
            // Java: `!options.containsKey("skip_none_value") ||
            // Boolean.TRUE.equals(options.get("skip_none_value"))` -> defaults
            // to true when the key is absent.
            skip_none_value: true,
        }
    }
}

impl AsyncTaskKwargs {
    /// 每次调度都重新读取回调写入的请求元数据，避免重试时沿用前一次的值。
    pub(crate) fn with_rail_inputs(mut self, inputs: &Value) -> Self {
        self.request_meta = inputs
            .get("tool_request_meta")
            .filter(|meta| meta.as_object().is_some_and(|map| !map.is_empty()))
            .cloned();
        self
    }
}
