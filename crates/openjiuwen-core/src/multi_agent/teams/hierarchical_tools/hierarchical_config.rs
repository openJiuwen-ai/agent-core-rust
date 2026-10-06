//! `HierarchicalTeamConfig` — agents-as-tools 分层团队的配置（M19）。
//!
//! 移植 Python `openjiuwen.core.multi_agent.teams.hierarchical_tools.hierarchical_config`
//! （`hierarchical_config.py`，20 行）：`TeamConfig` 的子类，只多一个**必填**的
//! `root_agent`（入口 agent 的卡）。
//!
//! | Python | Rust | 说明 |
//! |---|---|---|
//! | `HierarchicalTeamConfig(TeamConfig)` | [`HierarchicalTeamConfig`] | 继承 → 组合（`base` + `root_agent`），见差异 1 |
//! | `root_agent: AgentCard = Field(...)` | `root_agent: AgentCard` | 必填由构造器表达，见差异 2 |
//!
//! # 与 Python 的差异
//!
//! 1. **继承 → 组合**：与 M15 的 `HandoffTeamConfig` 同一处置——Python 是
//!    pydantic 子类（线格式是**扁平**的一份团队配置），Rust 用
//!    `#[serde(flatten)] base: TeamConfig` 保持同样的扁平线格式，
//!    `extra="allow"` 的未知键仍归 `base.extra`。
//! 2. **"必填"从运行期校验变成构造期事实**：Python 靠 pydantic 的 `Field(...)`
//!    在实例化时抛 `ValidationError`；Rust 的字段不是 `Option`、也没有
//!    `Default`，少给一个 `root_agent` 就**编译不过**。故对应用例
//!    `test_requires_root_agent` 记为**不移植**（类型事实），
//!    `test_custom_max_agents` 之类的 kwargs 写法改成
//!    `HierarchicalTeamConfig::with_base`。
//!
//! 层位：第 4 层（随 `multi_agent.teams.hierarchical_tools`）。

use serde::{Deserialize, Serialize};
use serde_json::Value;

use crate::multi_agent::config::TeamConfig;
use crate::single_agent::agent_card::AgentCard;

/// `HierarchicalTeam` 的完整配置（Python `HierarchicalTeamConfig`）。
///
/// Python 侧是 `TeamConfig` 的子类（`model_config = {"extra": "allow"}`），
/// Rust 侧是"团队配置 + 入口卡"的组合体；`#[serde(flatten)]` 让线格式与 Python
/// 同为扁平的一份（未知键落 `base.extra`）。
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct HierarchicalTeamConfig {
    /// `TeamConfig` 的四个字段（`max_agents` / `max_concurrent_messages` /
    /// `message_timeout` / `extra`）。
    #[serde(flatten)]
    pub base: TeamConfig,
    /// 顶层入口 agent 的卡（Python `root_agent`，必填）。
    pub root_agent: AgentCard,
}

impl HierarchicalTeamConfig {
    /// 只给入口卡：团队配置取缺省（Python `HierarchicalTeamConfig(root_agent=…)`）。
    pub fn new(root_agent: AgentCard) -> Self {
        Self {
            base: TeamConfig::new(),
            root_agent,
        }
    }

    /// 入口卡 + 自定义团队配置（Python 同时给 `root_agent` 与 `max_agents` 等
    /// kwargs 的写法）。
    pub fn with_base(root_agent: AgentCard, base: TeamConfig) -> Self {
        Self { base, root_agent }
    }

