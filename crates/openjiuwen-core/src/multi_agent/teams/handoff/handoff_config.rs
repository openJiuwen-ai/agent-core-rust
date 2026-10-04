//! Handoff 编排配置（M15）。
//!
//! 移植 Python `openjiuwen.core.multi_agent.teams.handoff.handoff_config`
//! （`handoff_config.py`，65 行）：`HandoffRoute`（冻结的转向规则）、
//! `HandoffConfig`（编排参数）、`HandoffTeamConfig`（`TeamConfig` 的扩展）。
//!
//! | Python | Rust | 说明 |
//! |---|---|---|
//! | `HandoffRoute(source, target)` | [`HandoffRoute`] | 冻结 dataclass → 字段全 `pub` 的不可变结构体 |
//! | `HandoffConfig` | [`HandoffConfig`] | 见差异 1（`termination_condition` 顺延 M17） |
//! | `HandoffTeamConfig(TeamConfig)` | [`HandoffTeamConfig`] | 继承 → 组合（`base` + `handoff`），见差异 2 |
//!
//! # 与 Python 的差异
//!
//! 1. **`termination_condition` 字段顺延 M17**：Python 的类型是
//!    `Optional[Callable[[HandoffOrchestrator], bool]]`，而 `HandoffOrchestrator`
//!    是 M17 的产物；Rust 没有"开放递归类型"可写，故本文件先落其余三个字段，
//!    M17 落地编排器时补 `termination_condition`（方案 §7 项 8 已定形：
//!    统一 async 的 `Box<dyn Fn(&HandoffOrchestrator) -> Pin<Box<dyn Future<…>>>>`）。
//!    对应用例 3 条（默认 `None` / 自定义 / 可调用对象透传）一并顺延 M17。
//! 2. **继承 → 组合**：Python `HandoffTeamConfig(TeamConfig)` 是 pydantic 子类，
//!    线格式是**扁平**的一份团队配置；Rust 用
//!    `#[serde(flatten)] base: TeamConfig` 保持同样的扁平线格式，
//!    `extra="allow"` 的未知键仍归 `base.extra`。
//! 3. **冻结 → 不可变**：Python `@dataclass(frozen=True)` 靠运行时抛异常挡写；
//!    Rust 结构体字段虽 `pub`，但 `HandoffRoute` 只派生 `Clone`（不派生
//!    `Default`/`Deref`），改名要走重新构造——"不可变"在 Rust 是编译期事实，
//!    故两条 `frozen_prevents_*_mutation` 用例**不移植**。
//! 4. **`configure_*` 链式**：Python 的 `cfg.configure_max_agents(5)` 返回 `self`
//!    并可继续链式；Rust 用 M07 既定的 builder 形态
//!    （`base.configure_max_agents(5)` 返回 `Self`），用例里 `result is cfg`
//!    一条改写为"链式返回值即改后的配置"。
//!
//! 层位：第 4 层（随 `multi_agent.teams.handoff`）。

use serde::{Deserialize, Serialize};
use serde_json::Value;

use crate::multi_agent::config::TeamConfig;
use crate::single_agent::agent_card::AgentCard;

/// Python `HandoffConfig.max_handoffs` 的默认值。
const DEFAULT_MAX_HANDOFFS: i64 = 10;

fn default_max_handoffs() -> i64 {
    DEFAULT_MAX_HANDOFFS
}

/// 转向规则：`source` 可以把手交给 `target`（Python `HandoffRoute`）。
#[derive(Debug, Clone, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct HandoffRoute {
    /// 源 agent 的 id。
    pub source: String,
    /// 目标 agent 的 id。
    pub target: String,
}

impl HandoffRoute {
    pub fn new(source: impl Into<String>, target: impl Into<String>) -> Self {
        Self {
            source: source.into(),
            target: target.into(),
        }
    }
}

/// `HandoffTeam` 的编排参数（Python `HandoffConfig`）。
///
/// `routes` 为空时任意 agent 可以把手交给任意其它 agent（全网状）；它同时决定
/// 注入了哪些 `HandoffTool`。
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct HandoffConfig {
    /// 第一个上场的 agent；缺省时取 `add_agent()` 加进来的第一个
    /// （Python `start_agent`，默认 `None`）。
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub start_agent: Option<AgentCard>,
    /// 首次跳转之后允许的最大转手次数（Python 默认 10）。
    #[serde(default = "default_max_handoffs")]
    pub max_handoffs: i64,
    /// 显式路由规则；空 = 全网状。
    #[serde(default)]
    pub routes: Vec<HandoffRoute>,
}

impl Default for HandoffConfig {
    fn default() -> Self {
        Self {
            start_agent: None,
            max_handoffs: DEFAULT_MAX_HANDOFFS,
            routes: Vec::new(),
        }
    }
}

impl HandoffConfig {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn with_start_agent(mut self, card: AgentCard) -> Self {
        self.start_agent = Some(card);
        self
    }

