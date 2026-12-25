//! Agent rails — 薄门面。
//!
//! 契约层（`AgentRail` / `AgentCallbackContext` / `AgentRef` / 执行器与各类
//! 载荷类型）按主类型拆进同目录 8 个文件；内置实现分家在 `builtin/`。模块机制
//! 说明（Java 反射 → trait 派发、上下文状态模型）见 [`agent_rail`] 与
//! [`agent_callback_context`] 的模块文档。对外 `pub use` 逐项与原路径一致。

mod agent_callback_context;
mod agent_callback_event;
mod agent_callback_firer;
mod agent_rail;
mod agent_ref;
mod builtin;
mod event_inputs;
mod rail_directives;
mod rail_executor;
// 步骤级短路的判定函数：react_agent 内联循环与后续 duplex 对齐都要复用，
// 故按 crate 内可见开放（非对外公开 API）。
pub(crate) mod step_shortcut;
#[path = "../../foundation/singleagent/rail/tool_call_inputs_with_meta.rs"]
mod tool_call_inputs_with_meta;
#[path = "../../foundation/singleagent/rail/tool_call_inputs_with_meta_builder.rs"]
mod tool_call_inputs_with_meta_builder;

#[cfg(test)]
mod tests;

pub use agent_callback_context::{AgentCallbackContext, InvocationContext};
pub use agent_callback_event::AgentCallbackEvent;
pub use agent_callback_firer::AgentCallbackFirer;
// 契约面（原路径）：crate 内当前无消费者，保留以免破坏既有导出。
#[allow(unused_imports)]
pub use agent_callback_firer::SteeringQueue;
pub use agent_rail::{fire_rail_event, AgentRail};
pub use agent_ref::{AgentRef, ModelContextRef};
pub use event_inputs::{EventInputs, InvokeInputs, ModelCallInputs, ToolCallInputs};
pub use rail_directives::{ForceFinishRequest, RetryRequest};
pub use rail_executor::{RailError, RailExecutor, RailOutcome};
pub use tool_call_inputs_with_meta::ToolCallInputsWithMeta;

/// `SessionRef` 契约本体在 `session::session_ref`（2026-09-30 下沉），rail 侧
/// 原路径 re-export，历史消费方路径不变。
pub use crate::session::SessionRef;

#[cfg(feature = "memory-external")]
pub use builtin::MemoryRail;
#[cfg(feature = "memory-longterm")]
pub use builtin::ReActAgentMemoryRail;
