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

// —— 2026-10-11（C13 门面收窄）：组内平铺 ——
//
// `handoff` / `utils` 降 `pub(crate)`，其项平铺到本组（清单文档 §3.2 ⑨ 表：
// `multi_agent.teams.handoff.*` / `…teams.utils.*` 的消费符号）。
//
// **`hierarchical_msgbus` / `hierarchical_tools` 保留 `pub mod`**（两处对施工方案
// C13「组内子模块一律降 `pub(crate)`」的例外，理由是硬约束）：
// 两个包各自定义了**同名不同型**的 `HierarchicalTeamConfig` 与 `HierarchicalTeam`
// （`herarchical_{msgbus,tools}/hierarchical_{config,team}.rs` 各一份），平铺到组根
// 会撞名 ⇒ 只能二选一而不新造别名，故按 Python 的包形状保留这两个模块名。
pub(crate) mod handoff;
pub mod hierarchical_msgbus;
pub mod hierarchical_tools;
pub(crate) mod utils;

pub use handoff::{
    extract_handoff_signal, extract_handoff_signal_from_state, extract_interrupt_signal,
    extract_interrupt_signal_from_error, flush_team_session, interrupt_from_error, ContainerAgent,
    CoordinatorLookup, HandoffCompletion, HandoffConfig, HandoffOrchestrator, HandoffOutcome,
    HandoffRequest, HandoffRoute, HandoffSignal, HandoffTeam, HandoffTeamConfig, HandoffTool,
    TeamInterruptSignal, COORDINATOR_STATE_KEY, HANDOFF_HISTORY_KEY, HANDOFF_MESSAGE_KEY,
    HANDOFF_REASON_KEY, HANDOFF_TARGET_KEY,
};
pub use hierarchical_msgbus::{
    AgentRuntime, HierarchicalMsgbusTeam, HierarchicalTeamConfig, SupervisorAgent,
};
pub use hierarchical_tools::HierarchicalToolsTeam;
pub use utils::{
    make_team_session, with_standalone_invoke_context, with_standalone_stream_context,
};
