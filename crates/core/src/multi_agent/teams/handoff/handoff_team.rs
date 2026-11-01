//! `HandoffTeam` — 事件驱动的顺序转手团队（M18）。
//!
//! 移植 Python `openjiuwen.core.multi_agent.teams.handoff.handoff_team`
//! （`handoff_team.py`，206 行）：把成员 agent 们用**顺序转手**串起来——
//! 派发链由消息总线上的 `container_{agent}` 主题驱动，每个成员外面套一层
//! [`ContainerAgent`]，谁交出控制权由该成员的 LLM 调 `transfer_to_{agent}` 工具
//! 决定。
//!
//! 一次 `invoke` 的形状：
//!
//! ```text
//! invoke(message)
//!   └─ standalone 会话（teams/utils）
//!        └─ run_chain：restore 协调器 → publish(HandoffRequest) 到 container_{起始 agent}
//!             └─ ContainerAgent（每个成员一个，订阅 container_{agent}）
//!                  └─ 真 agent 跑一跳 → 有转手指令则 publish 到下一家的 container_{target}
//!                        ⋯ 直到某家回报"完成" / 中断 / 链超时
//! ```
//!
//! | Python | Rust | 说明 |
//! |---|---|---|
//! | `HandoffTeam(card, config=None)` | [`HandoffTeam::new`] | 配置走 `Option` |
//! | `_lookup_coordinator(session_id)` | 私有注册表 + 闭包 | 差异 2 |
//! | `add_agent(card, provider)` | [`HandoffTeam::add_agent`] | 差异 3 |
//! | `_get_start_agent_id()` | [`HandoffTeam::start_agent_id`] | 差异 5 |
//! | `_ensure_internal_agents()` | [`HandoffTeam::ensure_internal_agents`] | 差异 4 |
//! | `_make_container_provider(...)` | 私有 `make_container_provider` | 差异 6 |
//! | `_run_chain(message, session)` | [`HandoffTeam::run_chain`] | 逐条对齐 |
//! | `invoke(message, session=None)` | `BaseTeam::invoke` | 逐条对齐 |
//! | `stream(message, session=None)` | `BaseTeam::stream` | 差异 7 |
//!
//! # 与 Python 的差异
//!
//! 1. **配置分两份存**：Python 的 `team.config` 就是 [`HandoffTeamConfig`]。
//!    Rust 的 `TeamCore` 认 [`TeamConfig`]，故本结构体另存一份完整的
//!    [`HandoffTeamConfig`]（[`HandoffTeam::handoff_config`] 取），投给 `TeamCore`
//!    的是其中 flattened 的 `base`（`BaseTeam::config()` 取的是那一份）。
//! 2. **协调器注册表用闭包而非绑定方法**：Python 的容器握着
//!    `self._lookup_coordinator`（一个绑定方法）；Rust 的
//!    [`CoordinatorLookup`](super::container_agent::CoordinatorLookup) 是
//!    `'static` 闭包，不能借团队，故注册表本体放 `Arc<StdMutex<HashMap<…>>>`，
//!    闭包只握这个 `Arc`。
//! 3. **`add_agent` 是 `async` + `Result`**：Rust 的
//!    [`TeamCore::add_agent`](crate::multi_agent::TeamCore::add_agent) 是异步的，
//!    故本覆盖也是；Python 的链式 `return self` 随 M13 的定案**不移植**。
//! 4. **`asyncio.Lock` → `tokio::sync::Mutex`（方案 §7.3）**；`_internal_agents_ready`
//!    落 [`AtomicBool`]（`ensure_internal_agents` 走 `&self`）。
//! 5. **空团队**：Python 的 `self.card.agent_cards[0]` 会抛 `IndexError`；Rust 取
//!    `""`——后续发布落到无人订阅的 `container_` 主题，表现是链超时。
//! 6. **容器工厂的 provider 取值时机**：Python 的闭包在**调用时**才
//!    `self._agent_providers[agent_id]`（缺则 `KeyError`）；Rust 的闭包必须
//!    `'static`，故注册端点时就把 [`AgentFactory`] 克隆进去，缺 provider 时在
//!    **建端点**那一步直接报错。同理端点卡在 Python 侧可能取到 `None`
//!    （`runtime.get_agent_card` 未命中），Rust 落一张按 id 合成的卡。
//! 7. **`stream` 的错误形态**：Python 的异步生成器把异常抛出；Rust 的
//!    [`BaseTeam::stream`] 只能吐 `Value`，故 `Err` 折成一帧错误帧
//!    （[`OutputSchema::error`] 的 JSON 形态）。
//! 8. **防御性解码**：会话里那两栏状态（转手历史 / 协调器快照）类型破损时，
//!    Python 会在迭代/取属性时炸掉；Rust 落"空历史 / 非快照"（即"从头起步"）。
//!
//! # M17 的 M18 须知落地
//!
//! [`TeamSessionApi`] 就是那层"薄适配"：`TeamSession` 没实现
//! [`SessionApi`](crate::session::SessionApi)（它的 `update_state` 是固有方法、
//! 返回 `()`），[`HandoffOrchestrator::save_to_session`] /
//! [`HandoffOrchestrator::restore_from_session`] 要的是 trait 对象，两边都由它
//! 桥接。
//!
//! 层位：第 4 层（随 `multi_agent.teams.handoff`）。

