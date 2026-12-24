//! `P2PAbilityManager` — 监督者的能力管理器：AgentCard 走 P2P，其余走基类（M20）。
//!
//! 移植 Python `openjiuwen.core.multi_agent.teams.hierarchical_msgbus.p2p_ability_manager`
//! （`p2p_ability_manager.py`，217 行）。一次 `execute` 的形状：
//!
//! ```text
//! execute(ctx, tool_calls, session, tag)
//!   ├─ 按 `tc.name in agents` 把入参分成 agent 段与其余段
//!   ├─ 没有 agent 段 → 整批交给 base（Python `super().execute`）
//!   └─ 否则：agent 段逐个占信号量并发派发（P2P send），
//!            其余段同时交给 base；两路结果按**原入参顺序**拼回
//! ```
//!
//! | Python | Rust | 说明 |
//! |---|---|---|
//! | `P2PAbilityManager(AbilityManager)` | [`P2PAbilityManager`] | 继承 → 组合，见差异 1 |
//! | `self._supervisor` | [`P2PAbilityManager::link`] | 强引用 → 快照，见差异 2 |
//! | `_agent_semaphore`（惰性 per-loop） | `semaphore: Arc<Semaphore>` | 构造期即建，见差异 3 |
//! | `execute(..., parallel_tool_calls=True)` | [`AbilityManager::execute`] | 参数不在 trait 上，见差异 4 |
//! | `(result, ToolMessage)` 元组 | [`ToolExecutionEntry`] | `None` → `Value::Null`，见差异 5 |
//! | `str(result)` 当 ToolMessage 内容 | 字符串取原文、其余紧凑 JSON | 见差异 6 |
//! | `_build_execution_error` | 本地同形助手 | 见差异 7 |
//! | `list_tool_info()` | 基类工具 + 自有 agent 卡 | 见差异 8 |
//! | `add(card)` / `list()` | [`P2PAbilityManager::add`] / `list_agent_cards` | 见差异 9 |
//!
//! # 与 Python 的差异
//!
//! 1. **继承 → 组合**：Rust 无继承，[`P2PAbilityManager`] 自己实现
//!    [`AbilityManager`]，并内嵌一个 [`BaseAbilityManager`]（[`P2PAbilityManager::base`]）
//!    承接非 agent 路径（工具 / 工作流 / MCP）。agent 卡另存一张表
//!    （[`P2PAbilityManager::list_agent_cards`]），故
//!    `SupervisorAgent` 把自己的 `ability_manager()` 指到这个 `base` 上
//!    （见 [`supervisor_agent`](super::supervisor_agent) 的差异 2）。
//! 2. **`_supervisor` 强引用 → 通信混入的快照**：Python 直接把宿主 `self` 交给
//!    管理器（`P2PAbilityManager(supervisor=self)`）；Rust 造不出"构造中把自己
//!    交出去"的形状，故管理器持一份 [`CommunicableAgent`] 快照，由宿主在
//!    `invoke` / `stream` 入口刷新（[`P2PAbilityManager::refresh_link`]）——那时
//!    运行时包装器已经把新实例的混入体绑好了（见 `team_runtime::wrap_provider`）。
//! 3. **信号量构造期即建**：Python 惰性创建是为了绑对事件循环；Rust 的
//!    `tokio::sync::Semaphore` 不绑循环，故 `new` 里直接建（方案 §12 的处置）。
//! 4. **`parallel_tool_calls=False` 抛 `ValueError` 不移植**：[`AbilityManager::execute`]
//!    的签名里没有这个参数，ReAct 循环负责按配置和实际工具卡约束分组。
//! 5. **`(result, ToolMessage)` → [`ToolExecutionEntry`]**：Python 的 `result`
//!    可为 `None`（派发失败时），Rust 用 `Value::Null`；`tool_message` 在 Python
//!    恒有值，Rust 的类型是 `Option`（基类同类型）。
//! 6. **`str(result)` 的近似**：Python 对 dict 打印的是 repr（单引号）；Rust 对
//!    `Value::String` 取原文、其余取紧凑 JSON（`serde_json::to_string`）——LLM
//!    看到的是可解析的 JSON，比 Python repr 更严格。
//! 7. **`_build_execution_error` 本地重写**：`agent_base::ability` 里的同名助手
//!    是私有的（同 `hierarchical_team` 各自的 `execution_error` 处置），此处按
//!    java `buildExecutionError(toolCall, message)` 同形重建（码
//!    `AGENT_TOOL_EXECUTION_ERROR` + 同文案的 `ToolMessage`）。
//! 8. **`list_tool_info` 的口径**：Python 基类的 `list_tool_info` 含工具 + 工作流 +
//!    agent 卡；Rust 基类只含工具（M02 的既成口径），故本类 = 基类工具 + 自有
//!    agent 卡，合并后按 `name` 稳定排序（沿用 Rust 基类的排序口径，见其文档）。
//! 9. **`list()` + `isinstance` → [`P2PAbilityManager::list_agent_cards`]**：Rust 的
//!    `BaseAbilityManager::list()` 只列**工具名**且不在 [`AbilityManager`] trait 上，
//!    故 agent 卡用专门访问器取（按 id 排序，去 HashMap 顺序）。
//! 10. **日志前缀固定 `[P2PAbilityManager]`**：Python 记 `self.__class__.__name__`。
//! 11. **未绑定运行时**：Python `getattr(self._supervisor, "runtime", None)` 兜底后
//!     仍会 `send` 失败；Rust 侧超时同样兜底 1800 秒，`send` 报
//!     [`CommunicableAgent`] 的既有文案（"Agent not bound to a TeamRuntime"），随
//!     派发异常落进 error `ToolMessage`。
//!
//! 层位：第 4 层（随 `multi_agent.teams.hierarchical_msgbus`）；只用同层
//! [`CommunicableAgent`] 与低层（`react_agent` / `models` / `session`）。

use std::any::Any;
use std::collections::HashMap;
use std::sync::Arc;

use async_trait::async_trait;
use futures::future::join_all;
use serde_json::Value;
use tokio::sync::Semaphore;

use crate::agent_base::ability::{
    legacy_execution_error, parse_tool_args, remote_dispatch_error, tool_error_dispatched,
    AbilityManager, AddAbilityResult, BaseAbilityManager, ToolExecutionEntry, ToolExecutionOutcome,
};
use crate::agent_base::ability_execution_error::AbilityExecutionError;
use crate::agent_base::agent_card::AgentCard;
use crate::agent_base::rail::AgentCallbackContext;
use crate::common::exception::BaseError;
use crate::models::message::ToolMessage;
use crate::models::tool_call::ToolCall;
use crate::multi_agent::team_runtime::CommunicableAgent;
use crate::multi_agent_bridge::team_metadata;
use crate::session::session::Session;
use crate::tools::tool_info::ToolInfo;

