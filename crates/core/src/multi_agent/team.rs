//! 团队基座：`TeamCore`（状态 + 委托到运行时）+ `BaseTeam`（团队 trait）。
//!
//! 移植 Python `openjiuwen.core.multi_agent.team`（`team.py`，306 行）的
//! `BaseTeam`：卡 + 配置 + 运行时三件套，agent 的注册/注销/查询/订阅全部委托给
//! [`TeamRuntime`]，本层只做**成员校验**（`send` / `publish` 前查发送方与接收方
//! 是否在本队）与**卡表维护**（`card.agent_cards`）。
//!
//! | Python (`team.py`) | Rust | 说明 |
//! |---|---|---|
//! | `BaseTeam.__init__` | [`TeamCore::new`] / [`TeamCore::with_config`] / [`TeamCore::with_parts`] | 见差异 1 |
//! | `_create_default_config` / `_create_default_runtime` | 折进 [`TeamCore`] 构造器 | 差异 1 |
//! | `configure` | [`TeamCore::configure`] | 无链式返回，差异 2 |
//! | `add_agent` / `remove_agent` | [`TeamCore::add_agent`] / [`TeamCore::remove_agent`] | 差异 2、5、8 |
//! | `subscribe` / `unsubscribe` | [`TeamCore::subscribe`] / [`TeamCore::unsubscribe`] | 转发运行时 |
//! | `get_agent_card` / `get_agent_count` / `list_agents` | 同名方法 | 转发运行时 |
//! | `send` / `publish` | [`TeamCore::send`] / [`TeamCore::publish`] | 先查本队成员，再转发 |
//! | `invoke` / `stream`（abstract） | [`BaseTeam`] 的必需方法 | 差异 3、4 |
//! | `BaseTeam`（ABC） | [`BaseTeam`] trait + [`TeamCore`] | 差异 1、4 |
//!
//! # 与 Python 的差异
//!
//! 1. **继承 → 组合**：Python 的团队都继承 `BaseTeam`，状态与方法都在基类上。
//!    Rust 没有可继承的基类，故状态加全部具体方法落在 [`TeamCore`]，[`BaseTeam`]
//!    只留访问器、转发默认实现与两个必需方法。随之，Python 的两个构造钩子
//!    `_create_default_config` / `_create_default_runtime`（子类可覆写）没有 Rust
//!    等价物——构造期无虚分派——折进 [`TeamCore::with_parts`] 的缺省分支。
//! 2. **链式返回 → `&mut self`**：Python 的 `configure` / `add_agent` /
//!    `remove_agent` 返回 `self` 以支持 `team.configure(c).add_agent(…)`；Rust 版
//!    返回 `()` / `Result<(), BaseError>`，链式由 `&mut` 调用形态直接表达。
//!    对应用例 `test_configure_returns_self` / `test_add_agent_returns_self_for_chaining`
//!    / `test_remove_agent_returns_self` 记为**不移植**（行为断言并入其余用例）。
//! 3. **抽象性由类型系统保证**：Python 的 `BaseTeam(card=…)` 会因 ABC 未实现抽象
//!    方法抛 `TypeError`；Rust 的 trait 本就无法实例化，
//!    `test_base_team_is_abstract` 记为**不移植**。
//! 4. **抽象方法的 Rust 形状**：`invoke` 收 `&mut self` + `Option<Arc<TeamSession>>`
//!    （Python 注解的是 `session.agent_team.Session`，Rust 侧叫
//!    [`TeamSession`]）；`stream` 照
//!    [`BaseAgent::stream`](crate::agent_base::base_agent::BaseAgent::stream) 写成
//!    `self: Box<Self>` + `Pin<Box<dyn Stream<Item = Value> + Send>>`（Python 是
//!    `AsyncIterator[Any]`）。
//! 5. **`Union[str, AgentCard]` → [`AgentRef`]**：Rust 无联合类型，删除入口提成
//!    显式枚举，两个分支的行为与 Python 一致。
//! 6. **日志前缀固定 `[TeamCore]`**：Python 记 `self.__class__.__name__`（具体团队
//!    类名，如 `HandoffTeam`），Rust 的状态在共享的 [`TeamCore`] 里，拿不到宿主
//!    类型名。
//! 7. **计数的类型边界**：Python 的 `max_agents` 与 `get_agent_count()` 都是
//!    `int`；Rust 侧前者是 `i64`（随 [`TeamConfig`]）、后者是 `usize`，比较前转换。
//! 8. **`add_agent` 收 `&mut self`**：Python 就地
//!    `self.card.agent_cards.append(card)`；Rust 的 [`TeamCard`] 是 [`TeamCore`]
//!    的字段，追加要可变借用。
//!
//! 层位：第 4 层（随 `multi_agent`）；只向下用 `session` / `single_agent`，不命名
//! `crate::runner` / `crate::duplexagent`（`tests/arch_multi_agent_layers.rs`）。