use std::collections::HashMap;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex as StdMutex};
use std::time::Duration;

use futures::{Stream, StreamExt};
use serde_json::{Map, Value};
use tokio::sync::Mutex as AsyncMutex;

use crate::common::exception::{build_error, build_error_with_kv, BaseError, StatusCode};
use crate::multi_agent::schema::TeamCard;
use crate::multi_agent::team::{BaseTeam, TeamCore};
use crate::multi_agent::teams::handoff::container_agent::{
    python_truthy, ContainerAgent, CoordinatorLookup,
};
use crate::multi_agent::teams::handoff::handoff_config::HandoffTeamConfig;
use crate::multi_agent::teams::handoff::handoff_orchestrator::{
    HandoffOrchestrator, COORDINATOR_STATE_KEY, HANDOFF_HISTORY_KEY,
};
use crate::multi_agent::teams::handoff::handoff_request::HandoffRequest;
use crate::multi_agent::teams::handoff::interrupt::INTERRUPT_RESULT_TYPE;
use crate::multi_agent::teams::utils::{
    with_standalone_invoke_context, with_standalone_stream_context,
};
use crate::session::stream::OutputSchema;
use crate::session::{SessionApi, TeamSession};
use crate::agent_base::agent_card::AgentCard;
use crate::agent_base::base_agent::AgentFactory;

/// [`TeamSession`] → [`SessionApi`] 的薄适配（见模块文档"**M17 的 M18 须知**"）。
///
/// `TeamSession` 的 `get_session_id` / `get_state` / `update_state` 都是固有方法
/// （`update_state` 返回 `()`），这里逐条转发，好让协调器按 trait 入口读写。
pub(crate) struct TeamSessionApi<'a>(&'a TeamSession);

impl<'a> TeamSessionApi<'a> {
    pub(crate) fn new(session: &'a TeamSession) -> Self {
        Self(session)
    }
}

impl SessionApi for TeamSessionApi<'_> {
    fn get_session_id(&self) -> &str {
        self.0.get_session_id()
    }

    fn get_state(&self, key: &str) -> Option<Value> {
        self.0.get_state(key)
    }

    fn update_state(&self, state: &HashMap<String, Value>) -> Result<(), BaseError> {
        self.0.update_state(state);
        Ok(())
    }
}

/// 内部端点 agent 的 id 前缀（Python `f"__handoff_ep_{team}_{agent}"`）。
const ENDPOINT_ID_PREFIX: &str = "__handoff_ep_";

/// 转手团队（Python `HandoffTeam`）。
pub struct HandoffTeam {
    /// 团队状态（卡 / 配置 / 运行时），Python 的 `super().__init__(card=…, config=…)`。
    core: TeamCore,
    /// 差异 1：完整的编排配置（`TeamCore` 里那份只有 flattened 的 `base`）。
    config: HandoffTeamConfig,
    /// Python `self._agent_providers`：成员 id → 产成员实例的工厂。
    agent_providers: HashMap<String, AgentFactory>,
    /// Python `self._internal_agents_ready`（差异 4：`AtomicBool`）。
    internal_agents_ready: AtomicBool,
    /// Python `self._coordinator_registry`（差异 2：`Arc` 给闭包握）。
    coordinator_registry: Arc<StdMutex<HashMap<String, Arc<HandoffOrchestrator>>>>,
    /// Python `self._init_lock`（差异 4：`tokio::sync::Mutex`）。
    init_lock: AsyncMutex<()>,
}

impl HandoffTeam {
    /// Python `HandoffTeam(card, config=None)`：不给配置就用
    /// [`HandoffTeamConfig`] 缺省值。
    pub fn new(card: TeamCard, config: Option<HandoffTeamConfig>) -> Self {
        let config = config.unwrap_or_default();
        let core = TeamCore::with_parts(card, Some(config.base.clone()), None);
        Self {
            core,
            config,
            agent_providers: HashMap::new(),
            internal_agents_ready: AtomicBool::new(false),
            coordinator_registry: Arc::new(StdMutex::new(HashMap::new())),
            init_lock: AsyncMutex::new(()),
        }
    }

    /// 差异 1：完整的 [`HandoffTeamConfig`]（Python 的 `team.config`）。
    pub fn handoff_config(&self) -> &HandoffTeamConfig {
        &self.config
    }

    /// Python `add_agent(card, provider)`：运行时里已有同名 agent 就跳过
    /// （与父类行为一致），否则登记进团队、记住 provider、把"内部端点就绪"
    /// 标志打回未就绪（成员变了就要重建端点）。
    ///
    /// 差异 3：`async` + `Result`，且不返回 `self`（链式调用随 M13 定案不移植）。
    pub async fn add_agent(
        &mut self,
        card: AgentCard,
        provider: AgentFactory,
    ) -> Result<(), BaseError> {
        if self.core.runtime().has_agent(card.id()) {
            return Ok(());
        }
        let agent_id = card.id().to_string();
        self.core.add_agent(card, provider.clone()).await?;
        self.agent_providers.insert(agent_id, provider);
        self.internal_agents_ready.store(false, Ordering::SeqCst);
        Ok(())
    }

