//! `SupervisorAgent` — 消息总线式分层团队的默认监督者（M20）。
//!
//! 移植 Python `openjiuwen.core.multi_agent.teams.hierarchical_msgbus.supervisor_agent`
//! （`supervisor_agent.py`，170 行）：Python 的多重继承
//! `class SupervisorAgent(CommunicableAgent, ReActAgent)` —— 既是能收发 P2P 消息的
//! agent，又是一个完整的 ReAct 循环。它的 `__init__` 里有一句要害：
//!
//! ```python
//! self._ability_manager = P2PAbilityManager(supervisor=self, max_parallel_sub_agents=…)
//! ```
//!
//! 即**把 ReAct 循环的能力管理器整体换成 P2P 版**，于是子 agent 卡对 LLM 表现为
//! 可调用工具，调用时经总线派发给真的子 agent。
//!
//! Rust 的 ReAct 循环是具体类型上的一次 `self.ability_manager.list_tool_info()`
//! 调用，"整体换掉"在编译期不可表达，故 M20 给 `ReActAgent` 加了一条**加法缝**
//! （`tool_dispatch`）：本类把 [`P2PAbilityManager`] 装进 `inner.tool_dispatch`，
//! 循环的两处 `list_tool_info` / `execute` 改从缝上取（见 `react_agent.rs` 的
//! `active_dispatch`）。
//!
//! | Python | Rust | 说明 |
//! |---|---|---|
//! | `class SupervisorAgent(CommunicableAgent, ReActAgent)` | [`SupervisorAgent`] | 差异 1：字段内嵌 + `mixin_state_mut` |
//! | `__init__(card, config=None, max_parallel_sub_agents=10)` | [`SupervisorAgent::new`] | `config` 用 `Option` |
//! | `self._ability_manager = P2PAbilityManager(...)` | `inner.set_tool_dispatch(...)` | 差异 2：加法缝 |
//! | `self._ability_manager.add(card)` | [`SupervisorAgent::register_sub_agent_card`] | 差异 3 |
//! | `register_sub_agent_card(card) -> None` | 同上 → `AddAbilityResult` | 差异 3 |
//! | `configure(config) -> self` | [`SupervisorAgent::configure`] | 差异 4：`Option` + `None` 分支 |
//! | `create(...)` | [`SupervisorAgent::create`] | 差异 5：非 `AgentCard` 条目不移植 |
//! | （无） | [`SupervisorAgent::build`] | 差异 6：Rust 原生的具体实例缝 |
//! | `ability_manager` | [`BaseAgent::ability_manager`] | 差异 2：指到 P2P 的 `base` |
//!
//! # 与 Python 的差异
//!
//! 1. **多重继承 → 字段内嵌**：`CommunicableAgent` 是字段 [`SupervisorAgent::comm`]，
//!    `ReActAgent` 是字段 [`SupervisorAgent::inner`]；运行时包装器靠
//!    [`BaseAgent::mixin_state_mut`](crate::single_agent::BaseAgent::mixin_state_mut)
//!    拿到 `comm` 去 `bind_runtime`（与 M18 的 `ContainerAgent` 同一套约定）。
//! 2. **"换掉能力管理器" → 加法缝 + 指到 `base`**：Python 的
//!    `self._ability_manager` 是**唯一的**那个管理器，所以
//!    `self.ability_manager`（继承自 ReActAgent 的属性）**也**是 P2P 版。Rust 的
//!    [`BaseAgent::ability_manager`] 返回具体类型 `&BaseAbilityManager`，故本类
//!    把它指到 P2P 内部的 `base`（[`P2PAbilityManager::base`]）——**语义对齐**：
//!    Python 侧非 agent 能力（工具 / 工作流 / MCP）本来就落在 P2P 继承自
//!    `AbilityManager` 的那几个表里，Rust 侧就是 `base` 的那几个表。
//!    agent 卡则只在 P2P 自己的表里（[`P2PAbilityManager::list_agent_cards`]），
//!    Python 侧同一个 `add` 会按 `isinstance` 落到 agent 分支，两边一致。
//! 3. **`register_sub_agent_card` 返回结果**：Python 返回 `None`（`add` 的返回值
//!    被丢掉），Rust 把 `AddAbilityResult` 交回调用方（重复注册的
//!    `duplicate_agent` 因此可查）。
//! 4. **`configure` 收 `Option`**：Python 的 `configure(config)` 对
//!    `ReActAgentConfig` 就应用、**其它任何对象**（含 `None`）都当无事发生。
//!    Rust 的类型系统让"其它对象"变成不可能，故签名取
//!    `Option<ReActAgentConfig>`（`None` = Python 的 `configure(None)`）——"传了个
//!    非配置对象"这一用例**不移植**（编译期事实）。
//! 5. **`create` 的非 `AgentCard` 条目校验不移植**：Python 的 `agents` 是
//!    `List[AgentCard]` 但运行期可能混进别的对象（测试里就塞了字符串），故有一圈
//!    `isinstance` 校验并抛错；Rust 的入参是 `Vec<AgentCard>`，混不进去。空列表
//!    校验照留（`AGENT_TEAM_CREATE_RUNTIME_ERROR` / 132001，Python 同码）。
//! 6. **多一个 [`SupervisorAgent::build`]**：Python 的 provider 返回具体类型，
//!    测试能白盒翻出 `_ability_manager`；Rust 的
//!    [`AgentFactory`](crate::single_agent::base::AgentFactory) 返回
//!    `Box<dyn BaseAgent>`，类型被抹掉，白盒检查无从下手。故把 `create` 的
//!    provider 体抽成公开的 [`SupervisorAgent::build`]（同一份代码，`create` 只是
//!    把它包进闭包），测试对具体实例做检查。
//! 7. **`_supervisor_instance` 无对应物**：Python 里那个字段只在 `__init__` 里被
//!    赋 `None`、再无读写（死字段），Rust 不落。
//! 8. **日志前缀固定 `[SupervisorAgent]`**：Python 记 `self.__class__.__name__`。
//!
//! 层位：第 4 层（随 `multi_agent.teams.hierarchical_msgbus`）；只用同层
//! [`CommunicableAgent`] 与 [`P2PAbilityManager`]，以及低层 `single_agent` /
//! `models` / `common`，**不**命名 `crate::runner` / `crate::duplexagent`。

