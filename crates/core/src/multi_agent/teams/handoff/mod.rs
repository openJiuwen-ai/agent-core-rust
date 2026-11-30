//! `multi_agent::teams::handoff` — 事件驱动的顺序转手团队（M15 起分批落地）。
//!
//! 对应 Python 包 `openjiuwen.core.multi_agent.teams.handoff`
//! （`handoff/__init__.py`，`__all__` 11 个名字）。本模块按里程碑分批：
//!
//! | Python | Rust | 状态 |
//! |---|---|---|
//! | `HandoffConfig` | [`handoff_config::HandoffConfig`] | M15 ✅ |
//! | `HandoffTeamConfig` | [`handoff_config::HandoffTeamConfig`] | M15 ✅ |
//! | `HandoffRoute` | [`handoff_config::HandoffRoute`] | M15 ✅ |
//! | `HandoffSignal` | [`handoff_signal::HandoffSignal`] | M15 ✅ |
//! | `extract_handoff_signal` | [`handoff_signal::extract_handoff_signal`] | M15 ✅ |
//! | `HANDOFF_TARGET_KEY` / `_MESSAGE_` / `_REASON_` | [`handoff_signal`] 三个同名常量 | M15 ✅ |
//! | `TeamInterruptSignal` | [`interrupt::TeamInterruptSignal`] | M15 ✅ |
//! | `HandoffOrchestrator` | [`handoff_orchestrator::HandoffOrchestrator`] | M17 ✅ |
//! | `HandoffTeam` | [`handoff_team::HandoffTeam`] | M18 ✅ |
//!
//! 上表 11 名**全部转出**（`HandoffTeam` 于 M18 落地）。
//! 另有 5 个子模块内条目一并平铺，属 **Rust 侧顺手的便利**（Python 里它们不在
//! `handoff/__init__.py`，消费方从子模块直接 import）：`HandoffRequest`、
//! `extract_interrupt_signal`、`flush_team_session`（M18 的 `HandoffTeam` 要用）、
//! [`HandoffTool`]（M16；Python 侧由 `handoff_team.py` 直接 import 子模块）、
//! [`ContainerAgent`]（M18；Python 侧同样只从子模块 import，但它是 HandoffTeam
//! 的对外可观测件，故一并平铺）。
//!
//! Python 的 `handoff_config` 里还有 `termination_condition` 字段，它的类型引用了
//! `HandoffOrchestrator`；M17 已连同 [`handoff_orchestrator::TerminationCondition`]
//! 一起补落（见 [`handoff_config::HandoffConfig`] 的模块文档差异 1）。
//!
//! 层位：第 4 层（随 `multi_agent.teams`）。

pub mod container_agent;
pub mod handoff_config;
pub mod handoff_orchestrator;
pub mod handoff_request;
pub mod handoff_signal;
pub mod handoff_team;
pub mod handoff_tool;
pub mod interrupt;

pub use container_agent::{ContainerAgent, CoordinatorLookup};
pub use handoff_config::{HandoffConfig, HandoffRoute, HandoffTeamConfig};
pub use handoff_orchestrator::{
    HandoffCompletion, HandoffOrchestrator, HandoffOutcome, COORDINATOR_STATE_KEY,
    HANDOFF_HISTORY_KEY,
};
pub use handoff_request::HandoffRequest;
pub use handoff_signal::{
    extract_handoff_signal, extract_handoff_signal_from_state, HandoffSignal, HANDOFF_MESSAGE_KEY,
    HANDOFF_REASON_KEY, HANDOFF_TARGET_KEY,
};
pub use handoff_team::HandoffTeam;
pub use handoff_tool::HandoffTool;
pub use interrupt::{
    extract_interrupt_signal, extract_interrupt_signal_from_error, flush_team_session,
    interrupt_from_error, TeamInterruptSignal,
};
