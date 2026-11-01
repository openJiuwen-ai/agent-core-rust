//! `agent_base` 模块根：所有 agent 共用的契约与底座类型（第 4 层）。
//!
//! 2026-11-01 从原 agent 实现模块拆出（方案 C04，该模块现名 `react_agent`）：
//! `BaseAgent` 根 trait、`AgentCard`、
//! 能力管理器、回调管理器、提示词构建、中断类型、通用 rail 契约与写回通道，以及
//! ReAct 家族共享的 `ReActConfig`（`react_agent_config.rs` → `react_config.rs`）。
//! 与具体实现（`react_agent` / `controller_agent` / `duplexagent`）无反向依赖；
//! 对外仍只经 `agents::*` 门面，本模块不对外。

pub mod ability;
pub mod ability_execution_error;
pub mod agent_callback_manager;
pub mod agent_card;
pub mod base_agent;
pub mod interrupt;
pub mod prompt_builder;
pub mod rail;
pub mod rail_writeback;
pub mod react_config;