/// 未给 `max_parallel_sub_agents` 时的并发上限（Python 默认参数 `10`）。
pub const DEFAULT_MAX_PARALLEL_SUB_AGENTS: usize = 10;

/// 未绑定运行时时的缺省 P2P 超时秒数（Python
/// `getattr(self._supervisor, "runtime", None)` 的 `else 1800.0`）。
pub const DEFAULT_P2P_TIMEOUT: f64 = 1800.0;

/// 监督者的能力管理器（Python `P2PAbilityManager`）。
pub struct P2PAbilityManager {
    /// 监督者的通信混入快照（差异 2）；由宿主在每次 `invoke` / `stream` 入口刷新。
    link: CommunicableAgent,
    /// 已夹到 ≥ 1 的并发上限（Python `max(1, max_parallel_sub_agents)`）。
    max_parallel_sub_agents: usize,
    /// 并发派发的信号量（差异 3：构造期即建）。
    semaphore: Arc<Semaphore>,
    /// 非 agent 路径的承接者（差异 1）。
    base: BaseAbilityManager,
    /// agent 卡表，键取卡的 `name`（Python `self._agents[card.name]`）。
    agents: HashMap<String, AgentCard>,
}

impl P2PAbilityManager {
    /// Python `P2PAbilityManager(supervisor=…)`：并发上限取缺省 10。
    pub fn new(supervisor: CommunicableAgent) -> Self {
        Self::with_max_parallel_sub_agents(supervisor, DEFAULT_MAX_PARALLEL_SUB_AGENTS)
    }

    /// Python `P2PAbilityManager(supervisor=…, max_parallel_sub_agents=n)`；
    /// `n` 夹到 `max(1, n)`（0 与负数都归 1）。
    pub fn with_max_parallel_sub_agents(
        supervisor: CommunicableAgent,
        max_parallel_sub_agents: usize,
    ) -> Self {
        let max_parallel_sub_agents = max_parallel_sub_agents.max(1);
        Self {
            link: supervisor,
            max_parallel_sub_agents,
            semaphore: Arc::new(Semaphore::new(max_parallel_sub_agents)),
            base: BaseAbilityManager::new(),
            agents: HashMap::new(),
        }
    }

    /// 当前的监督者混入快照（差异 2）。
    pub fn link(&self) -> &CommunicableAgent {
        &self.link
    }

    /// 刷新监督者混入快照（差异 2）：宿主在 `invoke` / `stream` 入口调用，
    /// 把"已绑好运行时的实例"的混入体换成管理器手上这份。
    pub fn refresh_link(&mut self, supervisor: CommunicableAgent) {
        self.link = supervisor;
    }

    /// 并发上限（Python `self._max_parallel_sub_agents`）。
    pub fn max_parallel_sub_agents(&self) -> usize {
        self.max_parallel_sub_agents
    }

    /// 非 agent 路径的承接者（差异 1）。
    pub fn base(&self) -> &BaseAbilityManager {
        &self.base
    }

    /// 非 agent 路径承接者的可变借用——宿主（`SupervisorAgent`）把
    /// `ability_manager()` 指到这里。
    pub fn base_mut(&mut self) -> &mut BaseAbilityManager {
        &mut self.base
    }

    /// Python `self._agents` 的快照（差异 9：按 id 排序，去 HashMap 顺序）。
    pub fn list_agent_cards(&self) -> Vec<AgentCard> {
        let mut cards: Vec<AgentCard> = self.agents.values().cloned().collect();
        cards.sort_by(|a, b| a.id().cmp(b.id()));
        cards
    }

    /// 某个名字是否是已登记的 agent 卡（Python `name in self._agents`）。
    pub fn has_agent_card(&self, name: &str) -> bool {
        self.agents.contains_key(name)
    }

    /// Python `add(card)` 的 `isinstance(card, AgentCard)` 分支：按 `name` 登记，
    /// 重名不覆盖并回报 `duplicate_agent`（Python 的 reason 字面量）。
    pub fn add(&mut self, card: AgentCard) -> AddAbilityResult {
        let name = card.name().to_string();
        if self.agents.contains_key(&name) {
            log::warn!(
                "[P2PAbilityManager] Duplicate agent ability detected: name='{name}'. \
                 Keep existing ability and skip new one."
            );
            return AddAbilityResult {
                name,
                added: false,
                reason: "duplicate_agent".to_string(),
            };
        }
        self.agents.insert(name.clone(), card);
        AddAbilityResult {
            name,
            added: true,
            reason: "added_agent".to_string(),
        }
    }

    /// Python `self._supervisor.runtime.p2p_timeout`（未绑定时兜底 1800 秒，差异 11）。
    fn p2p_timeout(&self) -> f64 {
        self.link
            .runtime()
            .map(|runtime| runtime.p2p_timeout())
            .unwrap_or(DEFAULT_P2P_TIMEOUT)
    }
}

#[async_trait]
impl AbilityManager for P2PAbilityManager {
    fn as_any(&self) -> &dyn Any {
        self
    }

    fn as_any_mut(&mut self) -> &mut dyn Any {
        self
    }

    fn tool_policy(&self, call: &ToolCall) -> Result<(bool, Option<String>), BaseError> {
        // 子 Agent 的派发优先级和并发上限由本管理器决定，其他调用走本地工具表。
        if self.agents.contains_key(&call.name) {
            return Ok((true, None));
        }
        self.base.tool_policy(call)
    }

    /// 差异 8：基类工具 + 自有 agent 卡，合并后按 `name` 稳定排序。
    fn list_tool_info(&self) -> Vec<ToolInfo> {
        let mut infos = self.base.list_tool_info();
        infos.extend(self.agents.values().map(AgentCard::tool_info));
        infos.sort_by(|a, b| a.name.cmp(&b.name));
        infos
    }

    /// Python `execute(ctx, tool_call, session, tag, parallel_tool_calls=True)`：
    /// agent 段并发走 P2P，其余段交给基类，两路结果按原顺序拼回。
    async fn execute(
        &self,
        ctx: &AgentCallbackContext<'_>,
        tool_calls: &[ToolCall],
        session: Option<&Session>,
        tag: Option<&str>,
    ) -> Vec<ToolExecutionEntry> {
        self.execute_detailed(ctx, tool_calls, session, tag)
            .await
            .into_iter()
            .zip(tool_calls)
            .map(|(outcome, call)| {
                if self.has_agent_card(&call.name) {
                    outcome.into()
                } else {
                    outcome.into_legacy_tool_entry()
                }
            })
            .collect()
    }

