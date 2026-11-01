//! `ContainerAgent` — HandoffTeam 给每个成员 agent 套的一层驱动壳（M18）。
//!
//! 移植 Python `openjiuwen.core.multi_agent.teams.handoff.container_agent`
//! （`container_agent.py`，281 行）：HandoffTeam 为**每个**成员 agent 注册一个
//! 内部端点 agent（`__handoff_ep_{team}_{agent}`），订阅 `container_{agent}` 主题；
//! 端点收到的驱动消息是 [`HandoffRequest`]，容器据此把这一跳交给真正的目标 agent，
//! 再把结果（转手指令 / 中断 / 最终答案）回报给 [`HandoffOrchestrator`]。
//!
//! | Python | Rust | 说明 |
//! |---|---|---|
//! | `ContainerAgent(CommunicableAgent, BaseAgent)` | [`ContainerAgent`] | 差异 1：字段内嵌 + `mixin_state_mut` |
//! | `ContainerAgent(target_card, target_provider, allowed_targets, coordinator_lookup=None)` | [`ContainerAgent::new`] | 同名四参 |
//! | `_get_target_agent()` | [`ContainerAgent::target_agent`] | 懒建 + 缓存，见差异 7 |
//! | `_inject_tools_once(target_agent)` | [`ContainerAgent::inject_tools_once`] | 改 `async`，见差异 4 |
//! | `_build_agent_input(inputs)` | [`ContainerAgent::build_agent_input`] | 逐条对齐 |
//! | `_strip_handoff_messages(messages)` | [`ContainerAgent::strip_handoff_messages`] | `staticmethod` → 关联函数 |
//! | `_save_context_to_team_session(agent_session, team_session)` | [`ContainerAgent::save_context_to_team_session`] | 参数换 `&SessionState`，见差异 2 |
//! | `_inject_context_history(agent_session, team_session)` | [`ContainerAgent::inject_context_history`] | 同上 |
//! | `_invoke_target_with_stream(target_agent, agent_input, team_session)` | [`ContainerAgent::invoke_target_with_stream`] | 同上 |
//! | `_save_agent_context(target_agent, agent_session)` | （未移植） | 差异 3 |
//! | `configure(config)` | `BaseAgent` 默认实现 | 差异 5 |
//! | `stream(inputs, session=None)` | `BaseAgent::stream` | 差异 6 |
//! | `invoke(inputs, session=None)` | `BaseAgent::invoke` | 差异 2 / 7 |
//! | `_handle_team_interrupt(...)` | [`ContainerAgent::handle_team_interrupt`] | 逐条对齐 |
//!
//! # 与 Python 的差异
//!
//! 1. **多重继承 → 字段内嵌 + 混入出口**：Python 的 `ContainerAgent` 继承
//!    `CommunicableAgent`（拿 `_runtime` / `_agent_id` / `publish`）**和**
//!    `BaseAgent`。Rust 里前者是字段 `communicable`，后者是 `impl BaseAgent`；
//!    运行时的 `bind_communicable` 靠
//!    [`BaseAgent::mixin_state_mut`](crate::agent_base::base_agent::BaseAgent::mixin_state_mut)
//!    拿到这个字段去绑定（与团队运行时里 `StubAgent` 的约定同一套）。为保住
//!    Python 的继承面，容器另开 [`ContainerAgent::bind_runtime`] 转发一次。
//! 2. **会话从"引用"变成"状态手柄"**：Python 把 `agent_session` 递给目标 agent 后
//!    还能继续读它（引用语义）；Rust 的
//!    [`BaseAgent::invoke`](crate::agent_base::base_agent::BaseAgent::invoke) **按值**收
//!    `Option<Session>`，且 `Session` 不是 `Clone`。故容器在交接前取一份
//!    `Arc<SessionState>` 手柄（`session/session.rs` 的 `state_handle`），交接后
//!    用它读回目标 agent 写下的 `context`——`extract_handoff_signal` 因此多一个
//!    [`extract_handoff_signal_from_state`](super::handoff_signal::extract_handoff_signal_from_state)
//!    形态。
//! 3. **`_save_agent_context` 未移植**：Python 的那一步是
//!    `context_engine.save_contexts(agent_session)`——Python 的引擎实现会把上下文
//!    **写进 session state**（`session.update_state({"context": states})`），容器
//!    随后正是靠这份状态回查转手载荷。Rust 的
//!    [`ContextEngine::save_contexts`](crate::context::ContextEngine::save_contexts)
//!    只落检查点快照、**不写会话状态**，即当前没有任何 Rust 生产者会填
//!    `session.state["context"]`；照搬这行等于注册一个恒不生效的钩子，且需要动
//!    第 4 层 `single_agent`（`BaseAgent` 加 `context_engine()` 口）。故**不移植**，
//!    容器照常读会话状态——目标是"谁往会话状态里写了什么，容器就读什么"。
//! 4. **工具注册改走 global 工具注册表**：Python 是
//!    `Runner.resource_mgr.add_tool(tool, tag=target_agent.card.id)`（模块内
//!    import Runner）；Rust 不能从 `multi_agent` 反向 name `crate::runner`（架构
//!    断言 4），故走 [`global_resource_registry::tools`](crate::global_resource_registry::tools)
//!    的 `add_tool_with_tag`——同一条注册通道，只是解掉了直接依赖。注册表不在
//!    （没起 Runner）时只记 `log::debug!` 后继续（Python 的 `Runner.resource_mgr`
//!    恒在，故那侧没有这个分支）。因写锁是异步的，`_inject_tools_once` 在 Rust
//!    侧是 `async fn`。
//! 5. **`configure` 用默认实现**：Python 的容器把 `configure(config)` 覆盖成
//!    "收下配置、返回 self"；Rust 的 [`BaseAgent::configure`](crate::agent_base::base_agent::BaseAgent::configure)
//!    默认实现就是"收下配置、`Ok(())`"，语义相同，返回值形态随 Rust 惯例。
//! 6. **`stream` 的错误形态**：Python 的 `stream` 直接 `await self.invoke(...)`，
//!    出错就从异步生成器里抛出；Rust 的 `stream` 把 `Err` 落成一帧
//!    [`OutputSchema::error`]（消费方协议里已有的错误帧），因为
//!    `Stream<Item = OutputSchema>` 没有"抛"这个位置。
//! 7. **线格式与实例缓存**：Python 的 `invoke` 用 `isinstance(inputs,
//!    HandoffRequest)` 判据、并直接读 `inputs.session`；Rust 的总线只搬 `Value`，
//!    判据换成 [`HandoffRequest::from_wire`]，团队会话按线里的
//!    `session_id` 锚点从绑定的运行时查回（查不到就是"无会话"，行为同 Python 的
//!    `session=None`）。目标实例的懒建/缓存在 Rust 侧需要"借出—放回"（`Box` 要
//!    移进 `invoke` 调用），故 [`ContainerAgent::target_agent`] 之外另有私有的
//!    `take_target` / `ensure_target`；缓存语义（失败也留在原地）与 Python 一致。
//!
//! 层位：第 4 层（随 `multi_agent.teams.handoff`）。

use std::collections::{HashMap, HashSet};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;

use async_trait::async_trait;
use futures::Stream;
use serde_json::{json, Map, Value};