    /// Python `extra="allow"` 下的任意附加键（`cfg.custom_extra`）。
    pub fn extra(&self, key: &str) -> Option<&Value> {
        self.base.extra.get(key)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn agent_card(aid: &str) -> AgentCard {
        AgentCard::new(aid, aid, &format!("agent {aid}"))
    }

    // ---- 1. root_agent（Python `TestHierarchicalTeamConfig` 1–4）----

    /// Python `test_requires_root_agent`：**不移植**（差异 2）——Python 侧少给
    /// `root_agent` 会抛 `ValidationError`，Rust 侧 `HierarchicalTeamConfig`
    /// 没有 `Default` 且字段非 `Option`，少给一个编译不过，"缺字段"不是运行期
    /// 状态。故本文件不写该断言，改由"构造器必须收卡"这一签名事实见证。

    /// Python `test_stores_root_agent_card`.
    #[test]
    fn the_root_agent_card_is_stored() {
        let cfg = HierarchicalTeamConfig::new(agent_card("my_root"));
        assert_eq!(cfg.root_agent.id(), "my_root");
    }

    /// Python `test_root_agent_name_preserved`.
    #[test]
    fn the_root_agent_name_is_preserved() {
        let cfg = HierarchicalTeamConfig::new(agent_card("named_root"));
        assert_eq!(cfg.root_agent.name(), "named_root");
    }

    /// Python `test_root_agent_description_preserved`.
    #[test]
    fn the_root_agent_description_is_preserved() {
        let card = AgentCard::new("root", "root", "root agent desc");
        let cfg = HierarchicalTeamConfig::new(card);
        assert_eq!(cfg.root_agent.description(), "root agent desc");
    }

    // ---- 2. TeamConfig 一侧（Python 5–10）----

    /// Python `test_inherits_team_config`：Rust 侧"继承"表现为 `base` 字段。
    #[test]
    fn team_config_fields_are_carried() {
        let cfg = HierarchicalTeamConfig::new(agent_card("r"));
        assert_eq!(cfg.base.max_agents, 10);
    }

    /// Python `test_team_config_defaults_preserved`.
    #[test]
    fn team_config_defaults_are_preserved() {
        let cfg = HierarchicalTeamConfig::new(agent_card("r"));
        assert_eq!(cfg.base.max_agents, 10);
        assert_eq!(cfg.base.max_concurrent_messages, 100);
        assert_eq!(cfg.base.message_timeout, 30.0);
    }

    /// Python `test_configure_max_agents_chaining`：改写——Rust 的链式返回是
    /// 新的 `TeamConfig`（builder），故断言链式结果上的字段而不是"返回 self"。
    #[test]
    fn configure_max_agents_chains() {
        let cfg = HierarchicalTeamConfig::new(agent_card("r"));
        let base = cfg.base.configure_max_agents(5);
        assert_eq!(base.max_agents, 5);
    }

    /// Python `test_configure_timeout_chaining`.
    #[test]
    fn configure_timeout_chains() {
        let cfg = HierarchicalTeamConfig::new(agent_card("r"));
        let base = cfg.base.configure_timeout(60.0);
        assert_eq!(base.message_timeout, 60.0);
    }

    /// Python `test_configure_concurrency_chaining`.
    #[test]
    fn configure_concurrency_chains() {
        let cfg = HierarchicalTeamConfig::new(agent_card("r"));
        let base = cfg.base.configure_concurrency(50);
        assert_eq!(base.max_concurrent_messages, 50);
    }

    /// Python `test_custom_max_agents`（Python 是 `HierarchicalTeamConfig(
    /// root_agent=…, max_agents=3)` 的关键字写法，Rust 走 [`with_base`]）。
    #[test]
    fn a_custom_max_agents_is_stored() {
        let cfg = HierarchicalTeamConfig::with_base(
            agent_card("r"),
            TeamConfig::new().configure_max_agents(3),
        );
        assert_eq!(cfg.base.max_agents, 3);
    }

    // ---- 3. Rust 原生：差异 1 的线格式见证 ----

    /// `HierarchicalTeamConfig` 序列化后与 `TeamConfig` **同层扁平**
    /// （`root_agent` 与 `max_agents` 平铺），未知键仍往返（差异 1）。
    #[test]
    fn wire_format_is_flat_like_python() {
        let cfg: HierarchicalTeamConfig = serde_json::from_value(json!({
            "max_agents": 3,
            "custom_knob": "on",
            "root_agent": { "id": "root-1", "name": "Root", "description": "entry" }
        }))
        .expect("deserialize");
        assert_eq!(cfg.base.max_agents, 3);
        assert_eq!(cfg.extra("custom_knob"), Some(&json!("on")));
        assert_eq!(cfg.root_agent.id(), "root-1");

        let back = serde_json::to_value(&cfg).expect("serialize");
        assert_eq!(back["max_agents"], 3);
        assert_eq!(back["custom_knob"], "on");
        assert_eq!(back["root_agent"]["name"], "Root");
    }
}