use std::pin::Pin;
use std::sync::Arc;

use futures::Stream;
use serde_json::Value;

use crate::common::exception::{build_error_with_kv, BaseError, StatusCode};
use crate::multi_agent::config::TeamConfig;
use crate::multi_agent::schema::TeamCard;
use crate::multi_agent::team_runtime::message_bus::MessageBusConfig;
use crate::multi_agent::team_runtime::team_runtime::{RuntimeConfig, TeamRuntime};
use crate::session::agent_team::TeamSession;
use crate::agent_base::agent_card::AgentCard;
use crate::agent_base::base_agent::AgentFactory;

/// 删除入口的两种形态（Python `Union[str, AgentCard]`，见差异 5）。
#[derive(Debug, Clone, Copy)]
pub enum AgentRef<'a> {
    /// 按 agent id 删（Python 传 `str`）。
    Id(&'a str),
    /// 按卡删（Python 传 `AgentCard`；只用到卡上的 `id`）。
    Card(&'a AgentCard),
}

impl AgentRef<'_> {
    /// 要删的 agent id。
    pub fn id(&self) -> &str {
        match self {
            AgentRef::Id(id) => *id,
            AgentRef::Card(card) => card.id(),
        }
    }
}

impl<'a> From<&'a str> for AgentRef<'a> {
    fn from(id: &'a str) -> Self {
        AgentRef::Id(id)
    }
}

impl<'a> From<&'a AgentCard> for AgentRef<'a> {
    fn from(card: &'a AgentCard) -> Self {
        AgentRef::Card(card)
    }
}

/// 团队的共享状态与全部具体方法（Python `BaseTeam` 的字段 + 具体方法）。
///
/// 团队实现（M14 起的 `HandoffTeam`、`HierarchicalTeam` …）各自持一个 `TeamCore`
/// 字段，并把它经 [`BaseTeam::core`] / [`BaseTeam::core_mut`] 交给默认实现。
pub struct TeamCore {
    card: TeamCard,
    config: TeamConfig,
    /// 团队名（Python `self.team_id = card.name`，不是 `card.id`）。
    team_id: String,
    runtime: Arc<TeamRuntime>,
}

impl TeamCore {
    /// 只给卡的构造：配置与运行时都取缺省（Python `BaseTeam(card=card)`）。
    pub fn new(card: TeamCard) -> Self {
        Self::with_parts(card, None, None)
    }

    /// 给卡 + 配置：运行时取缺省（Python `BaseTeam(card=card, config=cfg)`）。
    pub fn with_config(card: TeamCard, config: TeamConfig) -> Self {
        Self::with_parts(card, Some(config), None)
    }

    /// Python `BaseTeam.__init__` 的完整形状：配置缺省时用
    /// [`TeamConfig::new`]，运行时缺省时按卡 id + 配置造一个（见差异 1）。
    pub fn with_parts(
        card: TeamCard,
        config: Option<TeamConfig>,
        runtime: Option<Arc<TeamRuntime>>,
    ) -> Self {
        let config = config.unwrap_or_default();
        let team_id = card.name().to_string();
        let runtime = runtime.unwrap_or_else(|| default_runtime(card.id(), &config));
        Self {
            card,
            config,
            team_id,
            runtime,
        }
    }

    /// 团队卡（Python `self.card`）。
    pub fn card(&self) -> &TeamCard {
        &self.card
    }

    /// 团队卡的可变借用——`agent_cards` 是本层维护的成员元数据。
    pub fn card_mut(&mut self) -> &mut TeamCard {
        &mut self.card
    }

    /// 团队配置（Python `self.config`）。
    pub fn config(&self) -> &TeamConfig {
        &self.config
    }

    /// 团队名（Python `self.team_id`；取自 `card.name`）。
    pub fn team_id(&self) -> &str {
        &self.team_id
    }

    /// 团队的运行时（Python `self.runtime`）。
    pub fn runtime(&self) -> &Arc<TeamRuntime> {
        &self.runtime
    }

    /// 替换配置（Python `configure`；Python 返回 `self` 支持链式，见差异 2）。
    pub fn configure(&mut self, config: TeamConfig) {
        self.config = config;
    }