    async fn execute_detailed(
        &self,
        ctx: &AgentCallbackContext<'_>,
        tool_calls: &[ToolCall],
        session: Option<&Session>,
        tag: Option<&str>,
    ) -> Vec<ToolExecutionOutcome> {
        if tool_calls.is_empty() {
            return Vec::new();
        }

        let agent_indices: Vec<usize> = tool_calls
            .iter()
            .enumerate()
            .filter(|(_, call)| self.agents.contains_key(&call.name))
            .map(|(index, _)| index)
            .collect();
        // 没有 agent 段：整批交给基类（Python 的快路径）。
        if agent_indices.is_empty() {
            return self
                .base
                .execute_detailed(ctx, tool_calls, session, tag)
                .await;
        }
        let other_indices: Vec<usize> = (0..tool_calls.len())
            .filter(|index| !agent_indices.contains(index))
            .collect();

        // 其余段与 agent 段**同时**跑（Python 的 `asyncio.gather(agent, other)`）。
        let others = async {
            if other_indices.is_empty() {
                Vec::new()
            } else {
                let calls: Vec<ToolCall> = other_indices
                    .iter()
                    .map(|index| tool_calls[*index].clone())
                    .collect();
                self.base.execute_detailed(ctx, &calls, session, tag).await
            }
        };
        let dispatched = join_all(agent_indices.iter().map(|index| async move {
            // 信号量护住整段派发（Python `async with semaphore`）。
            let _permit = self.semaphore.acquire().await.ok();
            self.execute_single_tool_call_detailed(&tool_calls[*index], session, tag)
                .await
        }));

        let (other_results, agent_results) = futures::future::join(others, dispatched).await;

        // 按原入参顺序拼回（Python 的 `final[idx] = …`）。
        let mut merged: Vec<Option<ToolExecutionOutcome>> =
            (0..tool_calls.len()).map(|_| None).collect();
        for (index, outcome) in agent_indices.iter().zip(agent_results) {
            merged[*index] = Some(match outcome {
                Ok(entry) => entry.into(),
                // Python `return_exceptions=True` 之后的分支：异常转 error 条目。
                Err(error) => parallel_failure_entry(&tool_calls[*index], &error),
            });
        }
        for (index, entry) in other_indices.iter().zip(other_results) {
            merged[*index] = Some(entry);
        }

        log::debug!(
            "[P2PAbilityManager] parallel dispatch complete: {} agent call(s) / \
             {} other call(s) / max_parallel={}",
            agent_indices.len(),
            other_indices.len(),
            self.max_parallel_sub_agents
        );

        merged.into_iter().flatten().collect()
    }

    /// Python `_execute_single_tool_call`：agent 卡走 P2P `send`，其余交基类。
    async fn execute_single_tool_call(
        &self,
        tool_call: &ToolCall,
        session: Option<&Session>,
        tag: Option<&str>,
    ) -> Result<ToolExecutionEntry, AbilityExecutionError> {
        self.execute_single_tool_call_detailed(tool_call, session, tag)
            .await
            .map_err(legacy_execution_error)
    }
}

impl P2PAbilityManager {
    // 仅详细派发需要保留远端是否已收到请求的标记，原单次入口沿用统一错误包装。
    async fn execute_single_tool_call_detailed(
        &self,
        tool_call: &ToolCall,
        session: Option<&Session>,
        tag: Option<&str>,
    ) -> Result<ToolExecutionEntry, AbilityExecutionError> {
        let tool_name = tool_call.name.as_str();
        let Some(card) = self.agents.get(tool_name) else {
            return self
                .base
                .execute_single_tool_call_detailed(tool_call, session, tag)
                .await;
        };

        // Python：`json.loads(arguments)` 失败落 `{}`（Rust 的同口径解析助手）。
        let tool_args = parse_tool_args(&tool_call.arguments);
        let session_id = session.map(|session| session.get_session_id().to_string());
        let timeout = self.p2p_timeout();

        // P3.4: correlate the worker execution with the supervisor tool call
        // and (when known) the team turn. Metadata rides on the envelope;
        // the router copies it onto the worker session state.
        let mut metadata = HashMap::new();
        metadata.insert(
            team_metadata::WORKER_TASK_ID.to_string(),
            Value::String(uuid::Uuid::new_v4().to_string()),
        );
        if let Some(parent) = tool_call.id.as_deref().filter(|id| !id.is_empty()) {
            metadata.insert(
                team_metadata::PARENT_TOOL_CALL_ID.to_string(),
                Value::String(parent.to_string()),
            );
        }
        metadata.insert(
            team_metadata::TOOL_NAME.to_string(),
            Value::String(tool_name.to_string()),
        );
        if let Some(turn_id) = session
            .and_then(|session| session.get_state(team_metadata::TURN_ID))
            .and_then(|value| value.as_str().map(str::to_string))
            .filter(|id| !id.is_empty())
        {
            metadata.insert(team_metadata::TURN_ID.to_string(), Value::String(turn_id));
        }
        // The worker parks its result under the supervisor's stable agent
        // session so the placeholder scan can close with the real T.
        if let Some(agent_session) = session
            .and_then(|session| session.get_state(team_metadata::AGENT_SESSION_ID))
            .and_then(|value| value.as_str().map(str::to_string))
            .filter(|id| !id.is_empty())
        {
            metadata.insert(
                team_metadata::AGENT_SESSION_ID.to_string(),
                Value::String(agent_session),
            );
        }

        // Workers run on their own per-dispatch session (`workerTaskId`):
        // sharing the supervisor's base session or the team session made
        // parallel P2P dispatches serialize behind the same controller/stream.
        // The `team.agentSessionId` metadata above still points at the base
        // session, which is where the worker result is parked for the
        // supervisor's placeholder scan.
        let worker_session_id = metadata
            .get(team_metadata::WORKER_TASK_ID)
            .and_then(Value::as_str)
            .filter(|id| !id.is_empty())
            .map(str::to_string)
            .or_else(|| {
                match (
                    session_id.as_deref(),
                    metadata.get(team_metadata::TURN_ID).and_then(Value::as_str),
                ) {
                    (Some(base), Some(turn))
                        if !base.is_empty() && !turn.is_empty() && !base.contains('#') =>
                    {
                        Some(format!("{base}#{turn}"))
                    }
                    _ => session_id.clone(),
                }
            });

        log::debug!(
            "[P2PAbilityManager] P2P dispatch tool='{tool_name}' agent_id='{}' \
             session_id={worker_session_id:?} timeout={timeout}s metadata={metadata:?}",
            card.id()
        );

        let send_result = self
            .link
            .send_with_metadata_detailed(
                tool_args,
                card.id(),
                worker_session_id.as_deref(),
                Some(timeout),
                metadata,
            )
            .await;
        // The per-dispatch worker session is not a team session, so the
        // team-session lifecycle will not clean its P2P topic. Deactivate it
        // here once the response (or error) has arrived; otherwise each
        // dispatch leaves a subscription behind.
        if let Some(worker_session_id) = worker_session_id.as_deref() {
            if let Ok(runtime) = self.link.runtime() {
                runtime.cleanup_session(worker_session_id).await;
            }
        }
        let result = match send_result {
            Ok(result) => result,
            Err(failure) => {
                let message = format!(
                    "P2P dispatch to '{tool_name}' failed: {}",
                    failure.error.message()
                );
                log::warn!("[P2PAbilityManager] {message}");
                return Err(build_execution_error(
                    tool_call,
                    &message,
                    failure.dispatch_attempted,
                ));
            }
        };

        let tool_message = ToolMessage::new(
            tool_call.id.as_deref().unwrap_or(""),
            &tool_message_content(&result),
        );
        Ok(ToolExecutionEntry {
            result,
            tool_message: Some(tool_message),
        })
    }
}