    /// Python `_get_start_agent_id()`：配置里指定了就用它，否则用加进来的第一个。
    pub fn start_agent_id(&self) -> String {
        if let Some(card) = &self.config.handoff.start_agent {
            return card.id().to_string();
        }
        self.core
            .card()
            .agent_cards
            .first()
            .map(|card| card.id().to_string())
            .unwrap_or_default()
    }

    /// Python `_ensure_internal_agents()`：给每个成员注册一个内部端点 agent
    /// （`__handoff_ep_{team}_{agent}`）并订阅 `container_{agent}`。
    ///
    /// 幂等：先看标志、再进锁、锁内再确认一次（双检），`asyncio.Lock` →
    /// `tokio::sync::Mutex`（差异 4）。
    pub async fn ensure_internal_agents(&self) -> Result<(), BaseError> {
        if self.internal_agents_ready.load(Ordering::SeqCst) {
            return Ok(());
        }
        let _guard = self.init_lock.lock().await;
        if self.internal_agents_ready.load(Ordering::SeqCst) {
            return Ok(());
        }
        let agent_ids = self.member_ids();
        let route_graph =
            HandoffOrchestrator::build_route_graph(&agent_ids, &self.config.handoff.routes);
        log::info!(
            "[HandoffTeam:{}] initializing internal agents agents={agent_ids:?} routes={}",
            self.core.card().id(),
            if self.config.handoff.routes.is_empty() {
                "full-mesh".to_string()
            } else {
                format!("{:?}", self.config.handoff.routes)
            }
        );
        let runtime = Arc::clone(self.core.runtime());
        for agent_id in &agent_ids {
            let card = runtime.get_agent_card(agent_id);
            // Python `list(route_graph.get(agent_id, set()))`：集合序在 Python 里
            // 是不定的，Rust 侧排序以让工具注入顺序确定。
            let mut allowed_targets: Vec<String> = route_graph
                .get(agent_id)
                .map(|targets| targets.iter().cloned().collect())
                .unwrap_or_default();
            allowed_targets.sort();
            let endpoint_id = format!("{ENDPOINT_ID_PREFIX}{}_{agent_id}", self.core.card().id());
            let endpoint_card = AgentCard::new(&endpoint_id, &endpoint_id, "");
            let container_provider =
                self.make_container_provider(card, agent_id, allowed_targets.clone())?;
            runtime
                .register_agent(endpoint_card, container_provider)
                .await?;
            runtime
                .subscribe(&endpoint_id, &format!("container_{agent_id}"))
                .await?;
            log::debug!(
                "[HandoffTeam:{}] endpoint registered endpoint_id={endpoint_id:?} \
                 agent_id={agent_id:?} targets={allowed_targets:?} provider_type=agent_factory",
                self.core.card().id()
            );
        }
        log::info!(
            "[HandoffTeam:{}] internal agents ready count={}",
            self.core.card().id(),
            agent_ids.len()
        );
        self.internal_agents_ready.store(true, Ordering::SeqCst);
        Ok(())
    }

    /// Python `_run_chain(message, session)`：恢复协调器 → 把第一棒投给起始
    /// agent 的容器 → 等协调器收口（可带超时）→ 收尾（摘注册表 + 清会话残留）。
    pub async fn run_chain(
        &self,
        message: Value,
        session: Arc<TeamSession>,
    ) -> Result<Value, BaseError> {
        let session_id = session.get_session_id().to_string();
        self.ensure_internal_agents().await?;
        let coordinator = Arc::new(HandoffOrchestrator::restore_from_session(
            &TeamSessionApi::new(&session),
            self.start_agent_id(),
            &self.member_ids(),
            Some(&self.config.handoff),
        ));
        let mut history = session_history(&session);
        let is_resume = session
            .get_state(COORDINATOR_STATE_KEY)
            .map(|snapshot| python_truthy(&snapshot))
            .unwrap_or(false);
        if is_resume {
            // 续跑时把上一轮留下的"中断跳"剔掉，免得它再被当成一次已完成转手。
            history.retain(|hop| {
                hop.get("output")
                    .and_then(Value::as_object)
                    .and_then(|output| output.get("result_type"))
                    .and_then(Value::as_str)
                    != Some(INTERRUPT_RESULT_TYPE)
            });
        }
        self.register_coordinator(&session_id, Arc::clone(&coordinator));
        log::info!(
            "[HandoffTeam:{}] run_chain start session_id={session_id:?} start_agent={:?} \
             resume={is_resume} history_hops={}",
            self.core.card().id(),
            coordinator.current_agent_id(),
            history.len()
        );
        let request = HandoffRequest::with_parts(message, history, Some(Arc::clone(&session)));
        let topic_id = format!("container_{}", coordinator.current_agent_id());
        // Python 的 publish 在 try 之外：发布失败直接外抛，下面的收尾不跑（照办）。
        self.core
            .runtime()
            .publish(
                request.to_wire(),
                &topic_id,
                self.core.card().id(),
                Some(&session_id),
            )
            .await?;

        // Python `timeout = self.config.message_timeout or None`（0 即"不设超时"）。
        let timeout_secs = self.config.base.message_timeout;
        let outcome = match (timeout_secs != 0.0).then(|| Duration::from_secs_f64(timeout_secs)) {
            Some(timeout) => {
                match tokio::time::timeout(timeout, coordinator.completion().wait()).await {
                    Ok(outcome) => outcome.map_err(|error| rebuild_error(&error)),
                    Err(_elapsed) => {
                        let error_msg = format!(
                            "handoff chain timeout after {timeout_secs:?}s, team={:?}",
                            self.core.card().id()
                        );
                        log::error!("[HandoffTeam:{}] {error_msg}", self.core.card().id());
                        Err(execution_error(&error_msg))
                    }
                }
            }
            None => coordinator
                .completion()
                .wait()
                .await
                .map_err(|error| rebuild_error(&error)),
        };

        // Python `finally:` —— 摘注册表、清会话残留（超时路径同样跑到）。
        self.unregister_coordinator(&session_id);
        self.core.runtime().cleanup_session(&session_id).await;

        match outcome {
            Ok(result) => {
                log::info!(
                    "[HandoffTeam:{}] run_chain done session_id={session_id:?} hops={}",
                    self.core.card().id(),
                    coordinator.handoff_count()
                );
                Ok(result)
            }
            Err(error) => Err(error),
        }
    }