    /// 注册一个 agent（Python `add_agent`）。
    ///
    /// 顺序照 Python：已在队 → 告警并跳过；超出 `max_agents` → 132000；否则注册
    /// 进运行时，再把卡追加到团队卡。
    pub async fn add_agent(
        &mut self,
        card: AgentCard,
        provider: AgentFactory,
    ) -> Result<(), BaseError> {
        let agent_id = card.id().to_string();

        if self.runtime.has_agent(&agent_id) {
            log::warn!(
                "[TeamCore] Agent ID '{agent_id}' already exists in team '{}', skipping add",
                self.team_id
            );
            return Ok(());
        }

        if self.runtime.get_agent_count() as i64 >= self.config.max_agents {
            let error_msg = format!(
                "Agent count exceeds max_agents ({})",
                self.config.max_agents
            );
            return Err(build_error_with_kv(
                StatusCode::AgentGroupAddRuntimeError,
                "",
                &[("error_msg", Value::from(error_msg))],
            ));
        }

        self.runtime.register_agent(card.clone(), provider).await?;
        self.card.agent_cards.push(card);

        log::debug!(
            "[TeamCore] Added agent '{agent_id}' to team '{}'",
            self.team_id
        );
        Ok(())
    }

    /// 从团队里移除一个 agent（Python `remove_agent`）。
    ///
    /// 只从运行时卡表与团队卡里摘掉，**不**动 ResourceMgr（agent 可能被共享）。
    pub fn remove_agent(&mut self, agent: AgentRef<'_>) {
        let agent_id = agent.id().to_string();
        let removed = self.runtime.unregister_agent(&agent_id);
        if let Some(removed_card) = removed {
            self.card
                .agent_cards
                .retain(|card| card.id() != removed_card.id());
            log::debug!(
                "[TeamCore] Removed agent '{agent_id}' from team '{}'",
                self.team_id
            );
        }
    }

    /// 增加一条主题订阅（Python `subscribe`，直接转发运行时）。
    pub async fn subscribe(&self, agent_id: &str, topic: &str) -> Result<(), BaseError> {
        self.runtime.subscribe(agent_id, topic).await
    }

    /// 取消一条主题订阅（Python `unsubscribe`）。
    pub async fn unsubscribe(&self, agent_id: &str, topic: &str) -> Result<(), BaseError> {
        self.runtime.unsubscribe(agent_id, topic).await
    }

    /// 按 id 取成员卡（Python `get_agent_card`）。
    pub fn get_agent_card(&self, agent_id: &str) -> Option<AgentCard> {
        self.runtime.get_agent_card(agent_id)
    }

    /// 成员数（Python `get_agent_count`）。
    pub fn get_agent_count(&self) -> usize {
        self.runtime.get_agent_count()
    }

    /// 全部成员 id（Python `list_agents`；顺序不保证，见 M12 差异）。
    pub fn list_agents(&self) -> Vec<String> {
        self.runtime.list_agents()
    }

    /// 队内 P2P 发送（Python `send`）：发送方与接收方都必须在本队。
    pub async fn send(
        &self,
        message: Value,
        recipient: &str,
        sender: &str,
        session_id: Option<&str>,
        timeout: Option<f64>,
    ) -> Result<Value, BaseError> {
        if !self.runtime.has_agent(sender) {
            return Err(agent_not_found(&format!(
                "Sender '{sender}' not found in team '{}'",
                self.team_id
            )));
        }
        if !self.runtime.has_agent(recipient) {
            return Err(agent_not_found(&format!(
                "Recipient '{recipient}' not found in team '{}'",
                self.team_id
            )));
        }

        self.runtime
            .send(message, recipient, sender, session_id, timeout)
            .await
    }

    /// 队内主题发布（Python `publish`）：只查发送方，主题订阅是运行时的活。
    pub async fn publish(
        &self,
        message: Value,
        topic_id: &str,
        sender: &str,
        session_id: Option<&str>,
    ) -> Result<(), BaseError> {
        if !self.runtime.has_agent(sender) {
            return Err(agent_not_found(&format!(
                "Sender '{sender}' not found in team '{}'",
                self.team_id
            )));
        }

        self.runtime
            .publish(message, topic_id, sender, session_id)
            .await
    }
}

