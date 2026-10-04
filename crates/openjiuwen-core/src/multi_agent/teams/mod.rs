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
//! | `HandoffTeam` | [`handoff::HandoffTeam`] | M18 ✅ |
//! | `HandoffTeamConfig` | [`HandoffTeamConfig`] | M15 ✅ |
//! | `HandoffConfig` / `HandoffRoute` | `handoff::handoff_config` | M15 ✅ |
//! | `HandoffSignal` | [`HandoffSignal`] | M15 ✅ |
//! | `HandoffOrchestrator` | `handoff::handoff_orchestrator` | M17 ✅ |
//! | `TeamInterruptSignal` | [`TeamInterruptSignal`] | M15 ✅ |
//! | `HierarchicalToolsTeam`（Python 里是 `HierarchicalTeam` 的别名） | [`HierarchicalToolsTeam`] | M19 ✅ |
//! | `HierarchicalMsgbusTeam`（同上） | [`HierarchicalMsgbusTeam`] | M20 ✅ |
//! | `HierarchicalTeamConfig` | [`HierarchicalTeamConfig`]（msgbus 版） | M20 ✅ |
//! | `SupervisorAgent` | [`SupervisorAgent`] | M20 ✅ |
//!
//! `HierarchicalTeamConfig` 是**同名不同物**：Python 门面 `teams/__init__.py` 的
//! 这个名字取自 `hierarchical_msgbus`（`hierarchical_tools` 那份只在包内可见），
//! Rust 照此办理——门面转出 msgbus 版，`hierarchical_tools` 那份仍从
//! [`hierarchical_tools::HierarchicalTeamConfig`] 走。
//!
//! **命名分歧**：Python 两个分层团队在各自包里都叫 `HierarchicalTeam`，靠包名
//! 区分（`teams/__init__.py` 用 `as` 起别名）；Rust 没有"同名单类型分居两模块"
//! 的麻烦（路径本来就能区分），但门面转出时需要**唯一名字**，故按 Python 门面
//! 的别名直取：`HierarchicalToolsTeam` / `HierarchicalMsgbusTeam`。
//!
//! 层位：第 4 层（随 `multi_agent`）。

pub mod handoff;
pub mod hierarchical_msgbus;
pub mod hierarchical_tools;
pub mod utils;

pub use handoff::{
    HandoffConfig, HandoffRoute, HandoffSignal, HandoffTeamConfig, TeamInterruptSignal,
};
pub use hierarchical_msgbus::{HierarchicalMsgbusTeam, HierarchicalTeamConfig, SupervisorAgent};
pub use hierarchical_tools::HierarchicalToolsTeam;
pub use utils::{
    make_team_session, with_standalone_invoke_context, with_standalone_stream_context,
};