use crate::common::exception::{build_error_with_kv, BaseError, StatusCode};
use crate::multi_agent::team_runtime::communicable_agent::CommunicableAgent;
use crate::multi_agent::team_runtime::team_runtime::TeamRuntime;
use crate::multi_agent::teams::handoff::handoff_orchestrator::{
    HandoffOrchestrator, HANDOFF_HISTORY_KEY,
};
use crate::multi_agent::teams::handoff::handoff_request::HandoffRequest;
use crate::multi_agent::teams::handoff::handoff_signal::{
    extract_handoff_signal_from_state, HandoffSignal, CONTEXT_STATE_KEY, DEFAULT_CONTEXT_ID,
};
use crate::multi_agent::teams::handoff::handoff_team::TeamSessionApi;
use crate::multi_agent::teams::handoff::handoff_tool::HandoffTool;
use crate::multi_agent::teams::handoff::interrupt::{
    extract_interrupt_signal, extract_interrupt_signal_from_error, flush_team_session,
    TeamInterruptSignal,
};
use crate::session::session::Session;
use crate::session::state::SessionState;
use crate::session::stream::{normalize_output_stream, OutputSchema};
use crate::session::{create_agent_session, TeamSession};
use crate::agent_base::ability::BaseAbilityManager;
use crate::agent_base::agent_card::AgentCard;
use crate::agent_base::base_agent::{AgentFactory, BaseAgent};
use crate::agent_base::prompt_builder::SystemPromptBuilder;
use crate::agent_base::rail::AgentRail;
use crate::tools::tool_card::Tool;

/// 团队会话里累积"上下文历史"的状态键（Python `_CONTEXT_HISTORY_KEY`）。
pub(crate) const CONTEXT_HISTORY_KEY: &str = "__handoff_ctx_history__";

/// 会话 id → 该会话的协调器（Python `coordinator_lookup` 回调）。
///
/// Python 存的是 `HandoffTeam._lookup_coordinator` 这个绑定方法；Rust 存一个
/// 闭包，闭包里握着团队注册表的 `Arc`（见 `HandoffTeam`）。
pub type CoordinatorLookup = Arc<dyn Fn(&str) -> Option<Arc<HandoffOrchestrator>> + Send + Sync>;

/// 驱动壳：把 HandoffTeam 投来的每一次转手都变成"调一次真 agent、回报一次协调器"。
pub struct ContainerAgent {
    /// 差异 1：Python 多重继承里的 `CommunicableAgent` 一支（运行时绑定 + publish）。
    communicable: CommunicableAgent,
    /// Python `self.card`（就是目标 agent 的卡；`super().__init__(card=target_card)`）。
    card: AgentCard,
    /// Python `self._target_provider`：产目标 agent 实例的工厂。
    target_provider: AgentFactory,
    /// Python `self._target_instance`：懒建一次、之后缓存复用。
    target_instance: Option<Box<dyn BaseAgent>>,
    /// Python `self._allowed_targets`：允许转给哪些 agent（注入工具用）。
    allowed_targets: Vec<String>,
    /// Python `self._tools_injected`：注入只做一次（`AtomicBool` 因为
    /// [`Self::inject_tools_once`] 走 `&self`）。
    tools_injected: AtomicBool,
    /// Python `self._coordinator_lookup`：按会话 id 取协调器。
    coordinator_lookup: Option<CoordinatorLookup>,
    /// Python 侧由 `BaseAgent.__init__` 带来的能力表。
    ability_manager: BaseAbilityManager,
    /// 同上（Python 侧 `BaseAgent.__init__` 带来的提示词构建器）。
    prompt_builder: SystemPromptBuilder,
}

impl ContainerAgent {
    /// Python `ContainerAgent(target_card, target_provider, allowed_targets,
    /// coordinator_lookup=None)`。
    pub fn new(
        target_card: AgentCard,
        target_provider: AgentFactory,
        allowed_targets: Vec<String>,
        coordinator_lookup: Option<CoordinatorLookup>,
    ) -> Self {
        Self {
            communicable: CommunicableAgent::new(),
            card: target_card,
            target_provider,
            target_instance: None,
            allowed_targets,
            tools_injected: AtomicBool::new(false),
            coordinator_lookup,
            ability_manager: BaseAbilityManager::new(),
            prompt_builder: SystemPromptBuilder::new(),
        }
    }

    /// 差异 1：Python 从 `CommunicableAgent` 继承来的 `bind_runtime`。
    pub fn bind_runtime(&mut self, runtime: &Arc<TeamRuntime>, agent_id: &str) {
        self.communicable.bind_runtime(runtime, agent_id);
    }

    /// 取目标 agent 实例（Python `_get_target_agent`）：懒建一次，之后复用。
    pub fn target_agent(&mut self) -> &mut dyn BaseAgent {
        self.ensure_target();
        self.target_instance
            .as_deref_mut()
            .expect("ensure_target 刚填过")
    }

    /// 目标实例是否已建（Python `self._target_instance is not None`）。
    pub fn has_target_agent(&self) -> bool {
        self.target_instance.is_some()
    }

    /// Python `_inject_tools_once(target_agent)`：给目标 agent 装上指向每个允许
    /// 目标的 [`HandoffTool`]，并把工具实例注册进全局工具表（差异 4）。
    ///
    /// 幂等：**先**置位再干活（Python 同序），故并发重入时只有第一次真的注入。
    pub async fn inject_tools_once(&self, target: &mut dyn BaseAgent) {
        if self.tools_injected.swap(true, Ordering::SeqCst) {
            return;
        }
        let target_agent_id = target.card().id().to_string();
        // Python `self._runtime`（未绑定则是 None → 描述取空串）。
        let runtime = self.communicable.runtime().ok();
        let mut allowed_targets = self.allowed_targets.clone();
        allowed_targets.sort();
        for target_id in allowed_targets {
            let description = runtime
                .as_ref()
                .and_then(|runtime| runtime.get_agent_card(&target_id))
                .map(|card| card.description().to_string())
                .unwrap_or_default();
            let tool = HandoffTool::new(&target_id, &description);
            let tool_name = tool.card().name().to_string();
            target.ability_manager_mut().add(tool.card().clone());
            // Python 这里只说"标志位保证只跑一次，故不必查重"；照办。
            match crate::global_resource_registry::tools::global() {
                Some(registry) => {
                    registry
                        .write()
                        .await
                        .add_tool_with_tag(Arc::new(tool), &target_agent_id);
                }
                None => log::debug!(
                    "[ContainerAgent:{}] no global tool registry; \
                     skipped registering '{tool_name}'",
                    self.card.id()
                ),
            }
            log::debug!(
                "[ContainerAgent:{}] injected {tool_name:?} -> {target_agent_id:?}",
                self.card.id()
            );
        }
    }

    /// Python `_build_agent_input(inputs)`：无历史时原样给；有历史时字典消息合并
    /// 一个 `handoff_history` 键、非字典消息裹成 `{query, handoff_history}`。
    pub fn build_agent_input(&self, request: &HandoffRequest) -> Value {
        let message = &request.input_message;
        if request.history.is_empty() {
            return message.clone();
        }
        match message {
            Value::Object(map) => {
                let mut merged = map.clone();
                merged.insert("handoff_history".to_string(), history_value(request));
                Value::Object(merged)
            }
            other => json!({
                "query": other,
                "handoff_history": history_value(request),
            }),
        }
    }