/// Python `_create_default_runtime`：按卡 id + 配置造运行时（总线参数取自
/// `TeamConfig` 的并发数与消息超时）。
fn default_runtime(card_id: &str, config: &TeamConfig) -> Arc<TeamRuntime> {
    TeamRuntime::new(Some(RuntimeConfig {
        team_id: card_id.to_string(),
        message_bus: Some(MessageBusConfig {
            // Python 直接把 int 交给 pydantic；Rust 的队列长度是 `usize`，负数
            // 归零（构造用不到，防的是配置写错时的溢出转换）。
            max_queue_size: config.max_concurrent_messages.max(0) as usize,
            process_timeout: Some(config.message_timeout),
            team_id: None,
        }),
        ..Default::default()
    }))
}

/// Python `build_error(StatusCode.AGENT_TEAM_AGENT_NOT_FOUND, error_msg=…)`。
fn agent_not_found(error_msg: &str) -> BaseError {
    build_error_with_kv(
        StatusCode::AgentGroupAgentNotFound,
        "",
        &[("error_msg", Value::from(error_msg))],
    )
}

/// 造团队实例的工厂（Python `AgentTeamProvider`，即注册表里实际存的
/// "零参可调用"约定）。
///
/// 与 [`AgentFactory`] 同款：定义在 trait 旁边，让第 5 层的 `runner::ResourceMgr`
/// 存得下团队注册项而无需把类型声明在 runner 里（`runner` 只 `use` 本层）。
pub type TeamFactory = Arc<dyn Fn() -> Box<dyn BaseTeam> + Send + Sync>;

/// 团队的统一入口（Python `BaseTeam` ABC，见差异 1、4）。
///
/// 实现方只需给出 [`BaseTeam::core`] / [`BaseTeam::core_mut`] 与两个执行方法
/// （`invoke` / `stream`）；其余方法都有转发到 [`TeamCore`] 的默认实现。
#[async_trait::async_trait]
pub trait BaseTeam: Send + Sync {
    /// 团队状态（Python 的 `self.card` / `self.config` / `self.runtime`）。
    fn core(&self) -> &TeamCore;

    /// 团队状态的可变借用（`configure` / `add_agent` / `remove_agent` 要用）。
    fn core_mut(&mut self) -> &mut TeamCore;

    /// 团队卡（Python `self.card`）。
    fn card(&self) -> &TeamCard {
        self.core().card()
    }

    /// 团队配置（Python `self.config`）。
    fn config(&self) -> &TeamConfig {
        self.core().config()
    }

    /// 团队名（Python `self.team_id`）。
    fn team_id(&self) -> &str {
        self.core().team_id()
    }

    /// 团队运行时（Python `self.runtime`）。
    fn runtime(&self) -> &Arc<TeamRuntime> {
        self.core().runtime()
    }

    /// 替换配置（Python `configure`）。
    fn configure(&mut self, config: TeamConfig) {
        self.core_mut().configure(config);
    }

    /// 注册 agent（Python `add_agent`）。
    async fn add_agent(
        &mut self,
        card: AgentCard,
        provider: AgentFactory,
    ) -> Result<(), BaseError> {
        self.core_mut().add_agent(card, provider).await
    }

    /// 移除 agent（Python `remove_agent`）。
    fn remove_agent(&mut self, agent: AgentRef<'_>) {
        self.core_mut().remove_agent(agent);
    }

    /// 增加主题订阅（Python `subscribe`）。
    async fn subscribe(&self, agent_id: &str, topic: &str) -> Result<(), BaseError> {
        self.core().subscribe(agent_id, topic).await
    }

    /// 取消主题订阅（Python `unsubscribe`）。
    async fn unsubscribe(&self, agent_id: &str, topic: &str) -> Result<(), BaseError> {
        self.core().unsubscribe(agent_id, topic).await
    }

    /// 按 id 取成员卡（Python `get_agent_card`）。
    fn get_agent_card(&self, agent_id: &str) -> Option<AgentCard> {
        self.core().get_agent_card(agent_id)
    }

    /// 成员数（Python `get_agent_count`）。
    fn get_agent_count(&self) -> usize {
        self.core().get_agent_count()
    }

    /// 全部成员 id（Python `list_agents`）。
    fn list_agents(&self) -> Vec<String> {
        self.core().list_agents()
    }

    /// 队内 P2P 发送（Python `send`）。
    async fn send(
        &self,
        message: Value,
        recipient: &str,
        sender: &str,
        session_id: Option<&str>,
        timeout: Option<f64>,
    ) -> Result<Value, BaseError> {
        self.core()
            .send(message, recipient, sender, session_id, timeout)
            .await
    }

    /// 队内主题发布（Python `publish`）。
    async fn publish(
        &self,
        message: Value,
        topic_id: &str,
        sender: &str,
        session_id: Option<&str>,
    ) -> Result<(), BaseError> {
        self.core()
            .publish(message, topic_id, sender, session_id)
            .await
    }

