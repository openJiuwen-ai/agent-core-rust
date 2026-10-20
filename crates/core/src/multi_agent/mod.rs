//! `multi_agent` — agent teams (card + config pattern).
//!
//! Port of Python `openjiuwen.core.multi_agent`. The module facade below is the
//! counterpart of the Python package's `__all__`
//! (`multi_agent/__init__.py:36-43`), which lists six names:
//!
//! | Python | Rust | 状态 |
//! |---|---|---|
//! | `TeamCard` | [`TeamCard`] | M07 ✅ |
//! | `EventDrivenTeamCard` | [`EventDrivenTeamCard`] | M07 ✅ |
//! | `TeamConfig` | [`TeamConfig`] | M07 ✅ |
//! | `BaseTeam` | [`BaseTeam`] / [`TeamCore`]（trait + 状态结构，见 [`team`]） | M13 ✅ |
//! | `Session` | `TeamSession`（M06 已在 `session::` 落地，此处转出） | 待 |
//! | `create_agent_team_session` | 同左 | 待 |
//!
//! 命名分歧：Python 的团队会话类**就叫** `Session`（定义在
//! `session/agent_team.py`，再由 `multi_agent/__init__.py` 转出）。Rust 侧
//! `Session` 这个名字已归 agent 会话（`session::Session`），故团队会话命名为
//! `session::TeamSession`（方案 §8.1 的拍板）。`multi_agent` 门面转出
//! `TeamSession` 本体，不另起 `Session` 别名——同名双类型会给消费方埋坑。
//!
//! 层位：第 4 层（`duplexagent` / `single_agent` / `multi_agent` 同带）。带内
//! 允许 `multi_agent → single_agent`（D9 豁免），禁止横向连 `duplexagent`、
//! 禁止回指 `runner`；另两个方向由 `tests/arch_multi_agent_layers.rs` 把守。

// —— 2026-10-11（C13 门面收窄）：`config` / `schema` / `team` 三子模块转
//    `pub(crate)`；`team_runtime` / `teams` **保留分组**（组内平铺，见各自
//    mod.rs）。crate 内深路径（`crate::multi_agent::schema::…` 等）不变。 ——
pub(crate) mod config;
pub mod execution;
pub(crate) mod schema;
pub(crate) mod team;
pub mod team_runtime;
pub mod teams;

pub use config::TeamConfig;
pub use schema::{EventDrivenTeamCard, TeamCard};
pub use team::{AgentRef, BaseTeam, TeamCore, TeamFactory};

// 团队实现包（Python `multi_agent/teams/__init__.py` 的 `__all__`，按里程碑
// 分批落地，见 [`teams`] 的表）；M14 先落 standalone 生命周期三助手。
pub use teams::{
    make_team_session, with_standalone_invoke_context, with_standalone_stream_context,
};

// 团队会话门面（M06 的 `session::agent_team`）；随 M13 的 `BaseTeam` 一并补齐
// Python `__all__` 的其余两项。
pub use crate::session::{create_agent_team_session, TeamSession};