    /// 当前登记在册的协调器个数（Python `_coordinator_registry`，Rust 侧只给计数）。
    pub fn coordinator_count(&self) -> usize {
        lock_registry(&self.coordinator_registry).len()
    }

    /// 团队成员 id（Python `[c.id for c in self.card.agent_cards]`）。
    fn member_ids(&self) -> Vec<String> {
        self.core
            .card()
            .agent_cards
            .iter()
            .map(|card| card.id().to_string())
            .collect()
    }

    fn register_coordinator(&self, session_id: &str, coordinator: Arc<HandoffOrchestrator>) {
        lock_registry(&self.coordinator_registry).insert(session_id.to_string(), coordinator);
    }

    fn unregister_coordinator(&self, session_id: &str) {
        lock_registry(&self.coordinator_registry).remove(session_id);
    }

    /// Python `_make_container_provider(card, agent_id, allowed_targets)`：产一个
    /// 只在**实例化时**取 provider 的容器工厂。
    ///
    /// 差异 6：Rust 的闭包必须 `'static`，故 provider 在这里就克隆进闭包；缺
    /// provider 直接报错。首参 `card` 为 `None` 时按 id 合成一张卡。
    fn make_container_provider(
        &self,
        card: Option<AgentCard>,
        agent_id: &str,
        allowed_targets: Vec<String>,
    ) -> Result<AgentFactory, BaseError> {
        let provider = self.agent_providers.get(agent_id).cloned().ok_or_else(|| {
            execution_error(&format!(
                "no provider registered for agent {agent_id:?}; \
                     add_agent() must be called before the chain runs"
            ))
        })?;
        let registry = Arc::clone(&self.coordinator_registry);
        let coordinator_lookup: CoordinatorLookup =
            Arc::new(move |session_id: &str| lock_registry(&registry).get(session_id).cloned());
        let target_card = card.unwrap_or_else(|| AgentCard::new(agent_id, agent_id, ""));
        Ok(Arc::new(move || {
            Box::new(ContainerAgent::new(
                target_card.clone(),
                provider.clone(),
                allowed_targets.clone(),
                Some(Arc::clone(&coordinator_lookup)),
            ))
        }))
    }
}

#[async_trait::async_trait]
impl BaseTeam for HandoffTeam {
    fn core(&self) -> &TeamCore {
        &self.core
    }

    fn core_mut(&mut self) -> &mut TeamCore {
        &mut self.core
    }

    /// Python `invoke(message, session=None)`：整段 standalone 会话生命周期里跑
    /// [`Self::run_chain`]。
    async fn invoke(
        &mut self,
        message: Value,
        session: Option<Arc<TeamSession>>,
    ) -> Result<Value, BaseError> {
        let runtime = Arc::clone(self.core.runtime());
        let card = self.core.card().clone();
        let team: &HandoffTeam = self;
        with_standalone_invoke_context(&runtime, &card, &message, session, |team_session, _sid| {
            team.run_chain(message.clone(), team_session)
        })
        .await
    }

    /// Python `stream(message, session=None)`：跑同一套链，把会话流里的帧透出去。
    ///
    /// 差异 7：链本身的错误在 Python 里从异步生成器抛出；Rust 折成一帧错误帧。
    fn stream(
        self: Box<Self>,
        message: Value,
        session: Option<Arc<TeamSession>>,
    ) -> std::pin::Pin<Box<dyn Stream<Item = Value> + Send>> {
        let runtime = Arc::clone(self.core.runtime());
        let card = self.core.card().clone();
        let chain_message = message.clone();
        let frames = with_standalone_stream_context(
            runtime,
            card,
            message,
            session,
            move |team_session, _sid| async move {
                self.run_chain(chain_message, team_session)
                    .await
                    .map(|_| ())
            },
        );
        Box::pin(frames.map(|frame| match frame {
            Ok(value) => value,
            Err(error) => Value::Object(OutputSchema::error(error.message()).to_map()),
        }))
    }
}

/// 擦拭注册表（生产侧统一用"毒锁取回"的写法）。
fn lock_registry(
    registry: &Arc<StdMutex<HashMap<String, Arc<HandoffOrchestrator>>>>,
) -> std::sync::MutexGuard<'_, HashMap<String, Arc<HandoffOrchestrator>>> {
    registry
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner())
}