    /// 同步执行整个团队（Python 抽象方法 `invoke`；见差异 4）。
    async fn invoke(
        &mut self,
        message: Value,
        session: Option<Arc<TeamSession>>,
    ) -> Result<Value, BaseError>;

    /// 流式执行整个团队（Python 抽象方法 `stream`；见差异 4）。
    fn stream(
        self: Box<Self>,
        message: Value,
        session: Option<Arc<TeamSession>>,
    ) -> Pin<Box<dyn Stream<Item = Value> + Send>>;
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::Mutex as StdMutex;
    use std::time::Duration;

    use serde_json::json;
    use tokio::sync::RwLock;

    use crate::multi_agent_bridge::TeamAgentExecutor;
    use crate::runner::ResourceMgr;
    use crate::session::session::Session;

    /// Python 用例在 `sys.modules` 里塞一个假 `Runner`；Rust 侧的等价物是"已经
    /// 启动过一个 Runner"——即进程全局的 A 类槽装好了。`init` 幂等，重复调用无害。
    fn ensure_runner_started() {
        let _ = crate::global_resource_registry::init(Arc::new(RwLock::new(ResourceMgr::new())));
    }

    /// Stand-in for `Runner.run_agent`（与 M12 用例同款桩）：记录被派发的 agent
    /// 与 session id，回答 `"{agent_id}-response"`；`silent` 用于超时分支。
    #[derive(Default)]
    struct StubExecutor {
        calls: StdMutex<Vec<(String, Option<String>)>>,
        silent: bool,
    }

    #[async_trait::async_trait]
    impl TeamAgentExecutor for StubExecutor {
        async fn run_agent(
            &self,
            agent_id: &str,
            _inputs: Value,
            session: Option<Session>,
        ) -> Result<Value, BaseError> {
            if self.silent {
                futures::future::pending::<()>().await;
                unreachable!("pending future never resolves")
            }
            let session_id = session.as_ref().map(|s| s.get_session_id().to_string());
            self.calls
                .lock()
                .expect("lock")
                .push((agent_id.to_string(), session_id));
            Ok(Value::from(format!("{agent_id}-response")))
        }
    }

    /// Python `ConcreteTeam`：给出两个执行方法，其余全用 trait 默认实现。
    struct ConcreteTeam {
        core: TeamCore,
    }

    impl ConcreteTeam {
        fn new(card: TeamCard) -> Self {
            Self {
                core: TeamCore::new(card),
            }
        }

        fn with_runtime(card: TeamCard, runtime: Arc<TeamRuntime>) -> Self {
            Self {
                core: TeamCore::with_parts(card, None, Some(runtime)),
            }
        }

        async fn add(&mut self, agent_id: &str) {
            ensure_runner_started();
            self.add_agent(AgentCard::new(agent_id, agent_id, "test agent"), provider())
                .await
                .expect("agent registers");
        }
    }

    #[async_trait::async_trait]
    impl BaseTeam for ConcreteTeam {
        fn core(&self) -> &TeamCore {
            &self.core
        }
        fn core_mut(&mut self) -> &mut TeamCore {
            &mut self.core
        }
        async fn invoke(
            &mut self,
            message: Value,
            _session: Option<Arc<TeamSession>>,
        ) -> Result<Value, BaseError> {
            Ok(json!({"result": "ok", "message": message}))
        }
        fn stream(
            self: Box<Self>,
            message: Value,
            _session: Option<Arc<TeamSession>>,
        ) -> Pin<Box<dyn Stream<Item = Value> + Send>> {
            Box::pin(futures::stream::iter(vec![json!({"chunk": message})]))
        }
    }

    /// 工厂只需要"注册得进去"；这些用例不建 agent，被叫到就是走到了没覆盖的分支。
    fn provider() -> AgentFactory {
        Arc::new(|| panic!("provider must not be called by this test"))
    }

    fn team_card(team_id: &str) -> TeamCard {
        TeamCard::new(team_id, team_id, "test team")
    }

    fn team() -> ConcreteTeam {
        ConcreteTeam::new(team_card("test_team"))
    }

    fn runtime_with(executor: Arc<StubExecutor>) -> Arc<TeamRuntime> {
        TeamRuntime::new_with_ports(None, Some(executor), None)
    }

    // ------------------------------------------------------------------
    // 初始化（Python `TestBaseTeamInit`）
    // ------------------------------------------------------------------