use std::sync::Arc;

use async_trait::async_trait;
use futures::Stream;
use serde_json::{json, Value};

use crate::common::exception::{build_error_with_kv, BaseError, StatusCode};
use crate::models::model_request_config::{ModelClientConfig, ModelRequestConfig};
use crate::multi_agent::team_runtime::CommunicableAgent;
use crate::multi_agent::teams::hierarchical_msgbus::p2p_ability_manager::P2PAbilityManager;
use crate::session::stream::OutputSchema;
use crate::session::Session;
use crate::single_agent::ability::{AddAbilityResult, BaseAbilityManager};
use crate::single_agent::agent_callback_manager::{AgentCallback, AgentCallbackManager};
use crate::single_agent::agent_card::AgentCard;
use crate::single_agent::base::{AgentFactory, BaseAgent};
use crate::single_agent::prompt_builder::SystemPromptBuilder;
use crate::single_agent::rail::{AgentCallbackContext, AgentCallbackEvent, AgentRail};
use crate::single_agent::react_agent::ReActAgent;
use crate::single_agent::react_agent_config::ReActAgentConfig;
use crate::single_agent::skills::GitHubTree;

/// Python `create` 的 `max_iterations` 缺省（5）。
pub const DEFAULT_MAX_ITERATIONS: u32 = 5;

/// 默认 LLM 驱动的监督者（Python `SupervisorAgent`）。
pub struct SupervisorAgent {
    /// Python 多重继承里的 `ReActAgent` 一支（差异 1）：循环、提示词、回调全在这。
    inner: ReActAgent,
    /// Python 多重继承里的 `CommunicableAgent` 一支（差异 1）：绑定状态即在这里，
    /// 经 [`BaseAgent::mixin_state_mut`] 交给运行时包装器。
    comm: CommunicableAgent,
}

impl SupervisorAgent {
    /// Python `SupervisorAgent(card, config=None, max_parallel_sub_agents=10)`。
    ///
    /// 顺序照 Python：先建 ReAct agent，再（有配置就）应用配置，最后装上
    /// [`P2PAbilityManager`]。`max_parallel_sub_agents` 交给管理器时夹到 ≥ 1。
    pub fn new(
        card: AgentCard,
        config: Option<ReActAgentConfig>,
        max_parallel_sub_agents: usize,
    ) -> Self {
        let mut inner = ReActAgent::new(card);
        if let Some(config) = config {
            inner.configure(config);
        }
        let comm = CommunicableAgent::new();
        inner.set_tool_dispatch(Box::new(P2PAbilityManager::with_max_parallel_sub_agents(
            comm.clone(),
            max_parallel_sub_agents,
        )));
        Self { inner, comm }
    }