/// Python `session.get_state(HANDOFF_HISTORY_KEY) or []`（差异 8：非数组 → 空）。
fn session_history(session: &TeamSession) -> Vec<Map<String, Value>> {
    session
        .get_state(HANDOFF_HISTORY_KEY)
        .and_then(|value| value.as_array().cloned())
        .unwrap_or_default()
        .into_iter()
        .filter_map(|hop| hop.as_object().cloned())
        .collect()
}

/// `HandoffCompletion::wait` 交回的是 `Arc<BaseError>`（`BaseError` 不是 `Clone`），
/// 而本函数的出口类型是 `BaseError`：按 `status` + `message` 重建
/// （错误链不跨这一层，同 `runner/agent_team_bridge.rs` 的做法）。
fn rebuild_error(error: &BaseError) -> BaseError {
    build_error(error.status(), error.message())
}

/// Python `build_error(StatusCode.AGENT_TEAM_EXECUTION_ERROR, error_msg=…)`。
fn execution_error(error_msg: &str) -> BaseError {
    build_error_with_kv(
        StatusCode::AgentGroupExecutionError,
        "",
        &[("error_msg", Value::from(error_msg))],
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::atomic::AtomicUsize;
    use std::sync::Mutex as StdMutex;

    use futures::StreamExt;
    use serde_json::json;

    use crate::multi_agent::config::TeamConfig;
    use crate::multi_agent::teams::handoff::handoff_config::{HandoffConfig, HandoffTeamConfig};
    use crate::session::stream::OutputSchema;
    use crate::session::Session;
    use crate::agent_base::ability::BaseAbilityManager;
    use crate::agent_base::base_agent::BaseAgent;
    use crate::agent_base::prompt_builder::SystemPromptBuilder;
    use crate::agent_base::rail::AgentRail;

    // ---- 夹具 ----

    fn team_card(team_id: &str) -> TeamCard {
        TeamCard::new(team_id, team_id, "handoff team")
    }

    fn member_card(id: &str) -> AgentCard {
        AgentCard::new(id, id, "member agent")
    }

    /// 成员 agent 替身：记录收到的输入，恒返回一份固定结果。
    struct StubMember {
        card: AgentCard,
        ability_manager: BaseAbilityManager,
        prompt_builder: SystemPromptBuilder,
        result: Value,
        inputs: Arc<StdMutex<Vec<Value>>>,
    }

    #[async_trait::async_trait]
    impl BaseAgent for StubMember {
        fn card(&self) -> &AgentCard {
            &self.card
        }

        fn ability_manager(&self) -> &BaseAbilityManager {
            &self.ability_manager
        }

        fn ability_manager_mut(&mut self) -> &mut BaseAbilityManager {
            &mut self.ability_manager
        }

        fn prompt_builder(&self) -> &SystemPromptBuilder {
            &self.prompt_builder
        }

        fn prompt_builder_mut(&mut self) -> &mut SystemPromptBuilder {
            &mut self.prompt_builder
        }

        async fn register_rail(&mut self, _rail: Box<dyn AgentRail>) -> Result<(), BaseError> {
            Ok(())
        }

        async fn invoke(
            &mut self,
            inputs: Value,
            _session: Option<Session>,
        ) -> Result<Value, BaseError> {
            self.inputs.lock().expect("lock").push(inputs);
            Ok(self.result.clone())
        }

        fn stream(
            self: Box<Self>,
            _inputs: Value,
            _session: Option<Session>,
        ) -> std::pin::Pin<Box<dyn Stream<Item = OutputSchema> + Send>> {
            Box::pin(futures::stream::empty())
        }
    }

    /// 造一个成员：卡、工厂、以及记录它收到的输入的观测面。
    fn member(
        id: &'static str,
        result: Value,
    ) -> (AgentCard, AgentFactory, Arc<StdMutex<Vec<Value>>>) {
        let inputs = Arc::new(StdMutex::new(Vec::new()));
        let probe = Arc::clone(&inputs);
        let provider: AgentFactory = Arc::new(move || {
            Box::new(StubMember {
                card: member_card(id),
                ability_manager: BaseAbilityManager::new(),
                prompt_builder: SystemPromptBuilder::new(),
                result: result.clone(),
                inputs: Arc::clone(&probe),
            }) as Box<dyn BaseAgent>
        });
        (member_card(id), provider, inputs)
    }

    /// 建一个带成员的团队，并交回每个成员收到的输入。
    ///
    /// `Runner::global()` 要在**建团队之前**调：`TeamRuntime` 在构造期就把
    /// `multi_agent_bridge` 的执行器端口抓进字段（`team_runtime.rs` 的
    /// `MessageRouter::new`），没装端口就送不到订阅者。
    async fn team_with(
        team_id: &str,
        members: Vec<(&'static str, Value)>,
    ) -> (HandoffTeam, HashMap<String, Arc<StdMutex<Vec<Value>>>>) {
        let _ = crate::runner::Runner::global();
        let mut team = HandoffTeam::new(team_card(team_id), None);
        let mut probes = HashMap::new();
        for (id, result) in members {
            let (card, provider, inputs) = member(id, result);
            team.add_agent(card, provider).await.expect("add_agent");
            probes.insert(id.to_string(), inputs);
        }
        (team, probes)
    }

    /// 收到的输入（按调用顺序）。
    fn seen(probe: &Arc<StdMutex<Vec<Value>>>) -> Vec<Value> {
        probe.lock().expect("lock").clone()
    }

    fn config_with_timeout(seconds: f64) -> HandoffTeamConfig {
        HandoffTeamConfig {
            base: TeamConfig {
                message_timeout: seconds,
                ..TeamConfig::default()
            },
            handoff: HandoffConfig::default(),
        }
    }

    /// 给真跑的链加一道硬超时：链自身也有超时（见
    /// `a_chain_that_never_completes_times_out_and_cleans_up`），这里防的是
    /// "谁都没收口"把整个套件拖住。
    async fn within<F: std::future::Future>(future: F) -> F::Output {
        tokio::time::timeout(Duration::from_secs(10), future)
            .await
            .expect("链必须在 10s 内收口")
    }

    // ---- 1. 构造（Python `TestHandoffTeamInit`）----

    /// Python `test_card_stored`。
    #[test]
    fn the_card_is_stored() {
        let card = team_card("t1");
        let team = HandoffTeam::new(card.clone(), None);
        assert_eq!(team.core().card(), &card);
    }

    /// Python `test_default_config_is_handoff_team_config`：不给配置就是缺省配置
    /// （Rust 侧"是个 `HandoffTeamConfig`"是类型事实，故断言取值与缺省一致）。
    #[test]
    fn the_default_config_is_the_handoff_team_default() {
        let team = HandoffTeam::new(team_card("t2"), None);
        assert_eq!(team.handoff_config(), &HandoffTeamConfig::default());
    }

    /// Python `test_custom_config_stored`。
    #[test]
    fn a_custom_config_is_stored() {
        let mut config = HandoffTeamConfig::default();
        config.handoff.max_handoffs = 3;
        let team = HandoffTeam::new(team_card("t3"), Some(config.clone()));
        assert_eq!(team.handoff_config(), &config);
        assert_eq!(team.handoff_config().handoff.max_handoffs, 3);
    }

    /// Python `test_runtime_created`：团队自建了一个**可用且空**的运行时
    /// （Rust 侧类型由字段承载，故断言它的可观测状态）。
    #[test]
    fn the_team_owns_a_fresh_runtime() {
        let team = HandoffTeam::new(team_card("t4"), None);
        let runtime = team.core().runtime();
        assert!(!runtime.is_running(), "还没跑起来");
        assert_eq!(runtime.get_agent_count(), 0);
        assert!(runtime.list_agents().is_empty());
    }

    /// Python `test_internal_agents_not_ready_initially`：内部端点还没注册
    /// （`_internal_agents_ready` 是私有标志，用它的效果见证）。
    #[tokio::test]
    async fn the_internal_agents_are_not_registered_yet() {
        let (team, _probes) = team_with("t5", vec![("a", json!({}))]).await;
        let runtime = team.core().runtime();
        assert!(runtime.has_agent("a"), "成员卡本身已注册");
        assert!(
            !runtime.has_agent(&format!("{ENDPOINT_ID_PREFIX}t5_a")),
            "端点要等 run_chain / ensure_internal_agents 才注册"
        );
    }

    /// Python `test_coordinator_registry_empty_initially`。
    #[test]
    fn the_coordinator_registry_starts_empty() {
        assert_eq!(
            HandoffTeam::new(team_card("t6"), None).coordinator_count(),
            0
        );
    }

    // ---- 2. add_agent（Python `TestHandoffTeamAddAgent`）----

    /// Python `test_registers_agent_in_runtime`。
    #[tokio::test]
    async fn add_agent_registers_the_agent_in_the_runtime() {
        let (team, _probes) = team_with("t7", vec![("a", json!({}))]).await;
        assert!(team.core().runtime().has_agent("a"));
    }

    /// Python `test_duplicate_agent_no_error`：重名的第二次是空操作。
    #[tokio::test]
    async fn adding_the_same_agent_twice_is_a_no_op() {
        let (mut team, _probes) = team_with("t8", vec![("a", json!({}))]).await;
        let (card, provider, _inputs) = member("a", json!({}));
        team.add_agent(card, provider)
            .await
            .expect("重复注册不成错");
        assert_eq!(team.core().runtime().get_agent_count(), 1);
    }

    /// Python `test_add_multiple_agents_increments_count`。
    #[tokio::test]
    async fn adding_multiple_agents_counts_them_up() {
        let (team, _probes) = team_with("t9", vec![("a", json!({})), ("b", json!({}))]).await;
        assert_eq!(team.core().runtime().get_agent_count(), 2);
    }

    /// Python `test_agent_card_appears_in_team_card`。
    #[tokio::test]
    async fn the_agent_card_appears_in_the_team_card() {
        let (team, _probes) = team_with("t10", vec![("a", json!({}))]).await;
        let ids: Vec<String> = team
            .core()
            .card()
            .agent_cards
            .iter()
            .map(|card| card.id().to_string())
            .collect();
        assert_eq!(ids, vec!["a".to_string()]);
    }

    /// Python `test_add_agent_resets_internal_ready_flag`：加新成员会把"端点已就绪"
    /// 打回未就绪——见证是**下一次 `ensure_internal_agents` 真的为新成员补了端点**
    /// （标志没被复位的话那次调用会直接返回，端点不会出现）。
    #[tokio::test]
    async fn adding_an_agent_resets_the_internal_ready_flag() {
        let (mut team, _probes) = team_with("t11", vec![("a", json!({}))]).await;
        team.ensure_internal_agents().await.expect("ensure");
        let runtime = Arc::clone(team.core().runtime());
        assert!(runtime.has_agent(&format!("{ENDPOINT_ID_PREFIX}t11_a")));

        let (card, provider, _inputs) = member("b", json!({}));
        team.add_agent(card, provider).await.expect("add agent");

        team.ensure_internal_agents().await.expect("ensure again");
        assert!(
            runtime.has_agent(&format!("{ENDPOINT_ID_PREFIX}t11_b")),
            "标志复位后新成员的端点会被补上"
        );
    }

    // Python `test_returns_self` / `test_method_chaining` **不移植**：两者都断言
    // Python 链式写法下 `add_agent` 返回 `self`；Rust 的
    // [`HandoffTeam::add_agent`] 是 `async fn -> Result<(), BaseError>`
    // （`TeamCore::add_agent` 本就在 Rust 侧是异步的），链式形态随 M13 的定案不移植。

    // ---- 3. 起始 agent（Python `TestGetStartAgentId`）----

    /// Python `test_uses_configured_start_agent`：配置指定了就听配置——这里刻意让
    /// 配置里的 `a` 比 `b` **后**加入，免得"取第一个"也能蒙对。
    #[tokio::test]
    async fn the_configured_start_agent_wins() {
        let mut config = HandoffTeamConfig::default();
        config.handoff.start_agent = Some(member_card("a"));
        let _ = crate::runner::Runner::global();
        let mut team = HandoffTeam::new(team_card("t12"), Some(config));
        for id in ["b", "a"] {
            let (card, provider, _inputs) = member(id, json!({}));
            team.add_agent(card, provider).await.expect("add_agent");
        }
        assert_eq!(team.start_agent_id(), "a");
    }

    /// Python `test_defaults_to_first_added_agent`。
    #[tokio::test]
    async fn the_start_agent_defaults_to_the_first_added() {
        let (team, _probes) = team_with("t13", vec![("x", json!({})), ("y", json!({}))]).await;
        assert_eq!(team.start_agent_id(), "x");
    }

    // ---- 4. 内部端点（Python `TestEnsureInternalAgents`）----

    /// Python `test_sets_ready_flag` + `test_registers_endpoint_agents`：端点注册
    /// 且订阅了各自的 `container_{agent}` 主题——"就绪标志"的效果就是这一步真的
    /// 跑过（重复调用不再跑，见下条）。
    #[tokio::test]
    async fn the_endpoint_agents_are_registered_and_subscribed() {
        let (team, _probes) = team_with("t14", vec![("a", json!({})), ("b", json!({}))]).await;
        team.ensure_internal_agents().await.expect("ensure");
        let runtime = team.core().runtime();

        for agent_id in ["a", "b"] {
            let endpoint_id = format!("{ENDPOINT_ID_PREFIX}t14_{agent_id}");
            assert!(
                runtime.has_agent(&endpoint_id),
                "端点 {endpoint_id} 应已注册"
            );
            let subscriptions = runtime.list_subscriptions(Some(&endpoint_id));
            assert_eq!(subscriptions["agent_id"], json!(endpoint_id));
            assert_eq!(
                subscriptions["topics"],
                json!([format!("container_{agent_id}")])
            );
        }
    }

    /// Python `test_idempotent_second_call_noop`：第二次调用不再注册（agent 数与
    /// 订阅数都不变）。
    #[tokio::test]
    async fn a_second_ensure_is_a_no_op() {
        let (team, _probes) = team_with("t15", vec![("a", json!({})), ("b", json!({}))]).await;
        team.ensure_internal_agents().await.expect("ensure");
        let runtime = team.core().runtime();
        let agents = runtime.get_agent_count();
        let subscriptions = runtime.get_subscription_count();

        team.ensure_internal_agents().await.expect("ensure again");
        assert_eq!(runtime.get_agent_count(), agents);
        assert_eq!(runtime.get_subscription_count(), subscriptions);
        assert_eq!(agents, 4, "两个成员 + 两个端点");
    }

    /// Rust 原生（差异 5）：空团队不炸——起始 agent 是空串，端点一个也不注册
    /// （Python 的 `self.card.agent_cards[0]` 会抛 `IndexError`）。
    #[tokio::test]
    async fn an_empty_team_has_no_members_and_no_endpoints() {
        let (team, _probes) = team_with("t16", Vec::new()).await;
        assert_eq!(team.start_agent_id(), "");
        team.ensure_internal_agents().await.expect("ensure");
        assert_eq!(team.core().runtime().get_agent_count(), 0);
        assert_eq!(team.core().runtime().get_subscription_count(), 0);
    }

    // ---- 5. invoke（Python `TestHandoffTeamInvoke`；那侧 patch 掉 `_run_chain`
    // 断言"转交过去了"，Rust 没有猴子补丁，改跑**真链**）----

    /// Python `test_delegates_to_run_chain` + `test_returns_run_chain_result`：
    /// 一次单跳 invoke——成员真被调到、结果原样交回、收尾摘干净（协调器下榜）。
    #[tokio::test]
    async fn invoke_returns_the_chain_result() {
        let (mut team, probes) = team_with("t17", vec![("m18i1_a", json!({ "answer": 42 }))]).await;

        let result = within(team.invoke(json!("q"), None)).await.expect("invoke");
        assert_eq!(result, json!({ "answer": 42 }));
        assert_eq!(
            seen(&probes["m18i1_a"]),
            vec![json!("q")],
            "成员收到原始消息"
        );
        assert_eq!(team.coordinator_count(), 0, "收尾时协调器下榜");
    }

    /// Python `test_invoke_with_dict_message`。
    #[tokio::test]
    async fn invoke_accepts_a_dict_message() {
        let (mut team, probes) = team_with("t18", vec![("m18i2_a", json!("ok"))]).await;

        let result = within(team.invoke(json!({ "query": "hello" }), None))
            .await
            .expect("invoke");
        assert_eq!(result, json!("ok"));
        assert_eq!(seen(&probes["m18i2_a"]), vec![json!({ "query": "hello" })]);
    }

    /// Rust 原生：真链的两跳——第一家的返回值里带转手指令，协调器放行，
    /// 第二家接着跑完并把结果交回调用方。
    #[tokio::test]
    async fn a_handoff_moves_the_chain_to_the_next_member() {
        let (mut team, probes) = team_with(
            "t19",
            vec![
                (
                    "m18i3_a",
                    json!({ "__handoff_to__": "m18i3_b", "__handoff_message__": "next" }),
                ),
                ("m18i3_b", json!({ "answer": "from-b" })),
            ],
        )
        .await;

        let result = within(team.invoke(json!("start"), None))
            .await
            .expect("invoke");
        assert_eq!(result, json!({ "answer": "from-b" }));
        assert_eq!(seen(&probes["m18i3_a"]), vec![json!("start")]);
        // 第二家的入参：转手消息当 `query`，并捎上跨跳累积的转手历史
        // （`build_agent_input` 对"非空历史 + 非字典消息"的包装）。
        let second_hop = seen(&probes["m18i3_b"]);
        assert_eq!(second_hop.len(), 1);
        assert_eq!(second_hop[0]["query"], json!("next"));
        assert_eq!(
            second_hop[0]["handoff_history"],
            json!([{
                "agent": "m18i3_a",
                "output": { "__handoff_to__": "m18i3_b", "__handoff_message__": "next" },
            }])
        );
        assert_eq!(team.coordinator_count(), 0);
    }

    // ---- 6. stream（Python `TestHandoffTeamStream`）----

    /// Python `test_stream_completes_without_error`：字典消息也能把整段生命周期
    /// 跑完，帧里没有错误帧（成员的结果被转播进团队流）。
    #[tokio::test]
    async fn stream_completes_without_error() {
        let (team, _probes) = team_with("t20", vec![("m18s1_a", json!({ "out": "c" }))]).await;

        let frames = within(
            Box::new(team)
                .stream(json!({ "q": "hi" }), None)
                .collect::<Vec<_>>(),
        )
        .await;
        assert!(!frames.is_empty(), "流里应当有帧");
        for frame in &frames {
            assert!(
                frame["payload"]["result_type"] != json!("error"),
                "不该有错误帧：{frame}"
            );
        }
        assert!(
            frames
                .iter()
                .any(|frame| frame["payload"]["out"] == json!("c")),
            "成员的输出应当被转播出来：{frames:?}"
        );
    }

    /// Python `test_stream_with_string_message`：字符串消息同样把整段生命周期跑完
    /// 且不吐错误帧。本用例的成员返回的是**裸字符串**——按 Python 的转播规则
    /// （只转播字典与字典列表）它不落帧，故这里没有帧是**正确**表现。
    #[tokio::test]
    async fn stream_accepts_a_string_message() {
        let (team, _probes) = team_with("t21", vec![("m18s2_a", json!("done"))]).await;

        let frames = within(
            Box::new(team)
                .stream(json!("plain"), None)
                .collect::<Vec<_>>(),
        )
        .await;
        assert!(
            frames
                .iter()
                .all(|frame| frame["payload"]["result_type"] != json!("error")),
            "不该有错误帧：{frames:?}"
        );
        assert!(
            frames.is_empty(),
            "非字典结果不转播（Python `_invoke_target_with_stream` 同）：{frames:?}"
        );
    }

    // ---- 7. 链超时与收尾（Rust 原生：Python 侧靠 patch 或 `asyncio.wait_for`
    /// 「等没人收口的链」；这里用空团队 + 短超时让真链超时）----

    /// 空团队（起始 agent 是空串）发布的主题无人订阅，链必然超时：错误消息点明
    /// 超时与团队，**收尾照跑**（协调器下榜、会话残留清掉）。
    #[tokio::test]
    async fn a_chain_that_never_completes_times_out_and_cleans_up() {
        let _ = crate::runner::Runner::global();
        let mut team = HandoffTeam::new(team_card("t22"), Some(config_with_timeout(0.05)));

        let error = within(team.invoke(json!("q"), None))
            .await
            .expect_err("没人收口的链应当超时");
        assert!(
            error.message().contains("handoff chain timeout"),
            "错误消息应当点明超时：{}",
            error.message()
        );
        assert!(error.message().contains("t22"));
        assert_eq!(team.coordinator_count(), 0, "超时路径同样收尾");
    }
}