    /// Python `test_card_stored` / `test_team_id_taken_from_card_name`.
    #[test]
    fn card_and_team_id_come_from_the_card() {
        let card = team_card("g1");
        let team = ConcreteTeam::new(card.clone());
        assert_eq!(team.card(), &card);
        assert_eq!(team.team_id(), card.name());
    }

    /// Python `test_default_config_created_when_not_provided`.
    #[test]
    fn default_config_is_created_when_not_provided() {
        assert_eq!(team().config(), &TeamConfig::new());
    }

    /// Python `test_custom_config_stored`.
    #[test]
    fn a_custom_config_is_stored() {
        let team = ConcreteTeam {
            core: TeamCore::with_config(team_card("g1"), TeamConfig::new().configure_max_agents(3)),
        };
        assert_eq!(team.config().max_agents, 3);
    }

    /// Python `test_configure_returns_self`（返回值部分见差异 2）。
    #[test]
    fn configure_replaces_the_config() {
        let mut team = team();
        team.configure(TeamConfig::new().configure_max_agents(7));
        assert_eq!(team.config().max_agents, 7);
    }

    /// Python `test_default_runtime_created_when_not_provided`：缺省运行时按卡 id
    /// 建（Python 用 `card.id`，不是 `card.name`），总线参数取自配置。
    #[test]
    fn default_runtime_is_created_from_the_card_id_and_config() {
        let team = team();
        assert_eq!(team.runtime().team_id(), "test_team");
        assert!(!team.runtime().is_running());
    }

    /// Python `test_custom_runtime_stored`.
    #[test]
    fn a_custom_runtime_is_stored() {
        let runtime = runtime_with(Arc::new(StubExecutor::default()));
        let team = ConcreteTeam::with_runtime(team_card("g1"), runtime.clone());
        assert!(Arc::ptr_eq(team.runtime(), &runtime));
    }

    // ------------------------------------------------------------------
    // add_agent（Python `TestBaseTeamAddAgent`）
    // ------------------------------------------------------------------

    /// Python `test_add_agent_registers_in_runtime` / `test_add_agent_increments_count`.
    #[tokio::test]
    async fn add_agent_registers_in_the_runtime_and_increments_the_count() {
        let mut team = team();
        assert_eq!(team.get_agent_count(), 0);
        team.add("agent_a").await;
        assert!(team.runtime().has_agent("agent_a"));
        assert_eq!(team.get_agent_count(), 1);
    }

    /// Python `test_add_agent_appends_card_to_team_card`.
    #[tokio::test]
    async fn add_agent_appends_the_card_to_the_team_card() {
        let mut team = team();
        team.add("agent_a").await;
        let ids: Vec<&str> = team.card().agent_cards.iter().map(|c| c.id()).collect();
        assert_eq!(ids, vec!["agent_a"]);
    }

    /// Python `test_add_duplicate_agent_returns_self_with_warning`：重复注册既不
    /// 报错也不重复计数（返回值语义见差异 2）。
    #[tokio::test]
    async fn adding_a_duplicate_agent_is_skipped() {
        let mut team = team();
        team.add("agent_a").await;
        team.add("agent_a").await;
        assert_eq!(team.get_agent_count(), 1);
        assert_eq!(team.card().agent_cards.len(), 1);
    }

    /// Python `test_add_agent_beyond_max_raises`.
    #[tokio::test]
    async fn add_agent_beyond_max_agents_raises() {
        let mut team = ConcreteTeam {
            core: TeamCore::with_config(team_card("g1"), TeamConfig::new().configure_max_agents(2)),
        };
        team.add("a1").await;
        team.add("a2").await;

        ensure_runner_started();
        let error = team
            .add_agent(AgentCard::new("a3", "a3", "test agent"), provider())
            .await
            .expect_err("max_agents reached");
        assert_eq!(error.status(), StatusCode::AgentGroupAddRuntimeError);
        assert!(
            error
                .message()
                .contains("Agent count exceeds max_agents (2)"),
            "{}",
            error.message()
        );
        assert_eq!(team.get_agent_count(), 2);
    }

    // ------------------------------------------------------------------
    // remove_agent（Python `TestBaseTeamRemoveAgent`）
    // ------------------------------------------------------------------

    /// Python `test_remove_agent_by_id_unregisters_from_runtime` /
    /// `test_remove_agent_by_id_removes_from_card_list`.
    #[tokio::test]
    async fn remove_agent_by_id_clears_runtime_and_the_card_list() {
        let mut team = team();
        team.add("agent_a").await;
        team.remove_agent("agent_a".into());
        assert!(!team.runtime().has_agent("agent_a"));
        assert!(team.card().agent_cards.is_empty());
    }