    /// 本 agent 装着的 P2P 管理器（Python 用例的白盒访问器
    /// `get_ability_manager()` 的 Rust 对应物）。
    ///
    /// 差异 2/6：Python 靠 `vars(agent)["_ability_manager"]` 或子类访问器翻出它，
    /// Rust 直接公开。
    pub fn p2p_ability_manager(&self) -> &P2PAbilityManager {
        self.dispatch()
            .expect("SupervisorAgent 的构造器一定会装上 P2PAbilityManager")
    }

    /// 差异 2/6：同上，可变版（调用方需要就地注册能力时用）。
    pub fn p2p_ability_manager_mut(&mut self) -> &mut P2PAbilityManager {
        self.dispatch_mut()
            .expect("SupervisorAgent 的构造器一定会装上 P2PAbilityManager")
    }

    /// Python `self._supervisor`（管理器持有的那份混入快照）对应的刷新口。
    ///
    /// 差异 1/2 的延续：管理器手上是 `comm` 的一份**克隆**（Python 直接把宿主
    /// `self` 交出去），而真正被运行时绑定的实例每次 `invoke` / `stream` 都会刷新
    /// ——本方法把当前实例的绑定状态推给管理器。[`BaseAgent::invoke`] /
    /// [`BaseAgent::stream`] 会自己调用，外部一般不必手动调。
    pub fn refresh_dispatch_link(&mut self) {
        bind_link(&mut self.inner, &self.comm);
    }

    /// Python `register_sub_agent_card(card)`：把子卡交给 P2P 管理器（差异 3：
    /// 顺带把 `AddAbilityResult` 交回调用方）。
    pub fn register_sub_agent_card(&mut self, card: AgentCard) -> AddAbilityResult {
        let name = card.name().to_string();
        let id = card.id().to_string();
        let result = self.p2p_ability_manager_mut().add(card);
        log::debug!("[SupervisorAgent] registered sub-agent '{name}' (id={id}) as LLM tool");
        result
    }

    /// Python `configure(config)`：是 `ReActAgentConfig` 就应用，否则（含 `None`）
    /// 什么都不做，返回 `&mut self` 支持链式（差异 4）。
    pub fn configure(&mut self, config: Option<ReActAgentConfig>) -> &mut Self {
        if let Some(config) = config {
            self.inner.configure(config);
        }
        self
    }

    /// Python `create(...)`：造一个预装了子卡的监督者，返回
    /// `(agent_card, provider)`。
    ///
    /// Python 的 `model_client_config` / `model_request_config` 是鸭子类型的对象
    /// （测试里是 `MagicMock`），Rust 取具体类型 [`ModelClientConfig`] /
    /// [`ModelRequestConfig`]；`max_iterations` / `max_parallel_sub_agents` 的
    /// Python 缺省是 [`DEFAULT_MAX_ITERATIONS`] 与 [`DEFAULT_MAX_PARALLEL_SUB_AGENTS`]
    /// （Rust 无默认参数，调用点显式给）。
    ///
    /// 差异 5：`agents` 里混进非 [`AgentCard`] 条目在 Rust 是**编译不过**，
    /// 故那一圈 `isinstance` 校验不移植；空列表校验照留，码值与 Python 同为
    /// 132001。
    pub fn create(
        agents: Vec<AgentCard>,
        model_client_config: ModelClientConfig,
        model_request_config: ModelRequestConfig,
        agent_card: AgentCard,
        system_prompt: &str,
        max_iterations: u32,
        max_parallel_sub_agents: usize,
    ) -> Result<(AgentCard, AgentFactory), BaseError> {
        if agents.is_empty() {
            return Err(create_runtime_error(
                "[SupervisorAgent.create] agents list must not be empty",
            ));
        }

        let template = vec![json!({ "role": "system", "content": system_prompt })];
        let provider_card = agent_card.clone();
        let provider: AgentFactory = Arc::new(move || {
            Box::new(SupervisorAgent::build(
                &agents,
                &model_client_config,
                &model_request_config,
                &provider_card,
                &template,
                max_iterations,
                max_parallel_sub_agents,
            ))
        });
        Ok((agent_card, provider))
    }