    /// Python `_strip_handoff_messages(messages)`（`staticmethod`）：丢掉
    /// `role == "tool"` 的消息、以及带非空 `tool_calls` 的 assistant 消息。
    ///
    /// Python 判的是 `isinstance(msg, AssistantMessage)`；Rust 的历史是纯 JSON，
    /// 故判据是"`role == "assistant"` 且 `tool_calls` 为真值"（见 [`python_truthy`]）。
    pub fn strip_handoff_messages(messages: &[Value]) -> Vec<Value> {
        messages
            .iter()
            .filter(|message| {
                let role = message.get("role").and_then(Value::as_str).unwrap_or("");
                if role == "tool" {
                    return false;
                }
                if role == "assistant" {
                    let has_tool_calls = message
                        .get("tool_calls")
                        .map(python_truthy)
                        .unwrap_or(false);
                    if has_tool_calls {
                        return false;
                    }
                }
                true
            })
            .cloned()
            .collect()
    }

    /// Python `_save_context_to_team_session(agent_session, team_session)`：把目标
    /// agent 写下的上下文消息去重后并进团队会话的 `__handoff_ctx_history__`。
    ///
    /// 差异 2：第一个参数是 [`SessionState`] 手柄（Python 直接给会话对象）。
    pub fn save_context_to_team_session(agent_state: &SessionState, team_session: &TeamSession) {
        let Some(context) = agent_state.get_global(CONTEXT_STATE_KEY) else {
            return;
        };
        // Python `if not ctx_state or not isinstance(ctx_state, dict): return`。
        if !python_truthy(&context) || !context.is_object() {
            return;
        }
        let new_messages = context
            .get(DEFAULT_CONTEXT_ID)
            .and_then(|context| context.get("messages"))
            .and_then(Value::as_array)
            .cloned()
            .unwrap_or_default();
        if new_messages.is_empty() {
            return;
        }
        let cleaned = Self::strip_handoff_messages(&new_messages);
        if cleaned.is_empty() {
            return;
        }
        // Python `team_session.get_state(KEY) or []`。
        let existing = team_session
            .get_state(CONTEXT_HISTORY_KEY)
            .and_then(|value| value.as_array().cloned())
            .unwrap_or_default();
        let existing_keys: HashSet<MessageKey> = existing.iter().map(message_key).collect();
        let to_append: Vec<Value> = cleaned
            .into_iter()
            .filter(|message| !existing_keys.contains(&message_key(message)))
            .collect();
        if to_append.is_empty() {
            return;
        }
        let appended = to_append.len();
        let mut merged = existing;
        merged.extend(to_append);
        let mut state = HashMap::new();
        state.insert(
            CONTEXT_HISTORY_KEY.to_string(),
            Value::Array(merged.clone()),
        );
        team_session.update_state(&state);
        log::debug!(
            "[ContainerAgent] saved {appended} messages to team context history \
             (total={})",
            merged.len()
        );
    }

    /// Python `_inject_context_history(agent_session, team_session)`：把团队会话里
    /// 攒下的上下文历史塞进这个子会话的 `context` 状态。
    pub fn inject_context_history(&self, agent_session: &Session, team_session: &TeamSession) {
        let Some(history_messages) = team_session.get_state(CONTEXT_HISTORY_KEY) else {
            return;
        };
        if !python_truthy(&history_messages) {
            return;
        }
        let count = history_messages.as_array().map_or(0, Vec::len);
        let mut state = HashMap::new();
        state.insert(
            CONTEXT_STATE_KEY.to_string(),
            json!({
                DEFAULT_CONTEXT_ID: {
                    "messages": history_messages,
                    "offload_messages": {},
                }
            }),
        );
        // 会话写入走 `SessionApi`（与 Python 的 `session.update_state` 同一入口）。
        crate::session::SessionApi::update_state(agent_session, &state).unwrap_or_else(|error| {
            log::warn!(
                "[ContainerAgent:{}] failed to inject context history: {}",
                self.card.id(),
                error.message()
            )
        });
        log::debug!(
            "[ContainerAgent:{}] injected {count} history messages into agent_session",
            self.card.id()
        );
    }

    /// Python `_invoke_target_with_stream(target_agent, agent_input, team_session)`：
    /// 开一个子会话、灌上下文历史、调目标 agent、把结果转播到团队流、把上下文并回
    /// 团队会话，最后从结果里认转手指令。
    pub async fn invoke_target_with_stream(
        &mut self,
        target: &mut dyn BaseAgent,
        agent_input: Value,
        team_session: &Arc<TeamSession>,
    ) -> Result<(Value, Option<HandoffSignal>), BaseError> {
        let agent_session = team_session.create_agent_session(Some(target.card().id()));
        self.inject_context_history(&agent_session, team_session);
        let agent_state = agent_session.state_handle();
        let result = target.invoke(agent_input, Some(agent_session)).await?;
        relay_result_to_stream(team_session, &result).await?;
        Self::save_context_to_team_session(&agent_state, team_session);
        let signal = extract_handoff_signal_from_state(&result, Some(&agent_state));
        Ok((result, signal))
    }

    /// Python `invoke(inputs, session=None)` 的主干。
    pub async fn invoke_request(&mut self, request: &HandoffRequest) -> Result<Value, BaseError> {
        let session_id = request.session_id();
        let coordinator = self
            .coordinator_lookup
            .as_ref()
            .and_then(|lookup| lookup(&session_id));
        let Some(coordinator) = coordinator else {
            let error_msg = if session_id.is_empty() {
                "ContainerAgent invoked without a HandoffTeam session (session_id is empty)"
                    .to_string()
            } else {
                format!(
                    "coordinator not found for session_id={session_id:?}; session may have \
                     already ended or never been registered"
                )
            };
            log::error!("[ContainerAgent:{}] {error_msg}", self.card.id());
            return Err(execution_error(&error_msg));
        };

        let mut history = request.history.clone();

        let (result, signal, interrupt_signal) = match self.run_target(request).await {
            Ok((agent_id, target_result, target_signal)) => {
                // Python `history.append({"agent": ..., "output": result})`。
                history.push(hop(&agent_id, &target_result));
                let interrupt_signal = extract_interrupt_signal(Some(&target_result), None);
                (target_result, target_signal, interrupt_signal)
            }
            Err(error) => {
                // M17 定形的 catch 点：中断挂在 `BaseError` 的 cause 链上。
                let Some(interrupt_signal) = extract_interrupt_signal_from_error(&error) else {
                    let error_msg = format!(
                        "agent execution error in {:?}: {}",
                        self.card.id(),
                        error.message()
                    );
                    log::error!("[ContainerAgent:{}] {error_msg}", self.card.id());
                    coordinator.error(execution_error(&error_msg));
                    return Ok(empty_object());
                };
                // 这一路只走中断：`result` / `signal` 不再被读（Python 侧那两个
                // 名字也停在 `None` 上）。
                (empty_object(), None, Some(interrupt_signal))
            }
        };

        if let Some(interrupt_signal) = interrupt_signal {
            self.handle_team_interrupt(interrupt_signal, &coordinator, history, request)
                .await;
            return Ok(empty_object());
        }

        match signal {
            None => {
                log::info!(
                    "[ContainerAgent:{}] completing session_id={session_id:?} resolved_agent={:?}",
                    self.card.id(),
                    self.card.id()
                );
                coordinator.complete(result);
            }
            Some(signal) => {
                let allowed = coordinator
                    .request_handoff(&signal.target, signal.reason.as_deref())
                    .await;
                if allowed {
                    log::info!(
                        "[ContainerAgent:{}] handoff approved session_id={session_id:?} \
                         from={:?} to={:?}",
                        self.card.id(),
                        self.card.id(),
                        signal.target
                    );
                    // Python `signal.message or inputs.input_message`（空串按假值看待，
                    // 而 M15 的提取已把空串折成 None）。
                    let next_input = signal
                        .message
                        .clone()
                        .map(Value::from)
                        .unwrap_or_else(|| request.input_message.clone());
                    let next_request =
                        HandoffRequest::with_parts(next_input, history, request.session.clone());
                    self.communicable
                        .publish(
                            next_request.to_wire(),
                            &format!("container_{}", signal.target),
                            Some(&session_id),
                        )
                        .await?;
                } else {
                    log::info!(
                        "[ContainerAgent:{}] handoff blocked session_id={session_id:?} \
                         target={:?} completing with current result",
                        self.card.id(),
                        signal.target
                    );
                    coordinator.complete(result);
                }
            }
        }
        Ok(empty_object())
    }