    pub fn with_max_handoffs(mut self, max_handoffs: i64) -> Self {
        self.max_handoffs = max_handoffs;
        self
    }

    pub fn with_routes(mut self, routes: Vec<HandoffRoute>) -> Self {
        self.routes = routes;
        self
    }
}

/// `HandoffTeam` 的完整配置（Python `HandoffTeamConfig`）。
///
/// Python 侧是 `TeamConfig` 的子类（`model_config = {"extra": "allow"}`），
/// Rust 侧是"团队配置 + 编排配置"的组合体；`#[serde(flatten)]` 让线格式与
/// Python 同为扁平的一份（未知键落 `base.extra`）。
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, Default)]
pub struct HandoffTeamConfig {
    /// `TeamConfig` 的四个字段（`max_agents` / `max_concurrent_messages` /
    /// `message_timeout` / `extra`）。
    #[serde(flatten)]
    pub base: TeamConfig,
    /// 编排配置（Python `handoff`，默认 `HandoffConfig()`）。
    #[serde(default)]
    pub handoff: HandoffConfig,
}

impl HandoffTeamConfig {
    pub fn new() -> Self {
        Self::default()
    }

    /// 带编排配置构造（Python `HandoffTeamConfig(handoff=hc)`）。
    pub fn with_handoff(handoff: HandoffConfig) -> Self {
        Self {
            base: TeamConfig::new(),
            handoff,
        }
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

    // ---- 1. HandoffRoute（Python `TestHandoffRoute`）----

    /// Python `test_source_and_target_stored`.
    #[test]
    fn route_stores_source_and_target() {
        let route = HandoffRoute::new("a", "b");
        assert_eq!(route.source, "a");
        assert_eq!(route.target, "b");
    }

    /// Python `test_equality_based_on_values`.
    #[test]
    fn routes_with_equal_values_are_equal() {
        assert_eq!(HandoffRoute::new("a", "b"), HandoffRoute::new("a", "b"));
    }

    /// Python `test_inequality_different_source`.
    #[test]
    fn routes_differing_in_source_are_not_equal() {
        assert_ne!(HandoffRoute::new("a", "b"), HandoffRoute::new("x", "b"));
    }

    /// Python `test_inequality_different_target`.
    #[test]
    fn routes_differing_in_target_are_not_equal() {
        assert_ne!(HandoffRoute::new("a", "b"), HandoffRoute::new("a", "z"));
    }

    /// Python `test_hashable_usable_in_set`：`Hash` 派生即 Rust 侧的"可进集合"。
    #[test]
    fn routes_are_hashable() {
        use std::collections::HashSet;
        let route = HandoffRoute::new("a", "b");
        let mut set = HashSet::new();
        set.insert(route.clone());
        assert!(set.contains(&route));
    }

    // Python `test_frozen_prevents_source_mutation` /
    // `test_frozen_prevents_target_mutation`：Rust 无字段级可变性开关，
    // 记**不移植**（见模块文档差异 3）。

    // ---- 2. HandoffConfig（Python `TestHandoffConfig`）----

    /// Python `test_default_max_handoffs`.
    #[test]
    fn default_max_handoffs_is_ten() {
        assert_eq!(HandoffConfig::new().max_handoffs, 10);
    }

    /// Python `test_default_routes_empty_list`.
    #[test]
    fn default_routes_is_empty() {
        assert!(HandoffConfig::new().routes.is_empty());
    }

    /// Python `test_default_start_agent_is_none`.
    #[test]
    fn default_start_agent_is_none() {
        assert!(HandoffConfig::new().start_agent.is_none());
    }

    /// Python `test_custom_max_handoffs`.
    #[test]
    fn custom_max_handoffs_is_stored() {
        assert_eq!(HandoffConfig::new().with_max_handoffs(5).max_handoffs, 5);
    }

    /// Python `test_custom_start_agent`（Python 断言 `is` 同一对象；Rust
    /// 按值断言，`AgentCard` 是值类型）。
    #[test]
    fn custom_start_agent_is_stored() {
        let cfg = HandoffConfig::new().with_start_agent(agent_card("start"));
        assert_eq!(cfg.start_agent.as_ref().map(AgentCard::id), Some("start"));
    }

    /// Python `test_custom_routes`（Python 断言列表相等）。
    #[test]
    fn custom_routes_are_stored() {
        let routes = vec![HandoffRoute::new("a", "b"), HandoffRoute::new("b", "c")];
        let cfg = HandoffConfig::new().with_routes(routes.clone());
        assert_eq!(cfg.routes, routes);
    }

    /// Python `test_max_handoffs_zero_allowed`.
    #[test]
    fn max_handoffs_zero_is_allowed() {
        assert_eq!(HandoffConfig::new().with_max_handoffs(0).max_handoffs, 0);
    }

    /// Python `test_routes_list_is_independent_per_instance`.
    #[test]
    fn routes_are_independent_per_instance() {
        let mut cfg1 = HandoffConfig::new();
        let cfg2 = HandoffConfig::new();
        cfg1.routes.push(HandoffRoute::new("a", "b"));
        assert!(cfg2.routes.is_empty());
    }

    /// Python `test_start_agent_id_accessible`.
    #[test]
    fn start_agent_id_is_accessible() {
        let cfg = HandoffConfig::new().with_start_agent(agent_card("entry"));
        assert_eq!(cfg.start_agent.as_ref().map(AgentCard::id), Some("entry"));
    }

    // Python `test_default_termination_condition_is_none` /
    // `test_custom_termination_condition`：字段随 M17 落地，3 条**顺延 M17**
    // （见模块文档差异 1）。

    // ---- 3. HandoffTeamConfig（Python `TestHandoffTeamConfig`）----

    /// Python `test_inherits_team_config`：Rust 侧"继承"表现为 `base` 字段。
    #[test]
    fn team_config_fields_are_carried() {
        let cfg = HandoffTeamConfig::new();
        assert_eq!(cfg.base.max_agents, 10);
    }

    /// Python `test_default_handoff_is_handoff_config_instance`.
    #[test]
    fn default_handoff_is_the_default_config() {
        assert_eq!(HandoffTeamConfig::new().handoff, HandoffConfig::new());
    }

    /// Python `test_default_handoff_max_handoffs`.
    #[test]
    fn default_handoff_max_handoffs_is_ten() {
        assert_eq!(HandoffTeamConfig::new().handoff.max_handoffs, 10);
    }

    /// Python `test_custom_handoff_config`.
    #[test]
    fn custom_handoff_config_is_stored() {
        let cfg = HandoffTeamConfig::with_handoff(HandoffConfig::new().with_max_handoffs(3));
        assert_eq!(cfg.handoff.max_handoffs, 3);
    }

    /// Python `test_team_config_defaults_preserved`.
    #[test]
    fn team_config_defaults_are_preserved() {
        let cfg = HandoffTeamConfig::new();
        assert_eq!(cfg.base.max_agents, 10);
        assert_eq!(cfg.base.max_concurrent_messages, 100);
        assert_eq!(cfg.base.message_timeout, 30.0);
    }

    /// Python `test_configure_max_agents_chaining`：改写——Rust 的链式返回是
    /// 新的 `TeamConfig`（builder），故断言链式结果上的字段而不是"返回 self"。
    #[test]
    fn configure_max_agents_chains() {
        let cfg = HandoffTeamConfig::new();
        let base = cfg.base.configure_max_agents(5);
        assert_eq!(base.max_agents, 5);
    }

    /// Python `test_configure_timeout_chaining`.
    #[test]
    fn configure_timeout_chains() {
        let cfg = HandoffTeamConfig::new();
        let base = cfg.base.configure_timeout(60.0);
        assert_eq!(base.message_timeout, 60.0);
    }

    /// Python `test_configure_concurrency_chaining`.
    #[test]
    fn configure_concurrency_chains() {
        let cfg = HandoffTeamConfig::new();
        let base = cfg.base.configure_concurrency(50);
        assert_eq!(base.max_concurrent_messages, 50);
    }

    /// Python `test_handoff_config_with_routes`.
    #[test]
    fn handoff_config_with_routes_is_stored() {
        let cfg = HandoffTeamConfig::with_handoff(
            HandoffConfig::new().with_routes(vec![HandoffRoute::new("a", "b")]),
        );
        assert_eq!(cfg.handoff.routes.len(), 1);
        assert_eq!(cfg.handoff.routes[0].source, "a");
    }

    /// Python `test_extra_fields_allowed`：Python 取 `cfg.custom_extra`，
    /// Rust 落 `base.extra`（`extra()` 访问器）。
    #[test]
    fn extra_fields_are_allowed() {
        let cfg: HandoffTeamConfig =
            serde_json::from_value(json!({ "custom_extra": "value" })).expect("deserialize");
        assert_eq!(cfg.extra("custom_extra"), Some(&json!("value")));
    }

    /// 差异 2 的线格式见证：`HandoffTeamConfig` 序列化后与 `TeamConfig`
    /// **同层扁平**（`handoff` 与 `max_agents` 平铺），未知键仍往返。
    #[test]
    fn wire_format_is_flat_like_python() {
        let cfg: HandoffTeamConfig = serde_json::from_value(json!({
            "max_agents": 3,
            "custom_knob": "on",
            "handoff": { "max_handoffs": 2 }
        }))
        .expect("deserialize");
        assert_eq!(cfg.base.max_agents, 3);
        assert_eq!(cfg.extra("custom_knob"), Some(&json!("on")));
        assert_eq!(cfg.handoff.max_handoffs, 2);

        let back = serde_json::to_value(&cfg).expect("serialize");
        assert_eq!(back["max_agents"], 3);
        assert_eq!(back["custom_knob"], "on");
        assert_eq!(back["handoff"]["max_handoffs"], 2);
    }
}