    /// [`SupervisorAgent::create`] 的 provider 体，抽成公开方法（差异 6）。
    pub fn build(
        agents: &[AgentCard],
        model_client_config: &ModelClientConfig,
        model_request_config: &ModelRequestConfig,
        agent_card: &AgentCard,
        prompt_template: &[Value],
        max_iterations: u32,
        max_parallel_sub_agents: usize,
    ) -> Self {
        let mut cfg = ReActAgentConfig::new();
        cfg.model_client_config = Some(model_client_config.clone());
        cfg.model_config_obj = Some(model_request_config.clone());
        cfg.configure_max_iterations(max_iterations);
        cfg.configure_prompt_template(prompt_template.to_vec());
        cfg.model_provider = model_client_config.client_provider.clone();
        cfg.api_key = model_client_config.api_key.clone();
        cfg.api_base = model_client_config.api_base.clone();
        if !model_request_config.model_name.is_empty() {
            cfg.model_name = model_request_config.model_name.clone();
        }

        let mut supervisor =
            SupervisorAgent::new(agent_card.clone(), Some(cfg), max_parallel_sub_agents);
        for card in agents {
            supervisor.register_sub_agent_card(card.clone());
            log::debug!(
                "[SupervisorAgent.create] registered sub-agent card id={}",
                card.id()
            );
        }
        log::info!(
            "[SupervisorAgent.create] supervisor id={} sub_agents={:?} \
             max_parallel_sub_agents={max_parallel_sub_agents}",
            agent_card.id(),
            agents.iter().map(AgentCard::id).collect::<Vec<_>>()
        );
        supervisor
    }

    /// 差异 2：取管理器（`None` 只在"缝被外力换掉"时出现，本类不会）。
    fn dispatch(&self) -> Option<&P2PAbilityManager> {
        self.inner
            .tool_dispatch()
            .and_then(|dispatch| dispatch.as_any().downcast_ref::<P2PAbilityManager>())
    }

    /// 差异 2：同上，可变版。
    fn dispatch_mut(&mut self) -> Option<&mut P2PAbilityManager> {
        match self.inner.tool_dispatch_mut() {
            Some(dispatch) => dispatch.as_any_mut().downcast_mut::<P2PAbilityManager>(),
            None => None,
        }
    }
}

/// 差异 1/2：把当前实例的混入绑定推给管理器手上的那份快照。
fn bind_link(inner: &mut ReActAgent, comm: &CommunicableAgent) {
    if let Some(dispatch) = inner.tool_dispatch_mut() {
        if let Some(p2p) = dispatch.as_any_mut().downcast_mut::<P2PAbilityManager>() {
            p2p.refresh_link(comm.clone());
        }
    }
}

/// Python `build_error(StatusCode.AGENT_TEAM_CREATE_RUNTIME_ERROR, error_msg=…)`
/// （码 132001；D8 的文案在 Rust 侧是 "agent group_create runtime error"）。
fn create_runtime_error(error_msg: &str) -> BaseError {
    build_error_with_kv(
        StatusCode::AgentGroupCreateRuntimeError,
        "",
        &[("error_msg", Value::from(error_msg))],
    )
}

#[async_trait]
impl BaseAgent for SupervisorAgent {
    fn card(&self) -> &AgentCard {
        self.inner.card()
    }

    /// 差异 2：Python 的 `self.ability_manager` 就是那个 P2P 管理器，其非 agent
    /// 能力表即 P2P 内部的 `base`；Rust 把 trait 的 `&BaseAbilityManager` 指到它。
    fn ability_manager(&self) -> &BaseAbilityManager {
        match self.dispatch() {
            Some(p2p) => p2p.base(),
            None => self.inner.ability_manager(),
        }
    }

    /// 差异 2：同上，可变版（工具 / 工作流的注册都落进 P2P 的 `base`）。
    fn ability_manager_mut(&mut self) -> &mut BaseAbilityManager {
        if self.dispatch().is_some() {
            return self.p2p_ability_manager_mut().base_mut();
        }
        self.inner.ability_manager_mut()
    }

    fn prompt_builder(&self) -> &SystemPromptBuilder {
        self.inner.prompt_builder()
    }

    fn prompt_builder_mut(&mut self) -> &mut SystemPromptBuilder {
        self.inner.prompt_builder_mut()
    }

    fn agent_callback_manager(&self) -> &AgentCallbackManager {
        self.inner.agent_callback_manager()
    }

    fn agent_callback_manager_mut(&mut self) -> &mut AgentCallbackManager {
        self.inner.agent_callback_manager_mut()
    }

    /// 差异 4：trait 侧的 `configure` 收 JSON（`null` = Python 的 `configure(None)`），
    /// 解出 [`ReActAgentConfig`] 后走同名固有方法。
    async fn configure(&mut self, config: Value) -> Result<(), BaseError> {
        let config = if config.is_null() {
            None
        } else {
            Some(
                serde_json::from_value::<ReActAgentConfig>(config).map_err(|error| {
                    crate::common::exception::build_error(
                        StatusCode::ConfigError,
                        format!("invalid ReActAgentConfig: {error}"),
                    )
                })?,
            )
        };
        SupervisorAgent::configure(self, config);
        Ok(())
    }

