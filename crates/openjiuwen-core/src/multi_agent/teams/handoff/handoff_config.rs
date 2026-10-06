//! Handoff 编排配置（M15）。
//!
//! 移植 Python `openjiuwen.core.multi_agent.teams.handoff.handoff_config`
//! （`handoff_config.py`，65 行）：`HandoffRoute`（冻结的转向规则）、
//! `HandoffConfig`（编排参数）、`HandoffTeamConfig`（`TeamConfig` 的扩展）。
//!
//! | Python | Rust | 说明 |
//! |---|---|---|
//! | `HandoffRoute(source, target)` | [`HandoffRoute`] | 冻结 dataclass → 字段全 `pub` 的不可变结构体 |
//! | `HandoffConfig` | [`HandoffConfig`] | 见差异 1、5（`termination_condition` M17 补落） |
//! | `HandoffTeamConfig(TeamConfig)` | [`HandoffTeamConfig`] | 继承 → 组合（`base` + `handoff`），见差异 2 |
//!
//! # 与 Python 的差异
//!
//! 1. **`termination_condition` 收窄为统一 async 的可调用对象**（M17 补落）：
//!    Python 的类型是 `Optional[Callable[[HandoffOrchestrator], bool]]`，
//!    sync/async 双态靠运行期 `asyncio.iscoroutine` 判定；Rust 按方案 §7 项 8
//!    取"统一 async"的 [`TerminationCondition`]。与 §7 项 8 的一处修订：
//!    计划写的是 `Box<dyn Fn…>`，落地改用 **`Arc<dyn Fn…>`**——`HandoffConfig`
//!    需保持 `Clone`（`HandoffTeamConfig` 派生 `Clone` / Python dataclass 可复制），
//!    而 `Box<dyn Fn>` 不可克隆；`Arc` 顺带把 `PartialEq` 落成 `Arc::ptr_eq`
//!    （与 Python 对可调用对象按同一性比较同义）。3 条顺延用例
//!    （默认 `None` / 自定义 / `arbitrary_types_allowed`）随 M17 落地。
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
//! 5. **可调用对象不入线格式**：Python `HandoffTeamConfig` 是 pydantic 模型
//!    （`arbitrary_types_allowed=True`），可调用对象本身不可 JSON 化；Rust 侧
//!    `#[serde(skip)]`——序列化时不出现，反序列化回 `None`。
//!
//! 层位：第 4 层（随 `multi_agent.teams.handoff`）。

use std::fmt;
use std::future::Future;
use std::pin::Pin;
use std::sync::Arc;

use serde::{Deserialize, Serialize};
use serde_json::Value;

use crate::multi_agent::config::TeamConfig;
use crate::multi_agent::teams::handoff::handoff_orchestrator::HandoffOrchestrator;
use crate::single_agent::agent_card::AgentCard;

/// Python `HandoffConfig.max_handoffs` 的默认值（Python 在 `handoff_config` 与
/// `handoff_orchestrator` 两处各内联一个 `10`，Rust 收成一处常量）。
pub const DEFAULT_MAX_HANDOFFS: i64 = 10;

/// 提前终止判据：`(HandoffOrchestrator) -> bool` 的可调用对象（差异 1）。
///
/// 方案 §7 项 8 的"统一 async"形态——Python 侧 sync/async 双态由
/// `asyncio.iscoroutine` 运行期判定，Rust 无对应，统一包成 async；
/// 同步谓词走 [`HandoffConfig::with_sync_termination_condition`]。
pub type TerminationCondition =
    Arc<dyn Fn(&HandoffOrchestrator) -> Pin<Box<dyn Future<Output = bool> + Send>> + Send + Sync>;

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
#[derive(Clone, Serialize, Deserialize)]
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
    /// 提前终止判据，返回 `true` 时拒绝后续转手（Python
    /// `termination_condition`，默认 `None`）。可调用对象入不了线格式
    /// （差异 5），故 `#[serde(skip)]`。
    #[serde(skip)]
    pub termination_condition: Option<TerminationCondition>,
}

impl Default for HandoffConfig {
    fn default() -> Self {
        Self {
            start_agent: None,
            max_handoffs: DEFAULT_MAX_HANDOFFS,
            routes: Vec::new(),
            termination_condition: None,
        }
    }
}

