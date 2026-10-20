//! `HierarchicalTeamConfig` — 消息总线式分层团队的配置（M20）。
//!
//! 移植 Python `openjiuwen.core.multi_agent.teams.hierarchical_msgbus.hierarchical_config`
//! （`hierarchical_config.py`，20 行）：`TeamConfig` 的子类，多两个字段——
//! **必填**的 `supervisor_agent`（监督者卡）与 `timeout`（P2P 通信超时，
//! 缺省 1800 秒）。
//!
//! | Python | Rust | 说明 |
//! |---|---|---|
//! | `HierarchicalTeamConfig(TeamConfig)` | [`HierarchicalTeamConfig`] | 继承 → 组合（`base` + 两字段），见差异 1 |
//! | `supervisor_agent: AgentCard = Field(...)` | `supervisor_agent: AgentCard` | 必填由构造器表达，见差异 2 |
//! | `timeout: Optional[float] = 1800.0` | `timeout: Option<f64>` | 缺省即 `Some(1800.0)`，见差异 3 |
//!
//! # 与 Python 的差异
//!
//! 1. **继承 → 组合**：与 M19 的 `HierarchicalTeamConfig` 同一处置——Python 是
//!    pydantic 子类（线格式是**扁平**的一份团队配置），Rust 用
//!    `#[serde(flatten)] base: TeamConfig` 保持同样的扁平线格式，
//!    `extra="allow"` 的未知键仍归 `base.extra`。
//! 2. **"必填"从运行期校验变成构造期事实**：Python 靠 pydantic 的 `Field(...)`
//!    在实例化时抛 `ValidationError`；Rust 的字段不是 `Option`、也没有
//!    `Default`，少给一个 `supervisor_agent` 就**编译不过**。故对应用例
//!    `test_requires_supervisor_agent` 记为**不移植**（类型事实）。
//! 3. **`timeout` 用 `Option`**：Python 的 `Optional[float]` 语义是"可以不设、
//!    设了就得是数"（缺省 1800.0），Rust 同为 `Option<f64>`；`new` / `with_base`
//!    给的就是 Python 的缺省 1800.0。`None` 在 Python 侧只能显式传入
//!    （`timeout=None`），语义是"**不**把 config 级超时推给运行时"——见
//!    [`HierarchicalTeam::add_agent`](super::hierarchical_team::HierarchicalTeam::add_agent)。
//!
//! 层位：第 4 层（随 `multi_agent.teams.hierarchical_msgbus`）。

use serde::{Deserialize, Serialize};
use serde_json::Value;

use crate::multi_agent::config::TeamConfig;
use crate::single_agent::agent_card::AgentCard;

/// Python `HierarchicalTeamConfig` 的 `timeout` 缺省（秒）。
pub const DEFAULT_P2P_TIMEOUT_SECONDS: f64 = 1800.0;

/// Agent runtime selected for a hierarchical team.
///
/// `React` is the default and keeps the existing `SupervisorAgent`/`ReActAgent`
/// behavior. `Duplex` selects the DuplexReActAgent adapters and is only
/// meaningful for `kind: hierarchical`; provider construction/validation lives
/// in the host layer (JNI/assembly) so this enum stays free of duplexagent
/// types.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum AgentRuntime {
    #[default]
    React,
    Duplex,
}

impl AgentRuntime {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::React => "react",
            Self::Duplex => "duplex",
        }
    }
}

impl<'de> Deserialize<'de> for AgentRuntime {
    fn deserialize<D>(deserializer: D) -> Result<Self, D::Error>
    where
        D: serde::Deserializer<'de>,
    {
        let raw = String::deserialize(deserializer)?;
        match raw.trim().to_ascii_lowercase().as_str() {
            "react" => Ok(Self::React),
            "duplex" => Ok(Self::Duplex),
            other => Err(serde::de::Error::custom(format!(
                "unsupported agentRuntime `{other}` (expected `react` | `duplex`)"
            ))),
        }
    }
}

