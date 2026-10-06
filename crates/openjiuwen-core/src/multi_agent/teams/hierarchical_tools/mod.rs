//! `multi_agent::teams::hierarchical_tools` — agents-as-tools 分层团队（M19）。
//!
//! 对应 Python 包 `openjiuwen.core.multi_agent.teams.hierarchical_tools`
//! （`hierarchical_tools/__init__.py`，`__all__` 两个名字）。
//!
//! | Python | Rust | 状态 |
//! |---|---|---|
//! | `HierarchicalTeamConfig` | [`HierarchicalTeamConfig`] | M19 ✅ |
//! | `HierarchicalTeam` | [`HierarchicalTeam`] | M19 ✅ |
//!
//! **命名分歧**：Python 两个分层团队在各自包里都叫 `HierarchicalTeam`，靠包名
//! 区分（`teams/__init__.py` 用 `as HierarchicalToolsTeam` 起别名）；Rust 的
//! 门面转出需要唯一名字，故按 Python 父门面的别名直取：本模块另给一个
//! [`HierarchicalToolsTeam`] 类型别名，供 `multi_agent::teams` 转出（见该模块的
//! 模块文档）。
//!
//! 层位：第 4 层（随 `multi_agent.teams`）。

pub mod hierarchical_config;
pub mod hierarchical_team;

pub use hierarchical_config::HierarchicalTeamConfig;
pub use hierarchical_team::HierarchicalTeam;

/// Python 门面里的别名（`teams/__init__.py` 的 `HierarchicalToolsTeam`）。
pub type HierarchicalToolsTeam = HierarchicalTeam;
