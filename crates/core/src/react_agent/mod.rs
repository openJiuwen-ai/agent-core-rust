//! `react_agent` 模块根：ReAct 实现与其运行时（第 4 层）。
//!
//! 2026-11-01 起底座契约已拆到 `agent_base`（C04）、`skills` 下沉到第 1 层
//! （C03b）、`controller_agent` 独立（C03）；本模块由原 agent 实现模块整体改名
//! 而来（C05），只剩 `react_agent` 与 `runtime`，对外仍只经 `agents::*` 门面。
//!
//! 本文件补两条短路径 `crate::react_agent::{ReActAgent, ReactTaskExecutor}`
//! （后者 C05a 自 `controller` 迁入）；`pub(crate) mod agent_registry;` 是 C06
//! 三拆出的 ReAct 半边注册表，对外经 `agents::agent_registry`。
//! 独立使用 ReAct 无需 Controller 运行时；`ReactTaskExecutor` 仅在同时启用
//! `react_agent` 和 `controller` feature 时编译并导出。

pub(crate) mod agent_registry;
mod execution;
pub mod react_agent;
#[cfg(feature = "controller")]
mod react_task_executor;
pub mod runtime;

pub use self::execution::{IterationLimitAction, ReActExecutionOptions};
pub use self::react_agent::ReActAgent;
#[cfg(feature = "controller")]
pub use self::react_task_executor::ReactTaskExecutor;