    /// Python `test_remove_nonexistent_agent_is_safe`.
    #[test]
    fn removing_an_unknown_agent_is_safe() {
        let mut team = team();
        team.remove_agent("ghost".into());
        assert_eq!(team.get_agent_count(), 0);
    }

    /// Python `test_remove_agent_by_card` / `test_remove_agent_by_card_nonexistent_is_safe`.
    #[tokio::test]
    async fn remove_agent_by_card() {
        let mut team = team();
        team.add("agent_a").await;
        let card = team.get_agent_card("agent_a").expect("registered");
        team.remove_agent(AgentRef::Card(&card));
        assert!(!team.runtime().has_agent("agent_a"));
        assert!(team.card().agent_cards.is_empty());

        let ghost = AgentCard::new("ghost", "ghost", "test agent");
        team.remove_agent(AgentRef::Card(&ghost));
        assert_eq!(team.get_agent_count(), 0);
    }

    // ------------------------------------------------------------------
    // 查询（Python `TestBaseTeamQuery`）
    // ------------------------------------------------------------------

    /// Python `test_list_agents_empty` / `test_list_agents_returns_all_ids`.
    #[tokio::test]
    async fn list_agents_returns_every_member() {
        let mut team = team();
        assert!(team.list_agents().is_empty());
        team.add("a1").await;
        team.add("a2").await;
        let mut ids = team.list_agents();
        ids.sort();
        assert_eq!(ids, vec!["a1".to_string(), "a2".to_string()]);
    }

    /// Python `test_get_agent_card_returns_card` / `test_get_agent_card_returns_none_for_unknown`.
    #[tokio::test]
    async fn get_agent_card_returns_the_card_or_none() {
        let mut team = team();
        team.add("a1").await;
        assert_eq!(
            team.get_agent_card("a1").map(|card| card.id().to_string()),
            Some("a1".to_string())
        );
        assert!(team.get_agent_card("ghost").is_none());
    }

    /// Python `test_get_agent_count`.
    #[tokio::test]
    async fn get_agent_count_starts_at_zero() {
        let mut team = team();
        assert_eq!(team.get_agent_count(), 0);
        team.add("a1").await;
        assert_eq!(team.get_agent_count(), 1);
    }

    /// Python `test_subscribe_delegates_to_runtime` /
    /// `test_unsubscribe_delegates_to_runtime`：Python 用 `AsyncMock` 记委托，这里
    /// 看真实的订阅表（同一个运行时）。
    #[tokio::test]
    async fn subscribe_and_unsubscribe_reach_the_runtime() {
        let team = team();
        team.subscribe("agent_a", "events")
            .await
            .expect("subscribe");
        assert_eq!(team.runtime().get_subscription_count(), 1);
        team.unsubscribe("agent_a", "events")
            .await
            .expect("unsubscribe");
        assert_eq!(team.runtime().get_subscription_count(), 0);
    }

    // ------------------------------------------------------------------
    // send（Python `TestBaseTeamSend`）
    // ------------------------------------------------------------------

    /// Python `test_send_raises_when_sender_not_in_team`.
    #[tokio::test]
    async fn send_errors_when_the_sender_is_not_in_the_team() {
        let mut team = team();
        team.add("agent_b").await;
        let error = team
            .send(
                Value::from("hello"),
                "agent_b",
                "unknown_sender",
                None,
                None,
            )
            .await
            .expect_err("sender not in team");
        assert_eq!(error.status(), StatusCode::AgentGroupAgentNotFound);
        assert!(
            error
                .message()
                .contains("Sender 'unknown_sender' not found in team 'test_team'"),
            "{}",
            error.message()
        );
    }

    /// Python `test_send_raises_when_recipient_not_in_team`.
    #[tokio::test]
    async fn send_errors_when_the_recipient_is_not_in_the_team() {
        let mut team = team();
        team.add("agent_a").await;
        let error = team
            .send(
                Value::from("hello"),
                "unknown_recipient",
                "agent_a",
                None,
                None,
            )
            .await
            .expect_err("recipient not in team");
        assert_eq!(error.status(), StatusCode::AgentGroupAgentNotFound);
        assert!(
            error
                .message()
                .contains("Recipient 'unknown_recipient' not found in team 'test_team'"),
            "{}",
            error.message()
        );
    }

