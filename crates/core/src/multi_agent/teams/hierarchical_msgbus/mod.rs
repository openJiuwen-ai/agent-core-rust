//! `hierarchical_msgbus` — 消息总线式分层团队（M20）。
//!
//! 移植 Python 包 `openjiuwen.core.multi_agent.teams.hierarchical_msgbus`
//! （`hierarchical_config.py` / `p2p_ability_manager.py` / `supervisor_agent.py` /
//! `hierarchical_team.py`，`__init__.py` 的 `__all__` 有 4 个名字）。形状：一个
//! **监督者** agent 带若干**子 agent 卡**，子 agent 卡对 LLM 表现为可调用的"工具"
//! （这就是 `HierarchicalToolsTeam` 之外的第二种分层团队）；被调用时不是本地跑，
//! 而是经消息总线 **P2P send** 派发给真的子 agent，谁收谁算。
//!
//! | Python | Rust | 状态 |
//! |---|---|---|
//! | `HierarchicalTeam` | [`HierarchicalMsgbusTeam`]（本体名 [`HierarchicalTeam`]） | M20 ✅ |
//! | `HierarchicalTeamConfig` | [`HierarchicalTeamConfig`] | M20 ✅ |
//! | `SupervisorAgent` | [`SupervisorAgent`] | M20 ✅ |
//! | `P2PAbilityManager` | [`P2PAbilityManager`] | M20 ✅ |
//!
//! **命名分歧**：Python 两个分层团队都叫 `HierarchicalTeam`（靠包名区分），Rust
//! 门面转出需要唯一名字，故按 Python 门面 `teams/__init__.py` 的别名取
//! [`HierarchicalMsgbusTeam`]；包内本体仍叫 [`HierarchicalTeam`]，与
//! [`hierarchical_tools`](super::hierarchical_tools) 同款处置。
//!
//! **两包同名不同物**：本包的 `HierarchicalTeamConfig` 有 `supervisor_agent` +
//! `timeout` 两个额外字段，与 M19 的 `hierarchical_tools::HierarchicalTeamConfig`
//! **不是**同一个类型，两处各自保留，由 [`teams`](super) 门面按别名转出。
//!
//! 层位：第 4 层（随 `multi_agent.teams`）；只用同层 [`CommunicableAgent`] 与
//! 低层（`single_agent` / `models` / `session` / `common`），**不**命名
//! `crate::runner` / `crate::duplexagent`（D9 的
//! `multi_agent → single_agent` 豁免除外）。
//!
//! [`CommunicableAgent`]: crate::multi_agent::team_runtime::CommunicableAgent

pub mod hierarchical_config;
pub mod hierarchical_team;
pub mod p2p_ability_manager;
pub mod supervisor_agent;

pub use hierarchical_config::{AgentRuntime, HierarchicalTeamConfig};
pub use hierarchical_team::HierarchicalTeam;
pub use p2p_ability_manager::P2PAbilityManager;
pub use supervisor_agent::SupervisorAgent;

/// Python 门面别名（`teams/__init__.py` 的 `HierarchicalTeam as
/// HierarchicalMsgbusTeam`）：Rust 里是本体 [`HierarchicalTeam`] 的同名类型别名。
pub type HierarchicalMsgbusTeam = HierarchicalTeam;