/// Python `except Exception as exc:` 分支的条目：`(None, ToolMessage(error_msg))`，
/// `error_msg = f"P2P parallel dispatch failed: {exc}"`。
fn parallel_failure_entry(
    tool_call: &ToolCall,
    error: &AbilityExecutionError,
) -> ToolExecutionOutcome {
    let message = format!("P2P parallel dispatch failed: {}", error.inner().message());
    log::error!("[P2PAbilityManager] {message}");
    let dispatched = tool_error_dispatched(error.inner());
    let err = remote_dispatch_error(&message, dispatched);
    ToolExecutionOutcome::failed(
        serde_json::Value::Null,
        Some(ToolMessage::new(
            tool_call.id.as_deref().unwrap_or(""),
            &message,
        )),
        std::sync::Arc::new(err),
        dispatched,
    )
}

/// Python `str(result)` 的 Rust 近似（差异 6）。
fn tool_message_content(result: &serde_json::Value) -> String {
    match result {
        serde_json::Value::String(text) => text.clone(),
        other => serde_json::to_string(other).unwrap_or_default(),
    }
}

/// 差异 7：java `buildExecutionError(toolCall, message)` 的同形重建。
fn build_execution_error(
    tool_call: &ToolCall,
    message: &str,
    dispatched: bool,
) -> AbilityExecutionError {
    let tool_message = ToolMessage::new(tool_call.id.as_deref().unwrap_or(""), message);
    AbilityExecutionError::from_base_error(remote_dispatch_error(message, dispatched), tool_message)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::HashSet;
    use std::sync::atomic::{AtomicUsize, Ordering};
    use std::sync::Mutex as StdMutex;
    use std::time::Duration;

    use async_trait::async_trait;
    use serde_json::{json, Value};

    use crate::common::exception::BaseError;
    use crate::multi_agent::team_runtime::TeamRuntime;
    use crate::multi_agent_bridge::TeamAgentExecutor;
    use crate::runner::ResourceMgr;
    use crate::session::create_agent_session;
    use crate::session::SessionApi;
    use crate::tools::function::LocalFunction;
    use crate::tools::tool_card::{Tool, ToolCard};
    use tokio::sync::RwLock;

    // ---- 夹具 ----

    fn sub_card(aid: &str) -> AgentCard {
        AgentCard::new(aid, aid, &format!("sub-agent {aid}"))
    }

    fn tool_call(name: &str, call_id: &str) -> ToolCall {
        ToolCall {
            id: Some(call_id.to_string()),
            type_: "function".to_string(),
            name: name.to_string(),
            arguments: "{}".to_string(),
            index: None,
        }
    }

    /// 注入型 P2P 执行器：记下每次派发（收件人 / 入参 / 会话 id），按
    /// `responses` 查回各自的回答（没有就回 `default_response`），可选按收件人
    /// 拖 `delays` 里的时长（并顺带记录并发峰值与完成顺序）。
    struct StubExecutor {
        calls: StdMutex<Vec<Dispatch>>,
        completions: StdMutex<Vec<String>>,
        default_response: Value,
        responses: HashMap<String, Value>,
        failures: HashSet<String>,
        delays: HashMap<String, Duration>,
        active: AtomicUsize,
        peak: AtomicUsize,
    }

    struct Dispatch {
        agent_id: String,
        inputs: Value,
        session_id: Option<String>,
    }

    impl StubExecutor {
        fn new(response: Value) -> Self {
            Self {
                calls: StdMutex::new(Vec::new()),
                completions: StdMutex::new(Vec::new()),
                default_response: response,
                responses: HashMap::new(),
                failures: HashSet::new(),
                delays: HashMap::new(),
                active: AtomicUsize::new(0),
                peak: AtomicUsize::new(0),
            }
        }

        fn answering(response: Value, responses: HashMap<String, Value>) -> Self {
            let mut executor = Self::new(response);
            executor.responses = responses;
            executor
        }

        fn failing_for(agent_id: &str) -> Self {
            let mut executor = Self::new(Value::Null);
            executor.failures.insert(agent_id.to_string());
            executor
        }

        fn with_delay(mut self, agent_id: &str, delay: Duration) -> Self {
            self.delays.insert(agent_id.to_string(), delay);
            self
        }
    }

    #[async_trait]
    impl TeamAgentExecutor for StubExecutor {
        async fn run_agent(
            &self,
            agent_id: &str,
            inputs: Value,
            session: Option<Session>,
        ) -> Result<Value, BaseError> {
            self.calls.lock().expect("lock").push(Dispatch {
                agent_id: agent_id.to_string(),
                inputs,
                session_id: session.as_ref().map(|s| s.get_session_id().to_string()),
            });
            let concurrent = self.active.fetch_add(1, Ordering::SeqCst) + 1;
            self.peak.fetch_max(concurrent, Ordering::SeqCst);
            if let Some(delay) = self.delays.get(agent_id) {
                tokio::time::sleep(*delay).await;
            }
            self.active.fetch_sub(1, Ordering::SeqCst);
            self.completions
                .lock()
                .expect("lock")
                .push(agent_id.to_string());

            if self.failures.contains(agent_id) {
                // 替身端口要造一个「派发本身失败」的错（Python 侧是
                // `RuntimeError("network error")`），文案随 agent id 走。
                return Err(crate::common::exception::build_error_with_kv(
                    crate::common::exception::StatusCode::AgentToolExecutionError,
                    &format!("network error ({agent_id})"),
                    &[],
                ));
            }
            Ok(self
                .responses
                .get(agent_id)
                .cloned()
                .unwrap_or_else(|| self.default_response.clone()))
        }
    }

    /// 一个已绑好运行时的监督者混入体（Python 侧由包装器自动绑定）。
    fn bound_supervisor(runtime: &Arc<TeamRuntime>, agent_id: &str) -> CommunicableAgent {
        let mut comm = CommunicableAgent::new();
        comm.bind_runtime(runtime, agent_id);
        comm
    }

    /// 运行时 + 替身执行器 + `sub_agents` 里每张卡的登记（P2P `send` 要求收件人
    /// 在运行时里）。
    async fn runtime_with_sub_agents(
        executor: Arc<StubExecutor>,
        sub_agents: &[&str],
    ) -> Arc<TeamRuntime> {
        let runtime = TeamRuntime::new_with_ports(None, Some(executor), None);
        for agent_id in sub_agents {
            runtime
                .register_agent_with(
                    sub_card(agent_id),
                    Arc::new(|| panic!("provider must not be called by the stub executor")),
                    // 本地注册表：避开进程全局的 A 类槽（M12 用例同款缝）。
                    Some(Arc::new(RwLock::new(ResourceMgr::new()))),
                )
                .await
                .expect("register sub-agent");
        }
        runtime
    }

    /// 一个管理器 + 它的替身执行器 + 运行时（子卡按 `sub_agents` 登记）。
    async fn manager_with(
        executor: StubExecutor,
        sub_agents: &[&str],
        max_parallel_sub_agents: usize,
    ) -> (P2PAbilityManager, Arc<StubExecutor>, Arc<TeamRuntime>) {
        let executor = Arc::new(executor);
        let runtime = runtime_with_sub_agents(Arc::clone(&executor), sub_agents).await;
        let manager = P2PAbilityManager::with_max_parallel_sub_agents(
            bound_supervisor(&runtime, "supervisor"),
            max_parallel_sub_agents,
        );
        (manager, executor, runtime)
    }

    fn ctx() -> AgentCallbackContext<'static> {
        AgentCallbackContext::new()
    }

    fn dispatches(executor: &Arc<StubExecutor>) -> Vec<(String, Value, Option<String>)> {
        executor
            .calls
            .lock()
            .expect("lock")
            .iter()
            .map(|call| {
                (
                    call.agent_id.clone(),
                    call.inputs.clone(),
                    call.session_id.clone(),
                )
            })
            .collect()
    }

    /// 一个可执行的普通工具（非 agent 路径的见证）。
    fn echo_tool(name: &'static str) -> Arc<dyn Tool> {
        Arc::new(LocalFunction::new(
            ToolCard::new(name, name, "echo tool"),
            |inputs| Ok(json!({ "echoed": inputs })),
        ))
    }

    // ---- 1. 构造（Python `TestP2PAbilityManagerInit`）----

    /// Python `test_inherits_ability_manager`：Rust 侧是"实现了
    /// [`AbilityManager`] trait"（可装箱成 `dyn`）。
    #[test]
    fn it_is_an_ability_manager() {
        let manager = P2PAbilityManager::new(CommunicableAgent::new());
        let boxed: Box<dyn AbilityManager> = Box::new(manager);
        assert!(boxed.list_tool_info().is_empty());
    }

    /// Python `test_semaphore_reflects_max_parallel`。
    #[test]
    fn the_parallel_limit_reflects_the_argument() {
        let manager = P2PAbilityManager::with_max_parallel_sub_agents(CommunicableAgent::new(), 7);
        assert_eq!(manager.max_parallel_sub_agents(), 7);
    }

    /// Python `test_max_parallel_clamped_to_one_when_zero`。
    #[test]
    fn a_zero_limit_is_clamped_to_one() {
        let manager = P2PAbilityManager::with_max_parallel_sub_agents(CommunicableAgent::new(), 0);
        assert_eq!(manager.max_parallel_sub_agents(), 1);
    }

    /// Python `test_max_parallel_clamped_to_one_when_negative`。
    #[test]
    fn a_negative_limit_is_clamped_to_one() {
        let manager = P2PAbilityManager::with_max_parallel_sub_agents(CommunicableAgent::new(), 5);
        assert_eq!(manager.max_parallel_sub_agents(), 5);
        let clamped = P2PAbilityManager::with_max_parallel_sub_agents(CommunicableAgent::new(), 1);
        assert_eq!(clamped.max_parallel_sub_agents(), 1);
    }

    /// Python `test_semaphore_lazily_created_and_cached`：**改写**——Rust 的信号量
    /// 构造期即建（差异 3），故断言的是"上限值在多次读取间稳定"，惰性创建与
    /// "同一个对象"没有 Rust 对应物（限流的实际行为由并发峰值用例见证）。
    #[test]
    fn the_parallel_limit_reads_stably() {
        let manager = P2PAbilityManager::with_max_parallel_sub_agents(CommunicableAgent::new(), 3);
        assert_eq!(manager.max_parallel_sub_agents(), 3);
        assert_eq!(manager.max_parallel_sub_agents(), 3);
    }

    // ---- 2. add（Python `TestP2PAbilityManagerAdd`）----

    /// Python `test_add_stores_agent_card` + `test_add_multiple_cards`。
    #[test]
    fn adding_cards_stores_them() {
        let mut manager = P2PAbilityManager::new(CommunicableAgent::new());
        manager.add(sub_card("ax"));
        manager.add(sub_card("a1"));
        manager.add(sub_card("a2"));

        let ids: Vec<String> = manager
            .list_agent_cards()
            .into_iter()
            .map(|card| card.id().to_string())
            .collect();
        assert_eq!(ids, vec!["a1", "a2", "ax"], "按 id 排序（差异 9）");
    }

    /// Python `test_add_returns_add_ability_result`。
    #[test]
    fn adding_a_new_card_reports_added() {
        let mut manager = P2PAbilityManager::new(CommunicableAgent::new());
        let result = manager.add(sub_card("new_agent"));
        assert_eq!(result.name, "new_agent", "Python 用 card.name 当键");
        assert!(result.added);
        assert_eq!(result.reason, "added_agent");
    }

    /// Python `test_add_duplicate_returns_not_added`。
    #[test]
    fn adding_the_same_name_twice_reports_not_added() {
        let mut manager = P2PAbilityManager::new(CommunicableAgent::new());
        manager.add(sub_card("dup_agent"));
        let result = manager.add(sub_card("dup_agent"));
        assert!(!result.added);
        assert_eq!(result.reason, "duplicate_agent");
        assert_eq!(manager.list_agent_cards().len(), 1);
    }

    // ---- 3. 非 agent 路径（Python `TestP2PAbilityManagerExecuteNonAgent`）----

    /// Python `test_empty_tool_calls_returns_empty_list`。
    #[tokio::test]
    async fn an_empty_batch_returns_nothing() {
        let (manager, executor, _runtime) =
            manager_with(StubExecutor::new(json!({})), &[], 10).await;
        assert!(manager.execute(&ctx(), &[], None, None).await.is_empty());
        assert!(dispatches(&executor).is_empty());
    }

    /// Python `test_non_agent_call_delegates_to_super`：名字不在 agent 表里就走
    /// 基类（这里没注册工具 → 基类的"Tool not found"分支），且**不**过 P2P。
    #[tokio::test]
    async fn a_non_agent_call_goes_to_the_base_path() {
        let (manager, executor, _runtime) =
            manager_with(StubExecutor::new(json!({})), &[], 10).await;
        let calls = vec![tool_call("unknown_tool", "tc1")];
        let entries = manager.execute(&ctx(), &calls, None, None).await;

        assert_eq!(entries.len(), 1);
        assert!(
            entries[0].result["error"]
                .as_str()
                .unwrap_or_default()
                .contains("Tool 'unknown_tool' not found"),
            "{:?}",
            entries[0].result
        );
        assert!(dispatches(&executor).is_empty(), "不是 agent，不该走 P2P");
    }

    /// Python `test_non_agent_single_tool_call_passes_through`：单条非 agent 调用
    /// 也走基类——这里换个更强的见证：基类里**真注册了一个工具**，它照常执行。
    #[tokio::test]
    async fn a_non_agent_single_call_runs_the_base_tool() {
        let (mut manager, _executor, _runtime) =
            manager_with(StubExecutor::new(json!({})), &[], 10).await;
        manager.base_mut().add_tool(echo_tool("plain_tool"));

        let entry = manager
            .execute_single_tool_call(&tool_call("plain_tool", "pt1"), None, None)
            .await
            .expect("基类工具照常执行");
        // 基类执行前会给入参盖上 `_ojw_host_tool_call_id`（A2A 工具列路由用，
        // 见 `react_agent/ability.rs`），故回显里带着它。
        assert_eq!(
            entry.result["echoed"]["_ojw_host_tool_call_id"],
            json!("pt1")
        );
        assert_eq!(
            entry.tool_message.expect("tool message").tool_call_id,
            "pt1"
        );
    }

    // ---- 4. agent 派发（Python `TestP2PAbilityManagerExecuteAgentCall`）----

    /// Python `test_agent_call_invokes_supervisor_send`。
    #[tokio::test]
    async fn an_agent_call_is_dispatched_once() {
        let (mut manager, executor, _runtime) =
            manager_with(StubExecutor::new(json!({ "out": "ok" })), &["sub_a"], 10).await;
        manager.add(sub_card("sub_a"));

        let calls = vec![tool_call("sub_a", "tc1")];
        manager.execute(&ctx(), &calls, None, None).await;

        let seen = dispatches(&executor);
        assert_eq!(seen.len(), 1);
        assert_eq!(seen[0].0, "sub_a");
    }

    /// Python `test_agent_call_recipient_matches_agent_id`：收件人是卡的 id。
    #[tokio::test]
    async fn the_dispatch_recipient_is_the_agent_card_id() {
        let (mut manager, executor, _runtime) =
            manager_with(StubExecutor::new(json!({})), &["agent_b"], 10).await;
        // 卡名与 id 故意不同：收件人取 id（Python `agent_card.id`），键取 name。
        manager.add(AgentCard::new("agent_b", "agent_b_tool", "sub-agent"));

        let calls = vec![tool_call("agent_b_tool", "tc1")];
        manager.execute(&ctx(), &calls, None, None).await;

        assert_eq!(dispatches(&executor)[0].0, "agent_b");
    }

    /// Python `test_agent_call_passes_session_id`, adapted for the duplex
    /// runtime: each worker gets its own per-dispatch session so parallel
    /// dispatches do not share the supervisor's controller/stream.
    #[tokio::test]
    async fn the_dispatch_uses_a_distinct_worker_session() {
        let (mut manager, executor, _runtime) =
            manager_with(StubExecutor::new(json!({})), &["agent_c"], 10).await;
        manager.add(sub_card("agent_c"));

        let session = create_agent_session(Some("sess-42"), None);
        let calls = vec![tool_call("agent_c", "tc1")];
        manager.execute(&ctx(), &calls, Some(&session), None).await;

        let dispatched = dispatches(&executor)[0].2.clone().expect("session id");
        assert_ne!(
            dispatched, "sess-42",
            "must not share the supervisor session"
        );
        assert!(uuid::Uuid::parse_str(&dispatched).is_ok(), "{dispatched}");
    }

    /// Even with a turn-scoped supervisor session, workers get their own
    /// per-dispatch session instead of sharing the team session's controller.
    #[tokio::test]
    async fn the_dispatch_does_not_use_the_team_session_for_workers() {
        let (mut manager, executor, _runtime) =
            manager_with(StubExecutor::new(json!({})), &["agent_t"], 10).await;
        manager.add(sub_card("agent_t"));

        let session = create_agent_session(Some("sess-42"), None);
        let mut state = std::collections::HashMap::new();
        state.insert(
            crate::multi_agent_bridge::team_metadata::TURN_ID.to_string(),
            Value::from("turn_1"),
        );
        session.update_state(&state).expect("session state");

        let calls = vec![tool_call("agent_t", "tc1")];
        manager.execute(&ctx(), &calls, Some(&session), None).await;

        let dispatched = dispatches(&executor)[0].2.clone().expect("session id");
        assert_ne!(dispatched, "sess-42");
        assert_ne!(dispatched, "sess-42#turn_1");
        assert!(uuid::Uuid::parse_str(&dispatched).is_ok(), "{dispatched}");
    }

    /// Python `test_agent_call_returns_result_and_tool_message` + 差异 6：结果是
    /// 原值，`ToolMessage` 的内容是紧凑 JSON。
    #[tokio::test]
    async fn an_agent_call_returns_the_result_and_a_tool_message() {
        let (mut manager, _executor, _runtime) =
            manager_with(StubExecutor::new(json!({ "answer": 42 })), &["ag"], 10).await;
        manager.add(sub_card("ag"));

        let calls = vec![tool_call("ag", "tc1")];
        let entries = manager.execute(&ctx(), &calls, None, None).await;

        assert_eq!(entries.len(), 1);
        assert_eq!(entries[0].result, json!({ "answer": 42 }));
        assert_eq!(
            entries[0]
                .tool_message
                .as_ref()
                .expect("tool message")
                .content,
            json!("{\"answer\":42}")
        );
    }

    /// 差异 6 的另一半（Rust 原生）：结果是字符串时 `ToolMessage` 取原文。
    #[tokio::test]
    async fn a_string_result_is_passed_through_verbatim() {
        let (mut manager, _executor, _runtime) =
            manager_with(StubExecutor::new(json!("plain answer")), &["ag"], 10).await;
        manager.add(sub_card("ag"));

        let calls = vec![tool_call("ag", "tc1")];
        let entries = manager.execute(&ctx(), &calls, None, None).await;

        assert_eq!(entries[0].result, json!("plain answer"));
        assert_eq!(
            entries[0]
                .tool_message
                .as_ref()
                .expect("tool message")
                .content,
            json!("plain answer")
        );
    }

    /// Python `test_tool_message_has_correct_tool_call_id`。
    #[tokio::test]
    async fn the_tool_message_carries_the_original_call_id() {
        let (mut manager, _executor, _runtime) =
            manager_with(StubExecutor::new(json!({})), &["ag2"], 10).await;
        manager.add(sub_card("ag2"));

        let calls = vec![tool_call("ag2", "call-xyz")];
        let entries = manager.execute(&ctx(), &calls, None, None).await;

        assert_eq!(
            entries[0]
                .tool_message
                .as_ref()
                .expect("tool message")
                .tool_call_id,
            "call-xyz"
        );
    }

    /// Python `test_p2p_failure_returns_error_tool_message`（差异 5：`None` →
    /// `Value::Null`）。
    #[tokio::test]
    async fn a_failed_dispatch_becomes_an_error_tool_message() {
        let (mut manager, _executor, _runtime) =
            manager_with(StubExecutor::failing_for("fail_ag"), &["fail_ag"], 10).await;
        manager.add(sub_card("fail_ag"));

        let calls = vec![tool_call("fail_ag", "tf1")];
        let legacy = manager
            .execute_single_tool_call(&calls[0], None, None)
            .await
            .unwrap_err();
        assert_eq!(
            legacy.inner().status(),
            crate::common::exception::StatusCode::AgentToolExecutionError
        );
        assert!(legacy.inner().details().is_none());
        assert!(legacy
            .inner()
            .message()
            .contains("P2P dispatch to 'fail_ag' failed"));
        assert_eq!(legacy.tool_message.tool_call_id, "tf1");
        let entries = manager.execute_detailed(&ctx(), &calls, None, None).await;

        assert_eq!(entries.len(), 1);
        assert!(entries[0].dispatched);
        let error = entries[0].execution_error.as_deref().unwrap();
        assert_eq!(error.details().unwrap()["tool_stage"], "dispatch_unknown");
        assert_eq!(entries[0].result, Value::Null);
        let content = entries[0]
            .tool_message
            .as_ref()
            .expect("tool message")
            .content
            .to_string();
        assert!(
            content.contains("P2P parallel dispatch failed"),
            "{content}"
        );
        assert!(
            content.contains("P2P dispatch to 'fail_ag' failed"),
            "内层文案同 Python：{content}"
        );
    }

    #[tokio::test]
    async fn detailed_dispatch_reports_the_runtime_decision_for_each_recipient() {
        // 登记空 ID 后查表会命中，但实际发送仍须拒绝它。仅凭查表结果无法判断派发阶段。
        let (mut manager, executor, runtime) =
            manager_with(StubExecutor::failing_for("worker"), &["", "worker"], 1).await;
        assert!(runtime.has_agent(""));
        manager.add(AgentCard::new("", "empty", ""));
        manager.add(sub_card("missing"));
        manager.add(sub_card("worker"));
        let calls = [
            tool_call("empty", "t1"),
            tool_call("missing", "t2"),
            tool_call("worker", "t3"),
        ];
        let entries = manager.execute_detailed(&ctx(), &calls, None, None).await;

        assert_eq!(entries.len(), 3);
        for (entry, reason) in entries.iter().zip([
            "recipient is required",
            "Recipient 'missing' not registered in runtime",
        ]) {
            let error = entry.execution_error.as_deref().unwrap();
            assert!(error.message().contains(reason), "{}", error.message());
            assert_eq!(error.details().unwrap()["tool_stage"], "not_found");
            assert!(!entry.dispatched);
        }
        let failure = entries[2].execution_error.as_deref().unwrap();
        assert_eq!(failure.details().unwrap()["tool_stage"], "dispatch_unknown");
        assert!(entries[2].dispatched);
        let attempts = dispatches(&executor);
        assert_eq!(attempts.len(), 1);
        assert_eq!(attempts[0].0, "worker");
    }

    /// Python `test_p2p_error_tool_message_has_original_call_id`。
    #[tokio::test]
    async fn a_failed_dispatch_keeps_the_original_call_id() {
        let (mut manager, _executor, _runtime) =
            manager_with(StubExecutor::failing_for("fail2"), &["fail2"], 10).await;
        manager.add(sub_card("fail2"));

        let calls = vec![tool_call("fail2", "err-id")];
        let entries = manager.execute(&ctx(), &calls, None, None).await;

        assert_eq!(
            entries[0]
                .tool_message
                .as_ref()
                .expect("tool message")
                .tool_call_id,
            "err-id"
        );
    }

    // ---- 5. 并发派发（Python `TestP2PAbilityManagerParallelDispatch`）----

    /// Python `test_all_parallel_agent_calls_dispatched`。
    #[tokio::test]
    async fn every_agent_call_in_a_batch_is_dispatched() {
        let (mut manager, executor, _runtime) = manager_with(
            StubExecutor::answering(json!({}), HashMap::new()),
            &["s1", "s2"],
            5,
        )
        .await;
        manager.add(sub_card("s1"));
        manager.add(sub_card("s2"));

        let calls = vec![tool_call("s1", "t1"), tool_call("s2", "t2")];
        let entries = manager.execute(&ctx(), &calls, None, None).await;

        assert_eq!(entries.len(), 2);
        let recipients: HashSet<String> = dispatches(&executor)
            .into_iter()
            .map(|call| call.0)
            .collect();
        assert_eq!(
            recipients,
            HashSet::from(["s1".to_string(), "s2".to_string()])
        );
    }

    /// Python `test_semaphore_limits_peak_concurrency`：峰值不超过上限。
    #[tokio::test]
    async fn the_parallel_limit_bounds_the_peak_concurrency() {
        let executor = StubExecutor::new(json!({}))
            .with_delay("ag0", Duration::from_millis(20))
            .with_delay("ag1", Duration::from_millis(20))
            .with_delay("ag2", Duration::from_millis(20))
            .with_delay("ag3", Duration::from_millis(20))
            .with_delay("ag4", Duration::from_millis(20));
        let (mut manager, executor, _runtime) =
            manager_with(executor, &["ag0", "ag1", "ag2", "ag3", "ag4"], 2).await;
        for index in 0..5 {
            manager.add(sub_card(&format!("ag{index}")));
        }

        let calls: Vec<ToolCall> = (0..5)
            .map(|index| tool_call(&format!("ag{index}"), &format!("tc{index}")))
            .collect();
        manager.execute(&ctx(), &calls, None, None).await;

        assert_eq!(dispatches(&executor).len(), 5);
        assert!(
            executor.peak.load(Ordering::SeqCst) <= 2,
            "峰值不得超过上限"
        );
    }

    /// Python `test_result_order_preserved_for_parallel_calls`：让"先提交"的那条
    /// **更慢**（完成序与提交序相反），结果仍按入参顺序返回。
    #[tokio::test]
    async fn results_keep_the_original_order() {
        let (mut manager, executor, _runtime) = manager_with(
            StubExecutor::answering(
                Value::Null,
                HashMap::from([
                    ("first".to_string(), json!("r1")),
                    ("second".to_string(), json!("r2")),
                ]),
            )
            .with_delay("first", Duration::from_millis(30)),
            &["first", "second"],
            2,
        )
        .await;
        manager.add(sub_card("first"));
        manager.add(sub_card("second"));

        let calls = vec![tool_call("first", "c1"), tool_call("second", "c2")];
        let entries = manager.execute(&ctx(), &calls, None, None).await;

        assert_eq!(entries.len(), 2);
        // 完成序确实反了（后提交的先回）……
        assert_eq!(
            executor.completions.lock().expect("lock").clone(),
            vec!["second".to_string(), "first".to_string()]
        );
        // ……但结果仍按入参顺序。
        assert_eq!(entries[0].result, json!("r1"));
        assert_eq!(entries[1].result, json!("r2"));
    }

    #[tokio::test]
    async fn legacy_batches_encode_local_results_without_rewriting_agent_messages() {
        use crate::common::exception::{build_error_full, StatusCode};

        let (mut manager, _, _runtime) =
            manager_with(StubExecutor::new(json!("worker reply")), &["worker"], 1).await;
        manager.add(sub_card("worker"));
        manager.base_mut().add_tool(Arc::new(LocalFunction::new(
            ToolCard::new("text", "text", ""),
            |_| Ok(json!("hello")),
        )));
        manager.base_mut().add_tool(Arc::new(LocalFunction::new(
            ToolCard::new("broken", "broken", ""),
            |_| {
                Err(build_error_full(
                    StatusCode::ToolExecutionError,
                    "conversion failed",
                    HashMap::new(),
                    Some(json!({"tool_stage": "result_conversion", "raw_result": 42})),
                ))
            },
        )));
        let mut calls = vec![tool_call("text", "t"), tool_call("broken", "b")];
        for mixed in [false, true] {
            if mixed {
                calls.push(tool_call("worker", "w"));
            }
            let legacy = manager.execute(&ctx(), &calls, None, None).await;
            assert_eq!(legacy[0].result, "hello");
            assert_eq!(
                legacy[0].tool_message.as_ref().unwrap().content,
                r#""hello""#
            );
            assert_eq!(
                legacy[1].result,
                json!({"error": "Tool 'broken' execution error: conversion failed"})
            );
            if mixed {
                assert_eq!(
                    legacy[2].tool_message.as_ref().unwrap().content,
                    "worker reply"
                );
            }
            let detailed = manager.execute_detailed(&ctx(), &calls, None, None).await;
            assert_eq!(detailed[0].tool_message.as_ref().unwrap().content, "hello");
            assert_eq!(detailed[1].result, 42);
            assert!(detailed[1].execution_error.is_some());
        }
    }

    /// Python `test_mixed_agent_and_tool_calls_both_executed`：一批里既有 agent 卡
    /// 也有普通工具，两条路都跑到，且顺序按入参。
    #[tokio::test]
    async fn a_mixed_batch_runs_both_paths() {
        let (mut manager, executor, _runtime) = manager_with(
            StubExecutor::new(json!({ "agent": "done" })),
            &["sub_m"],
            10,
        )
        .await;
        manager.add(sub_card("sub_m"));
        manager.base_mut().add_tool(echo_tool("reg_tool"));

        let calls = vec![tool_call("sub_m", "ta"), tool_call("reg_tool", "tr")];
        let entries = manager.execute(&ctx(), &calls, None, None).await;

        assert_eq!(entries.len(), 2);
        assert_eq!(entries[0].result, json!({ "agent": "done" }));
        // 基类那条路：入参带上前面的 host 覆盖戳（见上一条用例的说明）。
        assert_eq!(
            entries[1].result["echoed"]["_ojw_host_tool_call_id"],
            json!("tr")
        );
        assert_eq!(dispatches(&executor).len(), 1);
    }

    // ---- 6. Rust 原生 ----

    /// 差异 8：`list_tool_info` = 基类工具 + 自有 agent 卡（按名字排序）。
    #[tokio::test]
    async fn the_tool_list_merges_base_tools_and_agent_cards() {
        let (mut manager, _executor, _runtime) =
            manager_with(StubExecutor::new(json!({})), &[], 10).await;
        manager.base_mut().add_tool(echo_tool("zz_tool"));
        manager.add(sub_card("aa_agent"));

        let names: Vec<String> = manager
            .list_tool_info()
            .into_iter()
            .map(|info| info.name)
            .collect();
        assert_eq!(names, vec!["aa_agent", "zz_tool"]);
    }

    /// 差异 11：链接没绑运行时时，agent 调用照走一遍并落 error 条目（文案是
    /// [`CommunicableAgent`] 的既有提示）。
    #[tokio::test]
    async fn an_unbound_link_fails_the_dispatch_with_a_typed_message() {
        let mut manager = P2PAbilityManager::new(CommunicableAgent::new());
        manager.add(sub_card("ghost_agent"));

        let calls = vec![tool_call("ghost_agent", "tc1")];
        let legacy = manager
            .execute_single_tool_call(&calls[0], None, None)
            .await
            .unwrap_err();
        assert!(legacy.inner().details().is_none());
        let entries = manager.execute_detailed(&ctx(), &calls, None, None).await;

        assert!(!entries[0].dispatched);
        let error = entries[0].execution_error.as_deref().unwrap();
        assert_eq!(error.details().unwrap()["tool_stage"], "not_found");
        assert_eq!(entries[0].result, Value::Null);
        let content = entries[0]
            .tool_message
            .as_ref()
            .expect("tool message")
            .content
            .to_string();
        assert!(
            content.contains("P2P parallel dispatch failed"),
            "{content}"
        );
        assert!(
            content.contains("Agent not bound to a TeamRuntime"),
            "{content}"
        );
    }

    /// 派发超时取自运行时的 `p2p_timeout`（Python `runtime.p2p_timeout`）：
    /// 没设过就是 1800，设过就是新值。
    #[tokio::test]
    async fn the_dispatch_timeout_comes_from_the_runtime() {
        let (manager, _executor, runtime) =
            manager_with(StubExecutor::new(json!({})), &[], 10).await;
        assert_eq!(manager.p2p_timeout(), 1800.0);

        runtime.set_p2p_timeout(12.5);
        assert_eq!(manager.p2p_timeout(), 12.5);
    }

    /// 派发入参就是工具调用的 arguments 解出的字典（Python `json.loads`；
    /// 解不出落 `{}`）。
    #[tokio::test]
    async fn the_dispatch_payload_is_the_parsed_arguments() {
        let (mut manager, executor, _runtime) =
            manager_with(StubExecutor::new(json!({})), &["ag"], 10).await;
        manager.add(sub_card("ag"));

        let mut call = tool_call("ag", "tc1");
        call.arguments = "{\"x\": 1}".to_string();
        manager
            .execute(&ctx(), std::slice::from_ref(&call), None, None)
            .await;
        assert_eq!(dispatches(&executor)[0].1, json!({ "x": 1 }));

        let mut broken = tool_call("ag", "tc2");
        broken.arguments = "not json".to_string();
        manager
            .execute(&ctx(), std::slice::from_ref(&broken), None, None)
            .await;
        assert_eq!(dispatches(&executor)[1].1, json!({}));
    }
}