    /// Python `test_send_delegates_to_runtime` / `test_send_passes_session_id_and_timeout`。
    /// Python 用 `AsyncMock` 看 kwargs；这里让消息真的走到执行器，从执行器侧看
    /// session id 是否透传（超时字段改用"短超时 → 超时报错"来验证它确实生效）。
    #[tokio::test]
    async fn send_delegates_to_the_runtime_and_carries_the_session_id() {
        let executor = Arc::new(StubExecutor::default());
        let mut team = ConcreteTeam::with_runtime(team_card("g"), runtime_with(executor.clone()));
        team.add("agent_a").await;
        team.add("agent_b").await;

        let response = team
            .send(
                Value::from("ping"),
                "agent_b",
                "agent_a",
                Some("sess-1"),
                Some(10.0),
            )
            .await
            .expect("send succeeds");
        assert_eq!(response, Value::from("agent_b-response"));
        let calls = executor.calls.lock().expect("lock");
        assert_eq!(calls.len(), 1);
        assert_eq!(calls[0].0, "agent_b");
        assert_eq!(calls[0].1.as_deref(), Some("sess-1"));
        drop(calls);
        team.runtime().stop().await;
    }

    /// Rust 原生（Python 只做 kwargs 反射）：短超时真的把 P2P 卡住的那次调用
    /// 判成超时——证明 `timeout` 一路传到了总线的处理超时上。
    #[tokio::test]
    async fn send_honours_the_timeout_argument() {
        let executor = Arc::new(StubExecutor {
            silent: true,
            ..Default::default()
        });
        let mut team = ConcreteTeam::with_runtime(team_card("g"), runtime_with(executor));
        team.add("agent_a").await;
        team.add("agent_b").await;

        let error = team
            .send(Value::from("ping"), "agent_b", "agent_a", None, Some(0.05))
            .await
            .expect_err("timeout");
        assert!(
            error.message().contains("P2P message timeout"),
            "{}",
            error.message()
        );
        team.runtime().stop().await;
    }

    // ------------------------------------------------------------------
    // publish（Python `TestBaseTeamPublish`）
    // ------------------------------------------------------------------

    /// Python `test_publish_raises_when_sender_not_in_team`.
    #[tokio::test]
    async fn publish_errors_when_the_sender_is_not_in_the_team() {
        let team = team();
        let error = team
            .publish(Value::from("event"), "events", "unknown_sender", None)
            .await
            .expect_err("sender not in team");
        assert_eq!(error.status(), StatusCode::AgentGroupAgentNotFound);
        assert!(
            error
                .message()
                .contains("Sender 'unknown_sender' not found in team 'test_team'"),
            "{}",
            error.message()
        );
    }

    /// Python `test_publish_delegates_to_runtime` / `test_publish_passes_session_id`：
    /// 订阅者（agent_a）真的收到那条消息，且带着透传的 session id。
    #[tokio::test]
    async fn publish_delegates_to_the_runtime_and_carries_the_session_id() {
        let executor = Arc::new(StubExecutor::default());
        let mut team = ConcreteTeam::with_runtime(team_card("g"), runtime_with(executor.clone()));
        team.add("agent_a").await;
        team.subscribe("agent_a", "code_events")
            .await
            .expect("subscribe");

        team.publish(
            Value::from("evt"),
            "code_events",
            "agent_a",
            Some("sess-xyz"),
        )
        .await
        .expect("publish succeeds");
        for _ in 0..200 {
            if !executor.calls.lock().expect("lock").is_empty() {
                break;
            }
            tokio::time::sleep(Duration::from_millis(10)).await;
        }
        let calls = executor.calls.lock().expect("lock");
        assert_eq!(calls.len(), 1);
        assert_eq!(calls[0].0, "agent_a");
        assert_eq!(calls[0].1.as_deref(), Some("sess-xyz"));
        drop(calls);
        team.runtime().stop().await;
    }

    // ------------------------------------------------------------------
    // invoke / stream（Python `TestBaseTeamInvokeStream`）
    // ------------------------------------------------------------------

    /// Python `test_invoke_returns_result`.
    #[tokio::test]
    async fn invoke_returns_the_team_result() {
        let mut team = team();
        let result = team
            .invoke(Value::from("test_message"), None)
            .await
            .unwrap();
        assert_eq!(result["result"], "ok");
        assert_eq!(result["message"], "test_message");
    }

    /// Python `test_stream_yields_chunks`.
    #[tokio::test]
    async fn stream_yields_chunks() {
        use futures::StreamExt;

        let team = team();
        let chunks: Vec<Value> = Box::new(team)
            .stream(Value::from("test_message"), None)
            .collect()
            .await;
        assert_eq!(chunks.len(), 1);
        assert_eq!(chunks[0]["chunk"], "test_message");
    }
}