/// `HierarchicalTeam` 的完整配置（Python `HierarchicalTeamConfig`）。
///
/// Python 侧是 `TeamConfig` 的子类（`model_config = {"extra": "allow"}`），
/// Rust 侧是"团队配置 + 监督者卡 + 超时"的组合体；`#[serde(flatten)]` 让线格式
/// 与 Python 同为扁平的一份（未知键落 `base.extra`）。
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct HierarchicalTeamConfig {
    /// `TeamConfig` 的四个字段（`max_agents` / `max_concurrent_messages` /
    /// `message_timeout` / `extra`）。
    #[serde(flatten)]
    pub base: TeamConfig,
    /// 顶层入口监督者的卡（Python `supervisor_agent`，必填）。
    pub supervisor_agent: AgentCard,
    /// P2P 消息通信超时（秒）。缺省 `Some(1800.0)`；`None` 表示**不**把它推给
    /// 运行时（Python 显式 `timeout=None`）。
    pub timeout: Option<f64>,
    /// Agent runtime for this team. Defaults to [`AgentRuntime::React`]; both
    /// `agentRuntime` (Java spec) and `agent_runtime` (Rust config) are
    /// accepted. Provider selection lives in the host layer.
    #[serde(default, rename = "agentRuntime", alias = "agent_runtime")]
    pub agent_runtime: AgentRuntime,
}

impl HierarchicalTeamConfig {
    /// 只给监督者卡：团队配置取缺省、超时取 Python 缺省 1800 秒
    /// （Python `HierarchicalTeamConfig(supervisor_agent=…)`）。
    pub fn new(supervisor_agent: AgentCard) -> Self {
        Self {
            base: TeamConfig::new(),
            supervisor_agent,
            timeout: Some(DEFAULT_P2P_TIMEOUT_SECONDS),
            agent_runtime: AgentRuntime::React,
        }
    }

    /// 监督者卡 + 自定义团队配置（Python 同时给 `supervisor_agent` 与
    /// `max_agents` 等 kwargs 的写法）；超时仍取缺省。
    pub fn with_base(supervisor_agent: AgentCard, base: TeamConfig) -> Self {
        Self {
            base,
            supervisor_agent,
            timeout: Some(DEFAULT_P2P_TIMEOUT_SECONDS),
            agent_runtime: AgentRuntime::React,
        }
    }

    /// Select the agent runtime (`react` default / `duplex` opt-in).
    pub fn with_agent_runtime(mut self, runtime: AgentRuntime) -> Self {
        self.agent_runtime = runtime;
        self
    }

    /// The selected agent runtime.
    pub fn agent_runtime(&self) -> AgentRuntime {
        self.agent_runtime
    }

