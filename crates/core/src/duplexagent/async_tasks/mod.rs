//! MCP async task module. Mirrors Java
//! `com.openjiuwen.core.duplexagent.async`.
//!
//! Named `async_tasks` (not `async`) because `async` is a Rust keyword.

// —— 2026-10-11（C15 门面收窄）：**组内平铺** ——
//
// 子文件/子目录一律 `pub(crate)`，对外只走下方 `pub use` 清单（清单文档 §5 ⑩
// 的目标项，实测 jni ∪ jiuwen-va 消费面）。crate 内深路径不变；非目标项的原
// `pub use` 就地改 `pub(crate) use`（crate 内旧路径照旧可用）。
pub(crate) mod api;
pub(crate) mod client;
pub(crate) mod input;
pub(crate) mod progress;
pub(crate) mod rails;
pub(crate) mod runner;
pub(crate) mod tool;

// —— 组内平铺 ——
pub use api::mcp_async_task_progress_payload::McpAsyncTaskProgressPayload;
pub use api::mcp_async_task_progress_query_formatter::McpAsyncTaskProgressQueryFormatter;
pub use api::mcp_async_task_progress_support::{after_progress_settled, resolve_progress_payload};
pub use api::mcp_async_task_result_sink::McpAsyncTaskResultSink;
pub use runner::mcp_async_task_context::McpAsyncTaskContext;
// `AsyncTaskKwargs` 系清单文档 §3.2 ⑧ 漏扫项（jiuwen-va
// `bbp_navigation_lifecycle.rs:182` 在用 `async_tasks::tool::async_mcp_tool::AsyncTaskKwargs`）
// ⇒ 一并平铺。
pub use tool::async_mcp_tool::AsyncTaskKwargs;
