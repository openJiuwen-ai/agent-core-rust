//! Duplex-agent react loop support. Mirrors Java
//! `com.openjiuwen.core.duplexagent.react`.
//!
//! `ReactLoop` (Phase 7) and `ReActTaskExecutor` (Phase 8) are sunk;
//! `ReactRuntimeConfig`/policy types are sunk here (they depend only on sunk
//! data carriers + `context_engine` `ProcessorSpec`).

// —— 2026-10-11（C15 门面收窄）：**组内平铺** ——
//
// 子文件/子目录一律 `pub(crate)`，对外只走下方 `pub use` 清单（清单文档 §5 ⑩
// 的目标项，实测 jni ∪ jiuwen-va 消费面）。crate 内深路径不变；非目标项的原
// `pub use` 就地改 `pub(crate) use`（crate 内旧路径照旧可用）。
// **保留** `cockpit_xml_aligner`（support 面子命名空间，不平铺）：两函数名过泛
// （`parse_tool_calls` / `align`），平铺到 `react::` 会撞语义；消费方 jiuwen-va 本就
// 按模块名导入（`react::cockpit_xml_aligner`）⇒ 保留则零改动。
pub(crate) mod background_completion_async_event_emitter;
pub(crate) mod background_completion_policy;
pub(crate) mod background_history_rail;
pub(crate) mod mcp_continue_react_a2a_settle_support;
pub mod cockpit_xml_aligner;
pub(crate) mod context_commit_policy;
pub(crate) mod context_write_phase;
pub(crate) mod late_tool_result_merge_rail;
pub(crate) mod merge_window;
pub(crate) mod provider_history_sanitize_rail;
pub(crate) mod react_loop;
pub(crate) mod react_runtime_config;
pub(crate) mod react_task_executor;
pub(crate) mod reactloop;
pub(crate) mod task_scoped_model_filter_rail;
pub(crate) mod tool_exposure_policy;

// —— 组内平铺 ——
//
// `ToolExposureMode` **取 `tool_exposure_policy` 的那一个**（jiuwen-va 用
// `react::tool_exposure_policy::{ToolExposureMode, ToolExposurePolicy}`）；
// `background_completion_policy` 另有**同名不同型**的 `ToolExposureMode`，不参与平铺
// （crate 内以深路径 `react::background_completion_policy::ToolExposureMode` 引用）。
pub use background_completion_policy::BackgroundCompletionPolicy;
pub use react_runtime_config::ReactRuntimeConfig;
pub use react_task_executor::ReActTaskExecutor;
pub use tool_exposure_policy::{ToolExposureMode, ToolExposurePolicy};

// crate 内沿用（非对外项；深路径照旧可用）
pub(crate) use crate::context::session_history_loader::SessionHistoryLoader;
pub(crate) use crate::duplexagent::duplex_react_agent::DuplexReActAgent;
pub(crate) use background_completion_policy::{
    BackgroundCompletionPolicyBuilder, ResultDelivery, ToolExposureMode as BgToolExposureMode,
};
pub(crate) use context_commit_policy::ContextCommitPolicy;
pub(crate) use context_write_phase::ContextWritePhase;
pub(crate) use react_runtime_config::ReactRuntimeConfigBuilder;