    /// 监督者卡 + 显式超时（Python `HierarchicalTeamConfig(
    /// supervisor_agent=…, timeout=…)`，`None` 亦为合法取值）。
    pub fn with_timeout(mut self, timeout: Option<f64>) -> Self {
        self.timeout = timeout;
        self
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

    // ---- 1. supervisor_agent（Python `TestHierarchicalTeamConfig` 1–3）----

    /// Python `test_requires_supervisor_agent`：**不移植**（差异 2）——Python 侧
    /// 少给 `supervisor_agent` 会抛 `ValidationError`，Rust 侧
    /// `HierarchicalTeamConfig` 没有 `Default` 且字段非 `Option`，少给一个编译
    /// 不过，"缺字段"不是运行期状态。故本文件不写该断言，改由"构造器必须收卡"
    /// 这一签名事实见证。

    /// Python `test_stores_supervisor_card`。
    #[test]
    fn the_supervisor_card_is_stored() {
        let cfg = HierarchicalTeamConfig::new(agent_card("sv1"));
        assert_eq!(cfg.supervisor_agent.id(), "sv1");
        assert_eq!(cfg.supervisor_agent.name(), "sv1");
    }

    /// Python `test_supervisor_card_id_accessible`。
    #[test]
    fn the_supervisor_card_id_is_accessible() {
        let cfg = HierarchicalTeamConfig::new(agent_card("my_supervisor"));
        assert_eq!(cfg.supervisor_agent.id(), "my_supervisor");
    }

    // ---- 2. TeamConfig 一侧（Python 4–6）----

    /// Python `test_inherits_team_config`：Rust 侧"继承"表现为 `base` 字段。
    #[test]
    fn team_config_fields_are_carried() {
        let cfg = HierarchicalTeamConfig::new(agent_card("sv"));
        assert_eq!(
            cfg.base,
            TeamConfig::new(),
            "Python 侧 isinstance(cfg, TeamConfig)；Rust 侧是 base 字段"
        );
    }

    /// Python `test_team_config_default_max_agents`。
    #[test]
    fn the_team_config_default_max_agents_is_ten() {
        assert_eq!(
            HierarchicalTeamConfig::new(agent_card("sv"))
                .base
                .max_agents,
            10
        );
    }

    /// Python `test_two_configs_are_independent`。
    #[test]
    fn two_configs_are_independent() {
        let cfg_a = HierarchicalTeamConfig::new(agent_card("sv_a"));
        let cfg_b = HierarchicalTeamConfig::new(agent_card("sv_b"));
        assert_ne!(cfg_a.supervisor_agent.id(), cfg_b.supervisor_agent.id());
    }

    // ---- 3. Rust 原生 ----

    /// Rust 原生：`timeout` 的缺省就是 Python 的 `1800.0`（差异 3），且可以用
    /// [`HierarchicalTeamConfig::with_timeout`] 显式改成 `None`。
    #[test]
    fn the_timeout_defaults_to_python_value_and_can_be_unset() {
        let cfg = HierarchicalTeamConfig::new(agent_card("sv"));
        assert_eq!(cfg.timeout, Some(DEFAULT_P2P_TIMEOUT_SECONDS));

        let unset = cfg.clone().with_timeout(None);
        assert_eq!(unset.timeout, None);
        assert_eq!(unset.base, cfg.base, "只动 timeout");
    }

    /// 差异 1 的线格式见证：`HierarchicalTeamConfig` 序列化后与 `TeamConfig`
    /// **同层扁平**（`supervisor_agent` / `timeout` / `max_agents` 平铺），未知键
    /// 仍往返。
    #[test]
    fn wire_format_is_flat_like_python() {
        let cfg: HierarchicalTeamConfig = serde_json::from_value(json!({
            "max_agents": 3,
            "custom_knob": "on",
            "timeout": 42.0,
            "supervisor_agent": { "id": "sv-1", "name": "SV", "description": "supervisor" }
        }))
        .expect("deserialize");
        assert_eq!(cfg.base.max_agents, 3);
        assert_eq!(cfg.extra("custom_knob"), Some(&json!("on")));
        assert_eq!(cfg.timeout, Some(42.0));
        assert_eq!(cfg.supervisor_agent.id(), "sv-1");

        let back = serde_json::to_value(&cfg).expect("serialize");
        assert_eq!(back["max_agents"], 3);
        assert_eq!(back["custom_knob"], "on");
        assert_eq!(back["timeout"], 42.0);
        assert_eq!(back["supervisor_agent"]["name"], "SV");
    }

    #[test]
    fn agent_runtime_defaults_to_react() {
        let cfg = HierarchicalTeamConfig::new(agent_card("sv"));
        assert_eq!(cfg.agent_runtime(), AgentRuntime::React);
        assert_eq!(cfg.agent_runtime().as_str(), "react");
    }

    #[test]
    fn agent_runtime_accepts_java_and_snake_case() {
        let card = json!({"id": "sv-1", "name": "SV", "description": "supervisor"});
        let java: HierarchicalTeamConfig = serde_json::from_value(json!({
            "supervisor_agent": card,
            "agentRuntime": "duplex"
        }))
        .expect("agentRuntime");
        assert_eq!(java.agent_runtime(), AgentRuntime::Duplex);

        let snake: HierarchicalTeamConfig = serde_json::from_value(json!({
            "supervisor_agent": {"id": "sv-2", "name": "SV", "description": "supervisor"},
            "agent_runtime": "react"
        }))
        .expect("agent_runtime");
        assert_eq!(snake.agent_runtime(), AgentRuntime::React);
    }

    #[test]
    fn unsupported_agent_runtime_is_rejected() {
        let error = serde_json::from_value::<HierarchicalTeamConfig>(json!({
            "supervisor_agent": {"id": "sv", "name": "SV", "description": "supervisor"},
            "agentRuntime": "grpc"
        }))
        .expect_err("unsupported runtime must fail");
        assert!(
            error.to_string().contains("unsupported agentRuntime"),
            "{error}"
        );
    }
}