    /// Python `_handle_team_interrupt(signal, coordinator, history, inputs)`：中断时
    /// 存协调器状态与转手历史、刷团队会话，然后把中断载荷交给协调器收尾。
    pub async fn handle_team_interrupt(
        &self,
        signal: TeamInterruptSignal,
        coordinator: &HandoffOrchestrator,
        history: Vec<Map<String, Value>>,
        request: &HandoffRequest,
    ) {
        if let Some(session) = request.session.as_ref() {
            coordinator.save_to_session(&TeamSessionApi::new(session));
            let mut state = HashMap::new();
            state.insert(
                HANDOFF_HISTORY_KEY.to_string(),
                Value::Array(history.iter().cloned().map(Value::Object).collect()),
            );
            session.update_state(&state);
            flush_team_session(Some(session.as_ref())).await;
        }
        coordinator.complete(signal.result);
    }

    /// 跑一次目标 agent，回来时把实例放回缓存（Python 的异常路径同样保留缓存）。
    async fn run_target(
        &mut self,
        request: &HandoffRequest,
    ) -> Result<(String, Value, Option<HandoffSignal>), BaseError> {
        let mut target = self.take_target();
        let outcome = self.run_target_inner(target.as_mut(), request).await;
        self.target_instance = Some(target);
        outcome
    }

    async fn run_target_inner(
        &mut self,
        target: &mut dyn BaseAgent,
        request: &HandoffRequest,
    ) -> Result<(String, Value, Option<HandoffSignal>), BaseError> {
        self.inject_tools_once(target).await;
        let agent_input = self.build_agent_input(request);
        let session_id = request.session_id();
        log::info!(
            "[ContainerAgent:{}] invoking session_id={session_id:?} resolved_agent={:?} \
             provider_type=agent_factory hop={} streaming={}",
            self.card.id(),
            target.card().id(),
            request.history.len(),
            request.session.is_some()
        );
        let (result, signal) = match request.session.as_ref() {
            Some(team_session) => {
                self.invoke_target_with_stream(target, agent_input, team_session)
                    .await?
            }
            None => {
                // Python `create_agent_session(session_id=session_id or None, card=...)`。
                let agent_session = create_agent_session(
                    Some(session_id.as_str()).filter(|session_id| !session_id.is_empty()),
                    Some(target.card().id()),
                );
                let agent_state = agent_session.state_handle();
                let result = target.invoke(agent_input, Some(agent_session)).await?;
                let signal = extract_handoff_signal_from_state(&result, Some(&agent_state));
                (result, signal)
            }
        };
        Ok((target.card().id().to_string(), result, signal))
    }

    fn ensure_target(&mut self) {
        if self.target_instance.is_none() {
            self.target_instance = Some((self.target_provider)());
        }
    }

    /// 把缓存的目标实例取出来（用完 [`Self::run_target`] 放回）。
    fn take_target(&mut self) -> Box<dyn BaseAgent> {
        self.ensure_target();
        self.target_instance.take().expect("ensure_target 刚填过")
    }
}

#[async_trait]
impl BaseAgent for ContainerAgent {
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

    /// Python 的容器没有自己的 rail，继承 `BaseAgent` 的空实现。
    async fn register_rail(&mut self, _rail: Box<dyn AgentRail>) -> Result<(), BaseError> {
        Ok(())
    }

    /// Python `invoke(inputs, session=None)`：不是 [`HandoffRequest`] 就给空字典。
    ///
    /// 差异 7：判据是线格式（`from_wire`），会话从线里的 `session_id` 锚点查回。
    async fn invoke(
        &mut self,
        inputs: Value,
        _session: Option<Session>,
    ) -> Result<Value, BaseError> {
        let Some(mut request) = HandoffRequest::from_wire(&inputs) else {
            return Ok(empty_object());
        };
        if let Some(wire_session_id) = HandoffRequest::wire_session_id(&inputs) {
            if let Ok(runtime) = self.communicable.runtime() {
                request.session = runtime.get_team_session(Some(wire_session_id));
            }
        }
        self.invoke_request(&request).await
    }

    /// Python `stream(inputs, session=None, **kwargs)`：调一次 `invoke`、吐一帧。
    fn stream(
        self: Box<Self>,
        inputs: Value,
        session: Option<Session>,
    ) -> std::pin::Pin<Box<dyn Stream<Item = OutputSchema> + Send>> {
        Box::pin(async_stream::stream! {
            let mut this = self;
            match this.invoke(inputs, session).await {
                Ok(value) => yield normalize_output_stream(value),
                // 差异 6：Python 从这里抛出，Rust 落一帧错误帧。
                Err(error) => yield OutputSchema::error(error.message()),
            }
        })
    }

    /// 差异 1：把内嵌的 [`CommunicableAgent`] 交给运行时绑定（`bind_communicable`
    /// 那一侧 `downcast_mut` 回具体类型）。
    fn mixin_state_mut(&mut self) -> Option<&mut dyn std::any::Any> {
        Some(&mut self.communicable)
    }
}

/// 历史一跳：`{"agent": <id>, "output": <结果>}`。
fn hop(agent_id: &str, output: &Value) -> Map<String, Value> {
    match json!({ "agent": agent_id, "output": output }) {
        Value::Object(map) => map,
        _ => Map::new(),
    }
}

/// `handoff_history` 那一栏的 JSON 形态（Python 的 `list[dict]`）。
fn history_value(request: &HandoffRequest) -> Value {
    Value::Array(request.history.iter().cloned().map(Value::Object).collect())
}

/// Python 的"真值"判据：`None` / `False` / `0` / `""` / `[]` / `{}` 为假。
///
/// 与 `handoff_team.rs` 共用（`is_resume` 那处也按 Python 的 `bool(...)` 取真值）。
pub(crate) fn python_truthy(value: &Value) -> bool {
    match value {
        Value::Null => false,
        Value::Bool(flag) => *flag,
        Value::Number(number) => number.as_f64().map_or(true, |number| number != 0.0),
        Value::String(text) => !text.is_empty(),
        Value::Array(items) => !items.is_empty(),
        Value::Object(map) => !map.is_empty(),
    }
}

/// 去重键（Python `_msg_key`）：`(role, str(content), str(tool_calls), tool_call_id)`。
///
/// Python 的 `str(...)` 是对象的 repr；Rust 侧历史是 JSON，故取 JSON 文本（缺键为
/// 空串）。两侧都只用它做集合去重，等价性在"同一份历史逐条一致"这个前提上成立。
type MessageKey = (String, String, String, String);