    fn get_config(&self) -> Value {
        self.inner.get_config()
    }

    fn register_skill(&mut self, skill_path: &Value) {
        self.inner.register_skill(skill_path);
    }

    async fn register_remote_skills(
        &mut self,
        skills_dir: &str,
        github_tree: &GitHubTree,
        token: Option<&str>,
    ) -> Result<(), BaseError> {
        self.inner
            .register_remote_skills(skills_dir, github_tree, token)
            .await
    }

    fn register_callback(
        &mut self,
        event: AgentCallbackEvent,
        callback: Arc<dyn AgentCallback>,
        priority: i32,
    ) {
        self.inner.register_callback(event, callback, priority);
    }

    /// 差异 2：Python 的 `registerRail`（继承自 ReActAgent）把 rail 的工具塞进
    /// `self.ability_manager`，而那是被换掉的 P2P 管理器，故工具**看得见**。
    /// Rust 的内层 `register_rail` 只会塞进内层那个（装上缝之后就闲置的）
    /// `ability_manager`，所以这里额外把同一批工具镜像进 P2P 的 `base`
    /// （保证 LLM 侧看得到）。
    async fn register_rail(&mut self, rail: Box<dyn AgentRail>) -> Result<(), BaseError> {
        let tools = rail.tools();
        self.inner.register_rail(rail).await?;
        for tool in tools {
            self.ability_manager_mut().add(tool);
        }
        Ok(())
    }

    /// 差异 2：同上，退订时从 P2P 的 `base` 摘掉 rail 的工具。
    ///
    /// 内层的摘除按**裸指针同一性**匹配（`ReActAgent::unregister_rail` 的既有
    /// 口径）；P2P `base` 里的那份镜像只能按**名字**摘——两处管理器不同、
    /// Rust 的 rail 又是裸指针身份，故这里取名字集。`BaseAbilityManager::remove`
    /// 按名删，语义与 Python 的 `remove(tool.name)` 一致。
    async fn unregister_rail(&mut self, rail: &dyn AgentRail) -> Result<(), BaseError> {
        let names: Vec<String> = rail
            .tools()
            .iter()
            .map(|card| card.name().to_string())
            .collect();
        self.inner.unregister_rail(rail).await?;
        for name in names {
            self.ability_manager_mut().remove(&name);
        }
        Ok(())
    }

    fn fire_callback_event<'a, 'b>(
        &'b self,
        event: AgentCallbackEvent,
        ctx: &'b mut AgentCallbackContext<'a>,
    ) -> std::pin::Pin<Box<dyn std::future::Future<Output = ()> + Send + 'b>>
    where
        'a: 'b,
    {
        self.inner.fire_callback_event(event, ctx)
    }

    /// 差异 1/2：先刷新管理器手上的混入快照，再交给 ReAct 循环。
    async fn invoke(
        &mut self,
        inputs: Value,
        session: Option<Session>,
    ) -> Result<Value, BaseError> {
        self.refresh_dispatch_link();
        self.inner.invoke(inputs, session).await
    }

    /// 差异 1/2：同上（快照必须在把 `inner` 交进流之前刷好）。
    fn stream(
        self: Box<Self>,
        inputs: Value,
        session: Option<Session>,
    ) -> std::pin::Pin<Box<dyn Stream<Item = OutputSchema> + Send>> {
        let mut this = self;
        this.refresh_dispatch_link();
        let SupervisorAgent { inner, .. } = *this;
        Box::new(inner).stream(inputs, session)
    }

