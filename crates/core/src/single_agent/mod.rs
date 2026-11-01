//! `single_agent` 模块根：ReAct 实现与其运行时（第 4 层）。
//!
//! 2026-11-01 起底座契约已拆到 `agent_base`（C04）、`skills` 下沉到第 1 层
//! （C03b）、`controller_agent` 独立（C03）；此处只剩 `react_agent` 与 `runtime`，
//! C05 整目录改名为 `react_agent`。

pub mod react_agent;
pub mod runtime;