fn message_key(message: &Value) -> MessageKey {
    (
        text_of(message.get("role")),
        value_key(message.get("content")),
        value_key(message.get("tool_calls")),
        text_of(message.get("tool_call_id")),
    )
}

fn text_of(value: Option<&Value>) -> String {
    value
        .and_then(Value::as_str)
        .unwrap_or_default()
        .to_string()
}

fn value_key(value: Option<&Value>) -> String {
    value.map_or_else(String::new, |value| value.to_string())
}

/// Python `_invoke_target_with_stream` 里的转播：字典结果整条写、列表结果逐条写
/// （只写字典条目）、别的类型不写。团队流写失败折成 [`BaseError`]。
async fn relay_result_to_stream(
    team_session: &Arc<TeamSession>,
    result: &Value,
) -> Result<(), BaseError> {
    match result {
        Value::Object(_) => {
            team_session
                .write_stream(result.clone())
                .await
                .map_err(stream_write_error)?;
        }
        Value::Array(items) => {
            for item in items {
                if item.is_object() {
                    team_session
                        .write_stream(item.clone())
                        .await
                        .map_err(stream_write_error)?;
                }
            }
        }
        _ => {}
    }
    Ok(())
}

fn stream_write_error(error: String) -> BaseError {
    build_error_with_kv(
        StatusCode::AgentGroupExecutionError,
        "",
        &[("error_msg", Value::from(error))],
    )
}

fn empty_object() -> Value {
    Value::Object(Map::new())
}

