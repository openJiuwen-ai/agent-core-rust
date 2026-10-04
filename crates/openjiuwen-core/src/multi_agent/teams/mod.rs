//! `multi_agent::teams` — 团队实现与 standalone 生命周期助手（M14）。
//!
//! 对应 Python 包 `openjiuwen.core.multi_agent.teams`（`teams/__init__.py`）。
//! 该包的 `__all__` 有 14 个名字，本模块按里程碑分批落地：
//!
//! | Python | Rust | 状态 |
//! |---|---|---|
//! | `make_team_session` | [`make_team_session`] | M14 ✅ |
//! | `standalone_invoke_context` | [`with_standalone_invoke_context`] | M14 ✅ |
//! | `standalone_stream_context` | [`with_standalone_stream_context`] | M14 ✅ |
//! | `HandoffTeam` | `handoff::HandoffTeam`（`multi_agent::teams::handoff`） | 待 M18 |
//! | `HandoffTeamConfig` | 同上 | M15 ✅ |
//! | `HandoffConfig` / `HandoffRoute` | `handoff::handoff_config` | M15 ✅ |
//! | `HandoffSignal` | `handoff::handoff_signal` | M15 ✅ |
//! | `HandoffOrchestrator` | `handoff::handoff_orchestrator` | 待 M17 |
//! | `TeamInterruptSignal` | `handoff::interrupt` | M15 ✅ |
//! | `HierarchicalToolsTeam`（Python 里是 `HierarchicalTeam` 的别名） | `hierarchical_tools::HierarchicalToolsTeam` | 待 M19 |
//! | `HierarchicalMsgbusTeam`（同上） | `hierarchical_msgbus::HierarchicalMsgbusTeam` | 待 M20 |
//! | `HierarchicalTeamConfig` | 两个 `hierarchical_*/hierarchical_config` 各一份 | 待 M19 / M20 |
//! | `SupervisorAgent` | `hierarchical_msgbus::SupervisorAgent` | 待 M20 |
//!
//! **命名分歧**：Python 两个分层团队在各自包里都叫 `HierarchicalTeam`，靠包名
//! 区分（`teams/__init__.py` 用 `as` 起别名）；Rust 没有"同名单类型分居两模块"
//! 的麻烦（路径本来就能区分），但门面转出时需要**唯一名字**，故按 Python 门面
//! 的别名直取：`HierarchicalToolsTeam` / `HierarchicalMsgbusTeam`。
//!
//! 层位：第 4 层（随 `multi_agent`）。

pub mod handoff;
pub mod utils;

pub use handoff::{
    HandoffConfig, HandoffRoute, HandoffSignal, HandoffTeamConfig, TeamInterruptSignal,
};
pub use utils::{
    make_team_session, with_standalone_invoke_context, with_standalone_stream_context,
};