    /// 差异 1：把内嵌的 [`CommunicableAgent`] 交给运行时绑定。
    fn mixin_state_mut(&mut self) -> Option<&mut dyn std::any::Any> {
        Some(&mut self.comm)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::multi_agent::teams::hierarchical_msgbus::p2p_ability_manager::DEFAULT_MAX_PARALLEL_SUB_AGENTS;

    use crate::multi_agent::team_runtime::CommunicableAgent;
    use crate::session::session::Session;
    use crate::single_agent::ability::AbilityManager;

    // ---- 夹具（Python `_sv_card` / `_sub_card` / `_mock_llm_configs`）----

    fn supervisor_card(id: &str) -> AgentCard {
        AgentCard::new(id, id, "supervisor agent")
    }

    fn sub_card(id: &str) -> AgentCard {
        AgentCard::new(id, id, &format!("sub-agent {id}"))
    }

    fn supervisor(id: &str) -> SupervisorAgent {
        SupervisorAgent::new(supervisor_card(id), None, DEFAULT_MAX_PARALLEL_SUB_AGENTS)
    }

    fn llm_configs() -> (ModelClientConfig, ModelRequestConfig) {
        let client = ModelClientConfig::new("openai", "test-key", "https://api.example.com");
        let request = ModelRequestConfig::new("gpt-4");
        (client, request)
    }

    fn built_supervisor(
        agents: &[AgentCard],
        max_iterations: u32,
        max_parallel: usize,
    ) -> SupervisorAgent {
        let (client, request) = llm_configs();
        SupervisorAgent::build(
            agents,
            &client,
            &request,
            &supervisor_card("sv_build"),
            &[json!({ "role": "system", "content": "sys" })],
            max_iterations,
            max_parallel,
        )
    }

    // ---- 1. __init__ / register_sub_agent_card（Python `TestSupervisorAgentInit`）----

    /// Python `test_ability_manager_is_p2p`：装上的是 P2P 管理器。
    #[test]
    fn the_dispatch_is_a_p2p_ability_manager() {
        let agent = supervisor("sv_i");
        assert!(agent.p2p_ability_manager().list_agent_cards().is_empty());
        assert!(agent.ability_manager().list_tool_info().is_empty());
    }

    /// Python `test_is_communicable_agent`：Rust 侧的"继承了 CommunicableAgent"
    /// 表现为混入出口指向一个真的 [`CommunicableAgent`]。
    #[test]
    fn it_carries_a_communicable_mixin() {
        let mut agent = supervisor("sv_comm");
        let state = agent.mixin_state_mut().expect("混入状态");
        assert!(state.downcast_mut::<CommunicableAgent>().is_some());
    }

    /// Python `test_is_react_agent`：Rust 侧"继承了 ReActAgent"表现为整条
    /// ReAct 面（配置、提示词、回调）都在内层那个 agent 上——这里用"配置回读"
    /// 作见证（只有 ReAct 面的 agent 才有一套 `ReActAgentConfig`）。
    #[test]
    fn it_is_backed_by_a_react_agent() {
        let mut agent = supervisor("sv_react");
        let mut cfg = ReActAgentConfig::new();
        cfg.configure_max_iterations(7);
        agent.configure(Some(cfg));

        assert_eq!(agent.card().id(), "sv_react");
        assert_eq!(agent.get_config()["max_iterations"], 7);
    }

    /// Python `test_register_sub_agent_card_adds_to_ability_manager`。
    #[test]
    fn registering_a_sub_agent_card_exposes_it() {
        let mut agent = supervisor("sv_r");
        let result = agent.register_sub_agent_card(sub_card("sub1"));

        assert!(result.added);
        assert_eq!(result.reason, "added_agent");
        let cards = agent.p2p_ability_manager().list_agent_cards();
        assert_eq!(cards.len(), 1);
        assert_eq!(cards[0].id(), "sub1");
        // 也让 LLM 侧看得见（P2P 的 `list_tool_info` 合并自有 agent 卡）。
        let names: Vec<String> = agent
            .p2p_ability_manager()
            .list_tool_info()
            .into_iter()
            .map(|info| info.name)
            .collect();
        assert_eq!(names, vec!["sub1"]);
    }

    /// Python `test_register_multiple_sub_agents`。
    #[test]
    fn registering_multiple_sub_agents() {
        let mut agent = supervisor("sv_multi");
        agent.register_sub_agent_card(sub_card("s2"));
        agent.register_sub_agent_card(sub_card("s1"));

        let ids: Vec<String> = agent
            .p2p_ability_manager()
            .list_agent_cards()
            .into_iter()
            .map(|card| card.id().to_string())
            .collect();
        assert_eq!(ids, vec!["s1", "s2"], "按 id 排序（P2P 差异 9）");
    }

    /// Python `test_register_sub_agent_emits_debug_log`：**不移植**——那是日志断言
    /// （patch 掉模块 logger 再看调用参数），Rust 侧要造同样的抓手得往生产代码里
    /// 塞测试钩子。该行为由上面几条用例顺带覆盖（注册真的生效），日志本身不证。

    // ---- 2. configure（Python `TestSupervisorAgentConfigure`）----

    /// Python `test_configure_react_config_returns_self`。
    #[test]
    fn configure_with_a_react_config_applies_it() {
        let mut agent = supervisor("sv_c");
        let mut cfg = ReActAgentConfig::new();
        cfg.configure_max_iterations(3);
        cfg.model_name = "m-1".to_string();

        let returned = agent.configure(Some(cfg));
        assert_eq!(returned.card().id(), "sv_c", "返回自身（可链式）");
        assert_eq!(agent.get_config()["max_iterations"], 3);
        assert_eq!(agent.get_config()["model_name"], "m-1");
    }

    /// Python `test_configure_non_react_is_noop_returns_self`：**不移植**——Rust 的
    /// 签名只收 `Option<ReActAgentConfig>`，"传了个非配置对象"编译不过（差异 4）。
    /// 走 [`BaseAgent::configure`]（JSON 入参）时，非空又解不出的值落
    /// `CONFIG_ERROR` 而不是静默无事，这是类型化入参带来的另一条已知分歧，
    /// 由 `a_non_null_payload_must_deserialize` 见证。

    /// Python `test_configure_none_is_noop_returns_self`。
    #[test]
    fn configure_with_none_is_a_noop() {
        let mut agent = supervisor("sv_none");
        let before = agent.get_config();

        let returned = agent.configure(None);
        assert_eq!(returned.card().id(), "sv_none");
        assert_eq!(agent.get_config(), before);
    }

    /// 差异 4 的见证（Rust 原生）：trait 侧的 `configure` 收 JSON，`Value::Null`
    /// 等于 Python 的 `configure(None)`（什么都不做）；非空 JSON 必须能解出配置。
    #[tokio::test]
    async fn the_trait_configure_maps_null_to_the_noop_branch() {
        let mut agent = supervisor("sv_json");
        let before = agent.get_config();

        // 具名固有方法遮蔽 trait 的同名方法，故 trait 那条要写全路径。
        BaseAgent::configure(&mut agent, Value::Null)
            .await
            .expect("null 不报错");
        assert_eq!(agent.get_config(), before);

        BaseAgent::configure(&mut agent, json!({ "max_iterations": 9 }))
            .await
            .expect("对象解得出配置");
        assert_eq!(agent.get_config()["max_iterations"], 9);

        let error = BaseAgent::configure(&mut agent, json!("not a config"))
            .await
            .err()
            .expect("字符串解不出配置");
        assert_eq!(error.status(), StatusCode::ConfigError);
    }

    // ---- 3. create（Python `TestSupervisorAgentCreate`）----

    /// Python `test_create_returns_card_and_callable_provider`。
    #[test]
    fn create_returns_the_card_and_a_provider() {
        let (client, request) = llm_configs();
        let (card, provider) = SupervisorAgent::create(
            vec![sub_card("a1")],
            client,
            request,
            supervisor_card("sv_create"),
            "You are a supervisor.",
            DEFAULT_MAX_ITERATIONS,
            DEFAULT_MAX_PARALLEL_SUB_AGENTS,
        )
        .expect("create");

        assert_eq!(card.id(), "sv_create");
        let mut instance = provider();
        assert_eq!(instance.card().id(), "sv_create");
    }

    /// Python `test_create_empty_agents_raises`。
    #[test]
    fn create_with_no_agents_is_an_error() {
        let (client, request) = llm_configs();
        let error = SupervisorAgent::create(
            Vec::new(),
            client,
            request,
            supervisor_card("sv_e"),
            "sys",
            DEFAULT_MAX_ITERATIONS,
            DEFAULT_MAX_PARALLEL_SUB_AGENTS,
        )
        .err()
        .expect("空列表必报错");

        assert_eq!(error.status(), StatusCode::AgentGroupCreateRuntimeError);
        assert!(
            error
                .message()
                .contains("[SupervisorAgent.create] agents list must not be empty"),
            "{}",
            error.message()
        );
    }

    /// Python `test_create_non_agent_card_in_list_raises`：**不移植**——Rust 的
    /// `agents: Vec<AgentCard>` 让"列表里混进别的对象"编译不过（差异 5）。

    /// Python `test_provider_returns_supervisor_agent_instance`：`AgentFactory`
    /// 返回的是类型擦除后的 `Box<dyn BaseAgent>`，"isinstance"在这里表现为
    /// 混入出口有值（普通 `ReActAgent` 的混入出口是 `None`）。
    #[test]
    fn the_provider_builds_a_supervisor_agent() {
        let (client, request) = llm_configs();
        let (_, provider) = SupervisorAgent::create(
            vec![sub_card("x1")],
            client,
            request,
            supervisor_card("sv_prov"),
            "sys",
            DEFAULT_MAX_ITERATIONS,
            DEFAULT_MAX_PARALLEL_SUB_AGENTS,
        )
        .expect("create");

        let mut instance = provider();
        assert_eq!(instance.card().id(), "sv_prov");
        assert!(instance.mixin_state_mut().is_some());
    }

    /// Python `test_provider_registers_all_sub_agents`：走 Rust 原生的具体实例缝
    /// （差异 6），因为 provider 的返回值把类型抹掉了。
    #[test]
    fn the_provider_registers_every_sub_agent() {
        let agent = built_supervisor(
            &[sub_card("x1"), sub_card("x2")],
            DEFAULT_MAX_ITERATIONS,
            DEFAULT_MAX_PARALLEL_SUB_AGENTS,
        );

        let ids: Vec<String> = agent
            .p2p_ability_manager()
            .list_agent_cards()
            .into_iter()
            .map(|card| card.id().to_string())
            .collect();
        assert_eq!(ids, vec!["x1", "x2"]);
    }

    /// Python `test_create_agent_card_id_matches_supplied_card`：Python 比的是
    /// 对象同一性（`card is sv_card`），Rust 的 `AgentCard` 不是句柄类型，比等值。
    #[test]
    fn create_returns_the_card_it_was_given() {
        let (client, request) = llm_configs();
        let supplied = supervisor_card("exact_id");
        let (card, _) = SupervisorAgent::create(
            vec![sub_card("sub")],
            client,
            request,
            supplied.clone(),
            "sys",
            DEFAULT_MAX_ITERATIONS,
            DEFAULT_MAX_PARALLEL_SUB_AGENTS,
        )
        .expect("create");

        assert_eq!(card, supplied);
    }

    /// Python `test_create_with_custom_max_iterations`：Python 只断言"不报错"，
    /// Rust 侧再进一步——配置真的落到了监督者身上。
    #[test]
    fn create_forwards_max_iterations() {
        let agent = built_supervisor(&[sub_card("sub")], 3, DEFAULT_MAX_PARALLEL_SUB_AGENTS);
        assert_eq!(agent.get_config()["max_iterations"], 3);
    }

    /// Python `test_create_with_custom_max_parallel_sub_agents`。
    #[test]
    fn create_forwards_max_parallel_sub_agents() {
        let agent = built_supervisor(&[sub_card("sub")], DEFAULT_MAX_ITERATIONS, 4);
        assert_eq!(agent.p2p_ability_manager().max_parallel_sub_agents(), 4);
    }

    // ---- 4. Rust 原生 ----

    /// 差异 2：`ability_manager()` 指到 P2P 的 `base`——`register_rail` 的镜像
    /// 工具对 LLM 可见（与 agent 卡合并），`unregister_rail` 的镜像摘除走同一条道
    /// （按名字摘，见 [`BaseAgent::unregister_rail`] 的文档）。
    #[tokio::test]
    async fn the_ability_manager_points_at_the_p2p_base() {
        let mut agent = supervisor("sv_base");

        agent
            .register_rail(Box::new(RailWithTool::new("rail_tool")))
            .await
            .expect("register rail");
        assert_eq!(
            tool_names(&agent.p2p_ability_manager().list_tool_info()),
            vec!["rail_tool"]
        );

        agent
            .unregister_rail(&RailWithTool::new("rail_tool"))
            .await
            .expect("unregister rail");
        assert!(agent.p2p_ability_manager().list_tool_info().is_empty());
    }

    /// 差异 2 的另一半：`ability_manager_mut()` 注册的工具（非 rail 路径）
    /// 与 agent 卡在 LLM 侧合并可见、按名字排序。
    #[tokio::test]
    async fn tools_and_agent_cards_are_merged_for_the_llm() {
        use crate::tools::function::LocalFunction;
        use crate::tools::tool_card::{Tool, ToolCard};

        let mut agent = supervisor("sv_merge");
        agent.register_sub_agent_card(sub_card("aa_agent"));
        let tool: Arc<dyn Tool> = Arc::new(LocalFunction::new(
            ToolCard::new("zz_tool", "zz_tool", "own tool"),
            |inputs| Ok(inputs),
        ));
        agent.ability_manager_mut().add_tool(tool);

        assert_eq!(
            tool_names(&agent.p2p_ability_manager().list_tool_info()),
            vec!["aa_agent", "zz_tool"]
        );
    }

    fn tool_names(infos: &[crate::tools::tool_info::ToolInfo]) -> Vec<&str> {
        infos.iter().map(|info| info.name.as_str()).collect()
    }

    /// 一条只会"带个工具"的 rail（`register_rail` / `unregister_rail` 的见证）。
    struct RailWithTool {
        card: crate::tools::tool_card::ToolCard,
    }

    impl RailWithTool {
        fn new(name: &str) -> Self {
            Self {
                card: crate::tools::tool_card::ToolCard::new(name, name, "echo rail tool"),
            }
        }
    }

    #[async_trait]
    impl AgentRail for RailWithTool {
        fn tools(&self) -> Vec<crate::tools::tool_card::ToolCard> {
            vec![self.card.clone()]
        }
    }
}