/// Python `build_error(StatusCode.AGENT_TEAM_EXECUTION_ERROR, error_msg=...)`。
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

    use crate::common::exception::build_error_with_cause;
    use crate::multi_agent::schema::TeamCard;
    use crate::multi_agent::teams::handoff::handoff_orchestrator::HandoffOutcome;
    use crate::multi_agent::teams::utils::make_team_session;
    use crate::session::{AgentInterrupt, SessionApi};

    fn card(id: &str) -> AgentCard {
        AgentCard::new(id, id, "container test agent")
    }

    fn team_card() -> TeamCard {
        TeamCard::new("m18_container", "M18 Container", "container test team")
    }

    // ---- 夹具：目标 agent 替身 ----

    /// 目标 agent 的脚本化行为（Python 用例里的 `AsyncMock(side_effect=…)`）。
    #[derive(Clone)]
    enum Behavior {
        /// `mock.invoke = AsyncMock(return_value=…)`。
        Return(Value),
        /// `side_effect=RuntimeError("crash")`。
        Fail(String),
        /// Rust 原生：错误带类型化中断（M17 定形的 cause 链约定）。
        FailWithInterrupt(String),
        /// 先往收到的子会话状态里写 `context`，再返回结果——差异 2 / 3 的见证面
        /// （Python 侧由 `_save_agent_context` 写，Rust 侧由目标自己写）。
        WriteContextThenReturn { context: Value, result: Value },
    }

    /// 替身的观测面：目标收到的输入、它被调用时看到的能力表、provider 被调的次数。
    #[derive(Clone, Default)]
    struct StubProbe {
        inputs: Arc<StdMutex<Vec<Value>>>,
        tools: Arc<StdMutex<Vec<Vec<String>>>>,
        calls: Arc<AtomicUsize>,
    }

    impl StubProbe {
        fn inputs(&self) -> Vec<Value> {
            self.inputs.lock().expect("lock").clone()
        }

        /// 每次 `invoke` 时目标能力表里的工具名（注入发生在 `invoke` 之前）。
        fn tools(&self) -> Vec<Vec<String>> {
            self.tools.lock().expect("lock").clone()
        }

        fn calls(&self) -> usize {
            self.calls.load(Ordering::SeqCst)
        }
    }

    /// 目标 agent 替身（`MagicMock(card=…, invoke=…)` 的 Rust 形态）。
    struct StubTarget {
        card: AgentCard,
        ability_manager: BaseAbilityManager,
        prompt_builder: SystemPromptBuilder,
        behavior: Behavior,
        probe: StubProbe,
    }

    impl StubTarget {
        fn new(behavior: Behavior, probe: StubProbe) -> Self {
            Self {
                card: card("a"),
                ability_manager: BaseAbilityManager::new(),
                prompt_builder: SystemPromptBuilder::new(),
                behavior,
                probe,
            }
        }
    }

    #[async_trait]
    impl BaseAgent for StubTarget {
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
            session: Option<Session>,
        ) -> Result<Value, BaseError> {
            self.probe.inputs.lock().expect("lock").push(inputs);
            self.probe.tools.lock().expect("lock").push(
                self.ability_manager
                    .list()
                    .into_iter()
                    .cloned()
                    .collect::<Vec<String>>(),
            );
            match self.behavior.clone() {
                Behavior::Return(result) => Ok(result),
                Behavior::Fail(message) => Err(execution_error(&message)),
                Behavior::FailWithInterrupt(message) => Err(build_error_with_cause(
                    StatusCode::SessionError,
                    message,
                    AgentInterrupt::with_message("needs input"),
                )),
                Behavior::WriteContextThenReturn { context, result } => {
                    let session = session.as_ref().expect("目标 agent 应当收到子会话");
                    let mut state = HashMap::new();
                    state.insert(CONTEXT_STATE_KEY.to_string(), context);
                    SessionApi::update_state(session, &state).expect("update_state");
                    Ok(result)
                }
            }
        }

        fn stream(
            self: Box<Self>,
            _inputs: Value,
            _session: Option<Session>,
        ) -> std::pin::Pin<Box<dyn Stream<Item = OutputSchema> + Send>> {
            Box::pin(futures::stream::empty())
        }
    }

    /// 造一个产 [`StubTarget`] 的工厂，并交回它的观测面。
    fn stub(behavior: Behavior) -> (AgentFactory, StubProbe) {
        let probe = StubProbe::default();
        let factory_probe = probe.clone();
        let provider: AgentFactory = Arc::new(move || {
            factory_probe.calls.fetch_add(1, Ordering::SeqCst);
            Box::new(StubTarget::new(behavior.clone(), factory_probe.clone())) as Box<dyn BaseAgent>
        });
        (provider, probe)
    }

    /// 真协调器（Python 用例里那个 `MagicMock` 的替身；`Arc` 与容器共用一份，
    /// 故终局可从用例这一侧读到）。
    fn coordinator(start: &str, registered: &[&str]) -> Arc<HandoffOrchestrator> {
        Arc::new(HandoffOrchestrator::new(start, registered, None))
    }

    fn lookup(coordinator: &Arc<HandoffOrchestrator>) -> Option<CoordinatorLookup> {
        let coordinator = Arc::clone(coordinator);
        Some(Arc::new(move |_session_id: &str| {
            Some(Arc::clone(&coordinator))
        }))
    }

    /// 协调器的终局必须是"完成"，交回那份结果（Python
    /// `complete.assert_awaited_once_with(...)` 的替身）。
    fn completed(coordinator: &Arc<HandoffOrchestrator>) -> Value {
        match coordinator
            .completion()
            .outcome()
            .expect("协调器必须已有终局")
        {
            HandoffOutcome::Completed(value) => value,
            HandoffOutcome::Failed(error) => {
                panic!("应当是完成终局，实际失败：{}", error.message())
            }
        }
    }

    /// 协调器的终局必须是"失败"，交回错误消息（Python `error.assert_awaited_once()`）。
    fn failed(coordinator: &Arc<HandoffOrchestrator>) -> String {
        match coordinator
            .completion()
            .outcome()
            .expect("协调器必须已有终局")
        {
            HandoffOutcome::Failed(error) => error.message().to_string(),
            HandoffOutcome::Completed(value) => panic!("应当是失败终局，实际完成：{value}"),
        }
    }

    /// 造一份 `HandoffRequest` 的线格式（容器 `invoke` 的入参）。
    fn wire(input_message: Value) -> Value {
        HandoffRequest::new(input_message).to_wire()
    }

    /// 历史一跳（Python `{"agent": …, "output": {}}`）。
    fn hop(agent_id: &str) -> Map<String, Value> {
        match json!({ "agent": agent_id, "output": {} }) {
            Value::Object(map) => map,
            _ => Map::new(),
        }
    }

    // ---- 1. build_agent_input（Python `TestBuildAgentInput`）----

    /// Python `test_no_history_returns_raw_message` +
    /// `test_no_history_dict_returned_as_is`（后者的分支与前者是同一条——历史为空
    /// 时消息类型根本不参与判断，故合为一条、两种类型一起断言）。
    #[test]
    fn a_message_without_history_is_passed_through_verbatim() {
        let (provider, _probe) = stub(Behavior::Return(json!({})));
        let container = ContainerAgent::new(card("a"), provider, Vec::new(), None);

        assert_eq!(
            container.build_agent_input(&HandoffRequest::new(json!("hello"))),
            json!("hello")
        );
        assert_eq!(
            container.build_agent_input(&HandoffRequest::new(json!({ "query": "q" }))),
            json!({ "query": "q" })
        );
    }

    /// Python `test_dict_message_with_history_merged`。
    #[test]
    fn a_dict_message_with_history_is_merged() {
        let (provider, _probe) = stub(Behavior::Return(json!({})));
        let container = ContainerAgent::new(card("a"), provider, Vec::new(), None);
        let request = HandoffRequest::new(json!({ "query": "q" })).with_history(vec![hop("a")]);

        let result = container.build_agent_input(&request);
        assert_eq!(result["query"], json!("q"));
        assert_eq!(
            result["handoff_history"],
            json!([{ "agent": "a", "output": {} }])
        );
    }

    /// Python `test_string_message_with_history_wrapped`。
    #[test]
    fn a_string_message_with_history_is_wrapped() {
        let (provider, _probe) = stub(Behavior::Return(json!({})));
        let container = ContainerAgent::new(card("a"), provider, Vec::new(), None);
        let request = HandoffRequest::new(json!("hello")).with_history(vec![hop("a")]);

        let result = container.build_agent_input(&request);
        assert_eq!(result["query"], json!("hello"));
        assert_eq!(
            result["handoff_history"],
            json!([{ "agent": "a", "output": {} }])
        );
    }

    /// Python `test_history_list_passed_through`：历史逐条原样透传。
    #[test]
    fn the_history_list_is_passed_through_verbatim() {
        let (provider, _probe) = stub(Behavior::Return(json!({})));
        let container = ContainerAgent::new(card("a"), provider, Vec::new(), None);
        let history = vec![hop("a"), hop("b")];
        let request = HandoffRequest::new(json!("x")).with_history(history.clone());

        let result = container.build_agent_input(&request);
        assert_eq!(
            result["handoff_history"],
            json!([
                { "agent": "a", "output": {} },
                { "agent": "b", "output": {} }
            ])
        );
    }

    // ---- 2. strip_handoff_messages（Python `TestStripHandoffMessages`）----

    fn user_message(text: &str) -> Value {
        json!({ "role": "user", "content": text })
    }

    fn assistant_message(text: &str, tool_calls: Option<Value>) -> Value {
        match tool_calls {
            Some(tool_calls) => json!({
                "role": "assistant",
                "content": text,
                "tool_calls": tool_calls,
            }),
            None => json!({ "role": "assistant", "content": text }),
        }
    }

    /// Python `test_tool_messages_removed`。
    #[test]
    fn tool_messages_are_dropped() {
        let messages = vec![
            user_message("hi"),
            json!({ "role": "tool", "content": "t", "tool_call_id": "1" }),
        ];
        let cleaned = ContainerAgent::strip_handoff_messages(&messages);
        assert_eq!(cleaned, vec![user_message("hi")]);
    }

    /// Python `test_assistant_with_tool_calls_removed`：真值 `tool_calls` 一律丢弃
    /// （`["…"]` 与非空对象都算真值，见 [`python_truthy`]）。
    #[test]
    fn assistant_messages_with_tool_calls_are_dropped() {
        assert!(ContainerAgent::strip_handoff_messages(&[assistant_message(
            "calling",
            Some(json!([{ "id": "1" }]))
        )])
        .is_empty());
        assert!(ContainerAgent::strip_handoff_messages(&[assistant_message(
            "calling",
            Some(json!({ "id": "1" }))
        )])
        .is_empty());
    }

    /// Python `test_assistant_without_tool_calls_kept`：空列表 / 缺键都算假值，
    /// 且留下的是**原样**那条（不剥键）。
    #[test]
    fn assistant_messages_without_tool_calls_are_kept() {
        let empty_tool_calls = assistant_message("answer", Some(json!([])));
        assert_eq!(
            ContainerAgent::strip_handoff_messages(&[empty_tool_calls.clone()]),
            vec![empty_tool_calls]
        );

        let without_key = assistant_message("answer", None);
        assert_eq!(
            ContainerAgent::strip_handoff_messages(&[without_key.clone()]),
            vec![without_key]
        );
    }

    /// Python `test_user_messages_kept`。
    #[test]
    fn user_messages_are_kept() {
        assert_eq!(
            ContainerAgent::strip_handoff_messages(&[user_message("hi")]),
            vec![user_message("hi")]
        );
    }

    /// Python `test_empty_list_returns_empty`。
    #[test]
    fn an_empty_message_list_stays_empty() {
        assert!(ContainerAgent::strip_handoff_messages(&[]).is_empty());
    }

    // Python `test_is_static_method` **不移植**：它断言
    // `ContainerAgent.__dict__["_strip_handoff_messages"]` 是 `staticmethod`
    // 包装物——反射检查"函数定义形态"本身。Rust 的
    // [`ContainerAgent::strip_handoff_messages`] 是不带 `self` 的关联函数，
    // 这一点由签名承载，运行期没有可断言的等价物。

    // ---- 3. target_agent（Python `TestGetTargetAgent`）----

    /// Python `test_provider_called_on_first_access`。
    #[test]
    fn the_target_provider_is_called_on_the_first_access() {
        let (provider, probe) = stub(Behavior::Return(json!({})));
        let mut container = ContainerAgent::new(card("a"), provider, Vec::new(), None);

        assert_eq!(probe.calls(), 0, "建容器时不建目标实例");
        assert!(!container.has_target_agent());
        assert_eq!(container.target_agent().card().id(), "a");
        assert_eq!(probe.calls(), 1);
        assert!(container.has_target_agent());
    }

    /// Python `test_provider_called_only_once`。
    #[test]
    fn the_target_provider_is_called_only_once() {
        let (provider, probe) = stub(Behavior::Return(json!({})));
        let mut container = ContainerAgent::new(card("a"), provider, Vec::new(), None);

        for _ in 0..3 {
            container.target_agent();
        }
        assert_eq!(probe.calls(), 1, "缓存命中，工厂只跑一次");
    }

    /// Python `test_same_instance_returned`：借第一次拿到的手柄改能力表，第二次
    /// 访问能看见——两次是同一个实例。
    #[test]
    fn the_same_target_instance_is_returned() {
        let (provider, _probe) = stub(Behavior::Return(json!({})));
        let mut container = ContainerAgent::new(card("a"), provider, Vec::new(), None);

        container
            .target_agent()
            .ability_manager_mut()
            .add_agent(card("probe"));
        assert!(container
            .target_agent()
            .ability_manager()
            .get_ability("probe")
            .is_some());
    }

    // ---- 4. invoke（Python `TestContainerAgentInvoke`）----

    /// Python `test_returns_empty_for_non_handoff_request`。
    #[tokio::test]
    async fn a_non_handoff_input_returns_an_empty_object() {
        let (provider, probe) = stub(Behavior::Return(json!({})));
        let mut container = ContainerAgent::new(card("a"), provider, Vec::new(), None);

        assert_eq!(
            container
                .invoke(json!("not a request"), None)
                .await
                .expect("非转手请求不成错"),
            json!({})
        );
        assert!(probe.inputs().is_empty(), "目标 agent 不该被调到");
    }

    /// Python `test_raises_when_no_coordinator_empty_session`。
    #[tokio::test]
    async fn a_missing_coordinator_with_an_empty_session_id_is_an_error() {
        let (provider, _probe) = stub(Behavior::Return(json!({})));
        let no_coordinator: CoordinatorLookup = Arc::new(|_session_id: &str| None);
        let mut container =
            ContainerAgent::new(card("a"), provider, Vec::new(), Some(no_coordinator));

        let error = container
            .invoke(wire(json!("hi")), None)
            .await
            .expect_err("无协调器就该报错");
        assert_eq!(error.status(), StatusCode::AgentGroupExecutionError);
        assert!(
            error.message().contains("without a HandoffTeam session"),
            "错误消息应当点明缺会话：{}",
            error.message()
        );
    }

    /// Python `test_completes_with_agent_result` +
    /// `test_invoke_returns_empty_dict`（后者的断言——`invoke` 交空字典——就是
    /// 前者的返回值断言，同一次调用同一条判据，故合并）。
    #[tokio::test]
    async fn the_agent_result_completes_the_coordinator() {
        let (provider, probe) = stub(Behavior::Return(json!({ "answer": "done" })));
        let coordinator = coordinator("a", &["a"]);
        let mut container =
            ContainerAgent::new(card("a"), provider, Vec::new(), lookup(&coordinator));

        assert_eq!(
            container
                .invoke(wire(json!("hi")), None)
                .await
                .expect("invoke"),
            json!({})
        );
        assert_eq!(completed(&coordinator), json!({ "answer": "done" }));
        assert_eq!(probe.inputs(), vec![json!("hi")], "目标收到的是原始消息");
    }

    /// Python `test_error_called_on_agent_exception`：普通异常 → 协调器收失败，
    /// 容器照常交空字典（Python 侧没有可外抛的位置）。
    #[tokio::test]
    async fn an_agent_failure_is_reported_to_the_coordinator() {
        let (provider, _probe) = stub(Behavior::Fail("crash".to_string()));
        let coordinator = coordinator("a", &["a"]);
        let mut container =
            ContainerAgent::new(card("a"), provider, Vec::new(), lookup(&coordinator));

        assert_eq!(
            container
                .invoke(wire(json!("hi")), None)
                .await
                .expect("invoke"),
            json!({})
        );
        let message = failed(&coordinator);
        assert!(
            message.contains("agent execution error in") && message.contains("crash"),
            "错误消息应当带上目标与原因：{message}"
        );
    }

    /// Rust 原生（M17 定形的 catch 点）：目标抛的是**带类型化中断**的错误时，
    /// 中断载荷成为终局，且团队会话里落下协调器快照与转手历史。
    ///
    /// 走 [`ContainerAgent::invoke_request`] 而非 `invoke`——Python 用例把
    /// `HandoffRequest` 对象直接交给 `invoke`（会话引用随之带过去），而 Rust 的
    /// 线格式不带会话对象，只有绑定的运行时能按 `session_id` 找回来
    /// （`invoke` 那条路见 [`tests::a_signal_written_into_the_agent_session_state_is_read_back`]）。
    #[tokio::test]
    async fn an_agent_interrupt_lands_in_the_coordinator_and_the_session() {
        let team_session = Arc::new(make_team_session(
            &team_card(),
            &json!({ "conversation_id": "m18-interrupt" }),
        ));
        team_session.pre_run(None).await.expect("pre_run");
        let (provider, _probe) = stub(Behavior::FailWithInterrupt("paused".to_string()));
        let coordinator = coordinator("a", &["a"]);
        let mut container =
            ContainerAgent::new(card("a"), provider, Vec::new(), lookup(&coordinator));
        let request = HandoffRequest::new(json!("hi")).with_session(Arc::clone(&team_session));

        assert_eq!(
            container
                .invoke_request(&request)
                .await
                .expect("invoke_request"),
            json!({})
        );
        assert_eq!(
            completed(&coordinator),
            json!({ "result_type": "interrupt", "message": "needs input" })
        );
        // `_handle_team_interrupt` 的两处落盘：协调器快照 + 转手历史。
        let snapshot = team_session
            .get_state(
                crate::multi_agent::teams::handoff::handoff_orchestrator::COORDINATOR_STATE_KEY,
            )
            .expect("协调器快照应当落进团队会话");
        assert_eq!(snapshot["current_agent_id"], json!("a"));
        assert_eq!(team_session.get_state(HANDOFF_HISTORY_KEY), Some(json!([])));
    }

    /// Rust 原生（差异 4 的路径，Python 用例里没覆盖——它的 `allowed_targets`
    /// 一律给空表）：允许的每个转手目标都被装到目标 agent 的能力表上，顺序确定，
    /// 且二次注入不重复。
    #[tokio::test]
    async fn every_allowed_target_gets_a_transfer_tool_once() {
        let (provider, _probe) = stub(Behavior::Return(json!({})));
        let container = ContainerAgent::new(
            card("a"),
            provider,
            vec!["b".to_string(), "a".to_string()],
            None,
        );
        let mut target = StubTarget::new(Behavior::Return(json!({})), StubProbe::default());

        container.inject_tools_once(&mut target).await;
        let mut names: Vec<String> = target.ability_manager.list().into_iter().cloned().collect();
        names.sort();
        assert_eq!(names, vec!["transfer_to_a", "transfer_to_b"]);

        container.inject_tools_once(&mut target).await;
        let mut names: Vec<String> = target.ability_manager.list().into_iter().cloned().collect();
        names.sort();
        assert_eq!(
            names,
            vec!["transfer_to_a", "transfer_to_b"],
            "同名工具不重复"
        );
    }

    /// Rust 原生（差异 2 的见证）：转手指令是目标 agent 写进**会话状态**的——容器
    /// 靠 `Session::state_handle` 在交接之后读回来，于是这次转手被协调器放行，
    /// 下一棒被投到 `container_b` 主题上。
    ///
    /// 若容器没读回状态，这次调用会走"无信号 → 完成当前结果"那一路：终局会有值、
    /// 转手计数停在 0，故本用例的断言能分辨两条路。
    #[tokio::test]
    async fn a_signal_written_into_the_agent_session_state_is_read_back() {
        let context = json!({
            DEFAULT_CONTEXT_ID: {
                "messages": [{
                    "role": "tool",
                    "content": "{\"__handoff_to__\": \"b\", \"__handoff_message__\": \"next\"}",
                }],
            }
        });
        let (provider, _probe) = stub(Behavior::WriteContextThenReturn {
            context,
            result: json!({ "answer": "a-done" }),
        });
        let coordinator = coordinator("a", &["a", "b"]);
        let mut container =
            ContainerAgent::new(card("a"), provider, Vec::new(), lookup(&coordinator));
        // 发布下一棒需要绑定的运行时；主题上无订阅者，消息被丢弃（路径本身跑通）。
        let runtime = TeamRuntime::new_with_ports(None, None, None);
        container.bind_runtime(&runtime, "ep_a");

        assert_eq!(
            container
                .invoke(wire(json!("hi")), None)
                .await
                .expect("invoke"),
            json!({})
        );
        assert_eq!(
            coordinator.handoff_count(),
            1,
            "转手指令是从会话状态里读回来的"
        );
        assert_eq!(coordinator.current_agent_id(), "b");
        assert!(
            coordinator.completion().outcome().is_none(),
            "球已交给 b，链还没收口"
        );
    }

    /// Rust 原生：转手指令被路由图拒绝时，当前结果直接成为终局
    /// （Python 的 `MagicMock` 恒返回 `True`，这条分支没被覆盖）。
    #[tokio::test]
    async fn a_signal_the_route_graph_forbids_completes_with_the_current_result() {
        let result = json!({ "answer": "a-done", "__handoff_to__": "b" });
        let (provider, _probe) = stub(Behavior::Return(result.clone()));
        // 只注册了 a：路由图上没有 a → b 这条边。
        let coordinator = coordinator("a", &["a"]);
        let mut container =
            ContainerAgent::new(card("a"), provider, Vec::new(), lookup(&coordinator));

        assert_eq!(
            container
                .invoke(wire(json!("hi")), None)
                .await
                .expect("invoke"),
            json!({})
        );
        assert_eq!(completed(&coordinator), result);
        assert_eq!(coordinator.handoff_count(), 0);
    }

    // ---- 5. 上下文历史的两处落盘（Rust 原生；Python 侧由
    // `_save_agent_context` 这一未移植的钩子驱动，无对应用例）----

    /// `save_context_to_team_session`：剥离转手消息后并进团队会话，且按去重键
    /// 滤掉已有的（同一份上下文存两次不会长个）。
    #[tokio::test]
    async fn saving_the_agent_context_strips_and_dedups_messages() {
        let team_session =
            make_team_session(&team_card(), &json!({ "conversation_id": "m18-save" }));
        let agent_session = create_agent_session(Some("m18-save"), Some("a"));

        // 无 `context` 状态时是空操作。
        ContainerAgent::save_context_to_team_session(&agent_session.state_handle(), &team_session);
        assert_eq!(team_session.get_state(CONTEXT_HISTORY_KEY), None);

        let context = json!({
            DEFAULT_CONTEXT_ID: {
                "messages": [
                    { "role": "tool", "content": "t", "tool_call_id": "1" },
                    { "role": "user", "content": "u1" },
                    { "role": "assistant", "content": "a1" },
                ],
            }
        });
        let mut state = HashMap::new();
        state.insert(CONTEXT_STATE_KEY.to_string(), context);
        SessionApi::update_state(&agent_session, &state).expect("update_state");

        ContainerAgent::save_context_to_team_session(&agent_session.state_handle(), &team_session);
        assert_eq!(
            team_session.get_state(CONTEXT_HISTORY_KEY),
            Some(json!([
                { "role": "user", "content": "u1" },
                { "role": "assistant", "content": "a1" },
            ])),
            "tool 消息被剥离"
        );

        ContainerAgent::save_context_to_team_session(&agent_session.state_handle(), &team_session);
        assert_eq!(
            team_session.get_state(CONTEXT_HISTORY_KEY),
            Some(json!([
                { "role": "user", "content": "u1" },
                { "role": "assistant", "content": "a1" },
            ])),
            "同一份上下文再存一次不重复"
        );
    }

    /// `inject_context_history`：团队会话攒下的历史被灌进子会话的 `context`
    /// （逐字对齐 Python 的三层形状）。
    #[tokio::test]
    async fn injecting_context_history_seeds_the_child_session_context() {
        let team_session =
            make_team_session(&team_card(), &json!({ "conversation_id": "m18-inject" }));
        let agent_session = create_agent_session(Some("m18-inject"), Some("a"));
        let (provider, _probe) = stub(Behavior::Return(json!({})));
        let container = ContainerAgent::new(card("a"), provider, Vec::new(), None);

        // 团队会话里没历史时是空操作。
        container.inject_context_history(&agent_session, &team_session);
        assert_eq!(
            SessionApi::get_state(&agent_session, CONTEXT_STATE_KEY),
            None
        );

        let mut state = HashMap::new();
        state.insert(
            CONTEXT_HISTORY_KEY.to_string(),
            json!([{ "role": "user", "content": "u1" }]),
        );
        team_session.update_state(&state);

        container.inject_context_history(&agent_session, &team_session);
        assert_eq!(
            SessionApi::get_state(&agent_session, CONTEXT_STATE_KEY),
            Some(json!({
                DEFAULT_CONTEXT_ID: {
                    "messages": [{ "role": "user", "content": "u1" }],
                    "offload_messages": {},
                }
            }))
        );
    }

    // ---- 6. stream（Python `TestContainerAgentStream`）----

    /// Python `test_stream_yields_one_chunk`：`stream` 就是"调一次 invoke、吐一帧"。
    #[tokio::test]
    async fn a_stream_yields_one_frame() {
        let (provider, _probe) = stub(Behavior::Return(json!({ "ok": true })));
        let coordinator = coordinator("a", &["a"]);
        let container = ContainerAgent::new(card("a"), provider, Vec::new(), lookup(&coordinator));

        let frames: Vec<OutputSchema> = Box::new(container)
            .stream(wire(json!("hi")), None)
            .collect()
            .await;
        assert_eq!(frames.len(), 1);
        // 容器交空字典，`normalize_output_stream` 把它包成一帧 message。
        assert_eq!(
            Value::Object(frames[0].to_map()),
            json!({ "type": "message", "index": 0, "payload": {} })
        );
    }

    /// Python `test_stream_non_request_yields_empty`：非 `HandoffRequest` 线格式
    /// 也照样吐一帧（内容是空字典）。
    #[tokio::test]
    async fn a_stream_of_a_non_request_yields_an_empty_frame() {
        let (provider, _probe) = stub(Behavior::Return(json!({})));
        let container = ContainerAgent::new(card("a"), provider, Vec::new(), None);

        let frames: Vec<OutputSchema> = Box::new(container)
            .stream(json!("not a request"), None)
            .collect()
            .await;
        assert_eq!(frames.len(), 1);
        assert_eq!(
            Value::Object(frames[0].to_map()),
            json!({ "type": "message", "index": 0, "payload": {} })
        );
    }
}