/// 差异 1：`termination_condition` 是可调用对象，`dyn Fn` 无 `Debug`，手写
/// （只标注有无，不展开函数体）。
impl fmt::Debug for HandoffConfig {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("HandoffConfig")
            .field("start_agent", &self.start_agent)
            .field("max_handoffs", &self.max_handoffs)
            .field("routes", &self.routes)
            .field(
                "termination_condition",
                &self.termination_condition.as_ref().map(|_| "<callable>"),
            )
            .finish()
    }
}

/// 差异 1：可调用对象按**同一性**比较（`Arc::ptr_eq`），与 Python
/// `dataclass.__eq__` 对函数对象比 `==`（即 `is`）同义。
impl PartialEq for HandoffConfig {
    fn eq(&self, other: &Self) -> bool {
        self.start_agent == other.start_agent
            && self.max_handoffs == other.max_handoffs
            && self.routes == other.routes
            && match (&self.termination_condition, &other.termination_condition) {
                (None, None) => true,
                (Some(left), Some(right)) => Arc::ptr_eq(left, right),
                _ => false,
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

    /// 装一个统一 async 的终止判据（Python `termination_condition=cond`）。
    pub fn with_termination_condition(mut self, condition: TerminationCondition) -> Self {
        self.termination_condition = Some(condition);
        self
    }

    /// 装一个**同步**谓词：内部包成 async（方案 §7 项 8 推荐的形态，
    /// 对应用例里 `lambda c: True` 的普通函数写法）。
    pub fn with_sync_termination_condition<F>(self, condition: F) -> Self
    where
        F: Fn(&HandoffOrchestrator) -> bool + Send + Sync + 'static,
    {
        self.with_termination_condition(Arc::new(
            move |orchestrator: &HandoffOrchestrator| -> Pin<Box<dyn Future<Output = bool> + Send>> {
                let stop = condition(orchestrator);
                Box::pin(async move { stop })
            },
        ))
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

    // ---- 4. termination_condition（M17 补落：Python `TestHandoffConfig` 里
    // 顺延的 3 例 + 1 条 Rust 原生的同步包装器）----

    /// Python `test_default_termination_condition_is_none`.
    #[test]
    fn default_termination_condition_is_none() {
        assert!(HandoffConfig::new().termination_condition.is_none());
    }

    /// Python `test_custom_termination_condition`（Python 断言 `is cond`；
    /// Rust 用 `Arc::ptr_eq` 表达"同一个可调用对象"）。
    #[test]
    fn custom_termination_condition_is_stored() {
        let condition: TerminationCondition = Arc::new(|_orchestrator| Box::pin(async { true }));
        let cfg = HandoffConfig::new().with_termination_condition(condition.clone());
        let stored = cfg.termination_condition.as_ref().expect("condition");
        assert!(Arc::ptr_eq(stored, &condition));
    }

    /// Python `test_arbitrary_types_allowed_for_callable`：可调用对象能进
    /// `HandoffTeamConfig`（Rust 侧即类型成立），且**不入线格式**（差异 5）。
    #[test]
    fn callable_is_allowed_and_kept_out_of_the_wire_format() {
        let cfg = HandoffTeamConfig::with_handoff(
            HandoffConfig::new()
                .with_termination_condition(Arc::new(|_o| Box::pin(async { false }))),
        );
        assert!(cfg.handoff.termination_condition.is_some());

        let wire = serde_json::to_value(&cfg).expect("serialize");
        assert!(wire["handoff"].get("termination_condition").is_none());
        let back: HandoffTeamConfig = serde_json::from_value(wire).expect("deserialize");
        assert!(back.handoff.termination_condition.is_none());
    }

    /// Rust 原生：同步谓词包装器（差异 1 的 `with_sync_termination_condition`）
    /// 装出来的就是统一 async 的判据——功能断言在
    /// `handoff_orchestrator` 的同步终止用例里。
    #[test]
    fn sync_predicate_wrapper_stores_an_async_condition() {
        let cfg = HandoffConfig::new().with_sync_termination_condition(|_o| true);
        assert!(cfg.termination_condition.is_some());
    }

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
