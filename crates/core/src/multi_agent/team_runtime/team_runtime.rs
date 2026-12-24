//! `TeamRuntime` — 自洽的多 agent 通信运行时（M12）。
//!
//! 移植 Python `openjiuwen.core.multi_agent.team_runtime.team_runtime`
//! （`team_runtime.py`，491 行）：`RuntimeConfig` + `TeamRuntime`。
//!
//! 职责（Python 类文档）：管 [AgentCard] 注册、包一层 provider、把 P2P（`send`）
//! 与 Pub-Sub（`publish`/`subscribe`）经 [`MessageBus`] 露出；可独立使用，也可作
//! 为 `BaseTeam`（M13）的骨架。**topic 命名、懒订阅、应答、扇出全在总线里**，
//! 本文件只管"校验 + 委托 + 卡表 + 团队会话绑定"。
//!
//! | Python | Rust | 说明 |
//! |---|---|---|
//! | `RuntimeConfig` | [`RuntimeConfig`] | pydantic → serde，字段同名 |
//! | `TeamRuntime.__init__` | [`TeamRuntime::new`] / [`TeamRuntime::new_with_ports`] | 返回 `Arc<Self>`，见差异 1 |
//! | `start` / `stop` / `_ensure_started` | 同名方法 | `_ensure_started` 转私有 |
//! | `register_agent` / `unregister_agent` | 同名方法 | 注册走 A 类端口，见差异 2 |
//! | `_wrap_provider` | `wrap_provider`（私有） | 自动绑定走类型擦除口，见差异 3 |
//! | `bind_team_session` / `unbind_team_session` / `get_team_session` | 同名方法 | M10 的 [`TeamSessionLookup`] 缝的真身 |
//! | `send` / `publish` / `subscribe` / `unsubscribe` | 同名方法 | 校验 + 委托总线 |
//! | `cleanup_session` / `list_subscriptions` / `get_subscription_count` | 同名方法 | 直接转发给总线（同步转发，见差异 2） |
//! | `__aenter__` / `__aexit__` | **无** | 见差异 6 |
//!
//! # 与 Python 的差异
//!
//! 1. **`new` 返回 `Arc<Self>`，运行时查找句柄持 `Weak`**。Python 在
//!    `__init__` 里 `MessageBus(config=…, runtime=self)` 直接持**强引用**自指
//!    （`team_runtime.py:78`）——Python 有 GC 兜环，Rust 的 `Arc` 没有：
//!    `TeamRuntime → MessageBus → 查找句柄 → TeamRuntime` 会成强环而**永不析构**。
//!    故 Rust 用 `Arc::new_cyclic` 建对象，把 `Weak<Self>` 包成
//!    [`RuntimeLookup`] 装进总线的 `runtime` 槽；运行时析构后查找退化为"查无"
//!    （等价于总线未装运行时的 `NoTeamSessionLookup`）。语义上与 Python 一致。
//! 2. **`register_agent` 是 `async`**：Python 的 `Runner.resource_mgr.add_agent`
//!    是同步方法（pydantic 之外无锁），Rust 的 A 类端口
//!    （[`GlobalAgentRegistry`]）背靠 `tokio::sync::RwLock`，取写锁要 await。
//!    另：Python 那条 `result.is_err()` → "已在 ResourceMgr，复用"的 debug 分支
//!    在 Rust 注册表里没有对应物（重复注册即覆盖，不返回 `Err`），故不移植该分支。
//!    `subscribe` / `unsubscribe` 同理保持 `async`（Python 是 `async def`，
//!    调用点一律 `.await`；Rust 侧的订阅表是同步 `std::sync::RwLock`，
//!    函数体内无 await 点）。
//! 3. **自动绑定走类型擦除口**（M13 补齐 M12 顺延的 `_wrap_provider`）：Python 的
//!    包装器在 agent 创建后判 `isinstance(agent, CommunicableAgent)` 再
//!    `bind_runtime(runtime, agent_id)`。Rust 无运行时类型判断，改由
//!    [`BaseAgent::mixin_state_mut`] 取回混入状态再 `downcast_mut` 成
//!    [`CommunicableAgent`]（`react_agent` 不得命名本层类型，故那个口返回
//!    `&mut dyn Any`）；不是混入 agent 的照 Python 记一条 warning。
//!    `isinstance` 的等价物是 [`TeamRuntime::wrap_provider`]，`register_agent`
//!    与 `register_agent_with` 都先过它。因此两个方法（连同 M12 私有缝）的接收者
//!    是 `self: &Arc<Self>`——包装器要持 `Weak<TeamRuntime>`（见 M13 差异 1）。
//! 4. **超时与一般失败合流**：Python 分 `except asyncio.TimeoutError`（"Message
//!    from '{sender}' to '{recipient}' timed out after {timeout}s"）与
//!    `except Exception`（"Failed to send message …: {e}"）两条文案，但**码值同为
//!    132002**。Rust 总线的超时同样是 110213 的 `BaseError`（与应答通道关闭同码，
//!    见 M11 模块文档差异 3），运行时无法按类型分岔，故统一走 generic 分支；
//!    超时细节经 `{e}` 原样保留（总线文案含 "P2P message timeout after …"）。
//! 5. **`register_agent_with` 是测试缝**：Python 用例靠
//!    `patch.dict(sys.modules, {"openjiuwen.core.runner": fake})` 打桩 runner，
//!    Rust 侧把"注册表"提成参数（`None` 即"没有 runner"），公开的
//!    [`TeamRuntime::register_agent`] 传进程全局的
//!    [`global_agent_registry::global`]。
//! 6. **无异步上下文管理器**：Rust 没有 `__aenter__`/`__aexit__` 的等价物，
//!    生命周期由显式 `start`/`stop` 承担（RAII 守卫见方案 §6 的
//!    `TeamSessionGuard`，M13 落地）。对应用例
//!    `test_async_context_manager_starts_and_stops` 记为**不移植**。
//! 7. **锁的选型照 Python 原样**：卡表与会话表是同步方法里的短临界区，用
//!    `std::sync::Mutex`（不跨 await，与 M10/M11 的订阅表同款毒化安全读法）；
//!    `_start_lock` 对应 `asyncio.Lock`，用 `tokio::sync::Mutex`。
//! 8. **`p2p_timeout` 存 `Mutex<f64>`**：Python 是可读可写属性，`set_p2p_timeout`
//!    是同步方法（`hierarchical_team.py:64` 在构造期调用），Rust 用 `&self` +
//!    内部可变性保持同一调用形态。
//!
//! 层位：第 4 层（随 `multi_agent`）；注册走 A 类端口
//! （[`crate::global_resource_registry`]），**不**命名 `crate::runner`——由
//! `tests/arch_multi_agent_layers.rs` 断言 1 把守。

use std::collections::HashMap;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, Weak};

use serde::{Deserialize, Serialize};
use serde_json::Value;
use tokio::sync::Mutex as AsyncMutex;
use tokio::sync::RwLock;

use crate::common::exception::{build_error_with_kv, BaseError, StatusCode};
use crate::global_resource_registry::{agents as global_agent_registry, GlobalAgentRegistry};
use crate::multi_agent::team_runtime::communicable_agent::CommunicableAgent;
use crate::multi_agent::team_runtime::message_bus::{MessageBus, MessageBusConfig};
use crate::multi_agent::team_runtime::message_router::TeamSessionLookup;
use crate::multi_agent_bridge::{self, TeamAgentExecutor, TeamEvents};
use crate::session::agent_team::TeamSession;
use crate::agent_base::agent_card::AgentCard;
use crate::agent_base::base_agent::{AgentFactory, BaseAgent};

/// `RuntimeConfig.team_id` 的缺省值（Python `team_runtime.py:37`）。
const DEFAULT_TEAM_ID: &str = "default";
/// `RuntimeConfig.p2p_timeout` 的缺省值（Python `team_runtime.py:46`，30 分钟，
/// 够跑嵌套的多 agent LLM 链）。
const DEFAULT_P2P_TIMEOUT: f64 = 1800.0;

fn default_team_id() -> String {
    DEFAULT_TEAM_ID.to_string()
}

fn default_p2p_timeout() -> f64 {
    DEFAULT_P2P_TIMEOUT
}

/// 多 agent 运行时配置（Python `RuntimeConfig`）。
///
/// Python 侧是 pydantic 模型，Rust 保持普通数据 + 公共字段（与
/// [`crate::multi_agent::config::TeamConfig`] 同款）：运行时持有一份，构造期读一次。
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct RuntimeConfig {
    /// topic 隔离用的团队 id（Python `team_id`，缺省 `"default"`）。
    #[serde(default = "default_team_id")]
    pub team_id: String,
    /// 消息总线配置（Python `message_bus: Optional[MessageBusConfig]`）。
    /// `None` 表示"用缺省配置"——运行时会补一份，并把 `team_id` 写成自己的
    /// （见 [`TeamRuntime::new`]）。
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub message_bus: Option<MessageBusConfig>,
    /// 缺省 P2P 超时秒数（Python `p2p_timeout`，缺省 1800.0）。
    /// `HierarchicalTeam` / `P2PAbilityManager` 未显式给超时的时候用它。
    #[serde(default = "default_p2p_timeout")]
    pub p2p_timeout: f64,
}

impl Default for RuntimeConfig {
    fn default() -> Self {
        Self {
            team_id: default_team_id(),
            message_bus: None,
            p2p_timeout: default_p2p_timeout(),
        }
    }
}

/// 交给 [`MessageBus`] 的运行时查找句柄（[`TeamSessionLookup`] 的真身）。
///
/// 只持 [`Weak`]——强引用的自指环会让 `TeamRuntime` 永不析构（差异 1）。
/// 升级失败（运行时已析构）即"查无"，与 [`MessageBus`] 未装运行时的语义一致。
struct RuntimeLookup {
    runtime: Weak<TeamRuntime>,
}

impl TeamSessionLookup for RuntimeLookup {
    fn get_team_session(&self, session_id: Option<&str>) -> Option<Arc<TeamSession>> {
        self.runtime
            .upgrade()
            .and_then(|runtime| runtime.get_team_session(session_id))
    }
}

/// 区分本地拒绝和已委托消息总线但无法确认执行结果的失败。
pub(in crate::multi_agent) struct P2pSendFailure {
    pub(in crate::multi_agent) error: BaseError,
    pub(in crate::multi_agent) dispatch_attempted: bool,
}

impl P2pSendFailure {
    pub(super) fn rejected(error: BaseError) -> Self {
        Self {
            error,
            dispatch_attempted: false,
        }
    }
}

/// 自洽的多 agent 通信运行时（Python `TeamRuntime`）。
///
/// ```ignore
/// let runtime = TeamRuntime::new(None);
/// runtime.register_agent(card, factory).await?;
/// runtime.start().await;
/// let reply = runtime.send(payload, "reviewer", "coder", None, None).await?;
/// ```
pub struct TeamRuntime {
    /// 构造期定下的配置（Python `self._config`；`message_bus` 已补全并写入
    /// 自己的 `team_id`，与 Python 在 `__init__` 里的就地改写等价）。
    config: RuntimeConfig,
    /// topic 命名空间（Python `self._team_id`）。
    team_id: String,
    /// 已注册 agent 的卡表（Python `self._agent_cards`）。
    agent_cards: Mutex<HashMap<String, AgentCard>>,
    /// 消息总线（Python `self._message_bus`）。
    message_bus: Arc<MessageBus>,
    /// 活动团队会话（Python `self._active_team_sessions`）——M10 的
    /// [`TeamSessionLookup`] 缝读的就是这张表。
    active_team_sessions: Mutex<HashMap<String, Arc<TeamSession>>>,
    /// 运行标志（Python `self._running`）。
    running: AtomicBool,
    /// 首次使用时的启动锁（Python `self._start_lock`，`asyncio.Lock`）。
    start_lock: AsyncMutex<()>,
    /// 缺省 P2P 超时（Python `self._p2p_timeout`）。
    p2p_timeout: Mutex<f64>,
}

impl TeamRuntime {
    /// Build a runtime that takes its routing ports from the process-global
    /// [`multi_agent_bridge`] (Python `TeamRuntime(config)`).
    ///
    /// Returns `Arc<Self>` because the bus needs a handle back to this runtime
    /// (差异 1).
    pub fn new(config: Option<RuntimeConfig>) -> Arc<Self> {
        Self::new_with_ports(
            config,
            multi_agent_bridge::executor(),
            multi_agent_bridge::events(),
        )
    }

    /// Build a runtime with explicit routing ports (the bridge slots are
    /// process-global one-shot `OnceLock`s, so tests inject their `Runner`
    /// stand-ins here — same seam as [`MessageBus::new_with_ports`]).
    pub(crate) fn new_with_ports(
        config: Option<RuntimeConfig>,
        executor: Option<Arc<dyn TeamAgentExecutor>>,
        events: Option<Arc<dyn TeamEvents>>,
    ) -> Arc<Self> {
        Arc::new_cyclic(|weak| {
            // Python: 缺省补一份 `MessageBusConfig()`，再把总线的 `team_id`
            // 写成运行时的 team_id（`team_runtime.py:73-75`）。**注意**：改写
            // 的是配置里那份总线配置本身，`self._config.message_bus` 与总线
            // 所见保持一致。
            let mut config = config.unwrap_or_default();
            let team_id = config.team_id.clone();
            let mut bus_config = config.message_bus.take().unwrap_or_default();
            bus_config.team_id = Some(team_id.clone());
            let message_bus = Arc::new(MessageBus::new_with_ports(
                Some(bus_config.clone()),
                Some(Arc::new(RuntimeLookup {
                    runtime: weak.clone(),
                })),
                executor,
                events,
            ));
            config.message_bus = Some(bus_config);
            let p2p_timeout = config.p2p_timeout;

            log::info!("[TeamRuntime] Initialized with team_id: {team_id}");
            Self {
                config,
                team_id,
                agent_cards: Mutex::new(HashMap::new()),
                message_bus,
                active_team_sessions: Mutex::new(HashMap::new()),
                running: AtomicBool::new(false),
                start_lock: AsyncMutex::new(()),
                p2p_timeout: Mutex::new(p2p_timeout),
            }
        })
    }

    // ========== Lifecycle ==========

    /// Whether the runtime is started (Python `is_running`).
    pub fn is_running(&self) -> bool {
        self.running.load(Ordering::SeqCst)
    }

    /// 缺省 P2P 超时秒数（Python `p2p_timeout` 属性）。
    pub fn p2p_timeout(&self) -> f64 {
        *self
            .p2p_timeout
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
    }

    /// 改写缺省 P2P 超时（Python `set_p2p_timeout`；`HierarchicalTeam` 用它把
    /// config 级超时透传给子 agent 派发）。
    pub fn set_p2p_timeout(&self, timeout: f64) {
        *self
            .p2p_timeout
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner()) = timeout;
    }

    /// 构造期定下的配置（Rust 原生访问器；Python 侧只经私有 `_config` 暴露）。
    pub fn config(&self) -> &RuntimeConfig {
        &self.config
    }

    /// topic 命名空间（Rust 原生访问器；Python 侧是私有 `_team_id`）。
    pub fn team_id(&self) -> &str {
        &self.team_id
    }

    /// 消息总线（Rust 原生访问器；Python 侧是私有 `_message_bus`，
    /// 但 `hierarchical` 系列会拿它查订阅表）。
    pub fn message_bus(&self) -> &Arc<MessageBus> {
        &self.message_bus
    }

    /// Start the runtime (Python `start`).
    ///
    /// The flag flips **after** the bus starts, mirroring Python's ordering
    /// (`team_runtime.py:114-121`); `ensure_started` is what serializes
    /// concurrent first uses.
    pub async fn start(&self) {
        if self.running.load(Ordering::SeqCst) {
            log::warn!("[TeamRuntime] Already running");
            return;
        }
        self.message_bus.start().await;
        self.running.store(true, Ordering::SeqCst);
        log::info!("[TeamRuntime] Started");
    }

    /// Stop the runtime (Python `stop`).
    pub async fn stop(&self) {
        if !self.running.load(Ordering::SeqCst) {
            return;
        }
        log::info!("[TeamRuntime] Stopping...");
        self.running.store(false, Ordering::SeqCst);
        self.message_bus.stop().await;
        log::info!("[TeamRuntime] Stopped");
    }

    /// Start on first use (Python `_ensure_started`, double-checked under
    /// [`Self::start_lock`]).
    async fn ensure_started(&self) {
        if self.running.load(Ordering::SeqCst) {
            return;
        }
        let _guard = self.start_lock.lock().await;
        if !self.running.load(Ordering::SeqCst) {
            self.start().await;
        }
    }

    // ========== Agent Registration ==========

    /// Register an agent by card + factory (Python `register_agent`).
    ///
    /// Stores the card locally and adds the **wrapped** provider to the
    /// process-global [`GlobalAgentRegistry`] (Python
    /// `Runner.resource_mgr.add_agent`). The wrapper auto-binds a
    /// [`CommunicableAgent`] on creation (Python `_wrap_provider`, 差异 3).
    pub async fn register_agent(
        self: &Arc<Self>,
        card: AgentCard,
        provider: AgentFactory,
    ) -> Result<(), BaseError> {
        self.register_agent_with(card, provider, global_agent_registry::global())
            .await
    }

    /// [`Self::register_agent`] against an explicit agent registry: `None`
    /// stands for "no runner started" (Python's `Runner.resource_mgr not
    /// available` branch), which is what tests patch in (差异 5).
    pub(crate) async fn register_agent_with(
        self: &Arc<Self>,
        card: AgentCard,
        provider: AgentFactory,
        registry: Option<Arc<RwLock<dyn GlobalAgentRegistry>>>,
    ) -> Result<(), BaseError> {
        let agent_id = card.id().to_string();
        // Python 先把卡存进本地表，再碰 ResourceMgr——注册失败时本地表里
        // 已经有这张卡了（`team_runtime.py:181-183`）。照办。
        self.agent_cards
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
            .insert(agent_id.clone(), card.clone());

        // Python 把 provider 包一层再交给 ResourceMgr（`team_runtime.py:181`）：
        // 创建的 agent 若是混入体，就地绑定本运行时。
        let provider = wrap_provider(self, provider, &agent_id);

        let Some(registry) = registry else {
            let error_msg =
                "Runner.resource_mgr not available: no runner has been started".to_string();
            log::error!("[TeamRuntime] {error_msg}");
            return Err(build_error_with_kv(
                StatusCode::AgentGroupAddRuntimeError,
                "",
                &[("error_msg", Value::from(error_msg))],
            ));
        };
        // Python 不带 tag：`add_agent(card, wrapped_provider)`。
        registry.write().await.add_agent(card, provider, "");
        log::info!("[TeamRuntime] Registered agent: {agent_id}");
        Ok(())
    }

    /// Remove an agent from this runtime (Python `unregister_agent`).
    ///
    /// Clears the local card and every topic subscription. Does **not**
    /// unregister from the registry (the agent may be shared).
    pub fn unregister_agent(&self, agent_id: &str) -> Option<AgentCard> {
        let removed = self
            .agent_cards
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
            .remove(agent_id);
        if removed.is_some() {
            self.message_bus.remove_all_subscriptions(agent_id);
            log::info!("[TeamRuntime] Unregistered agent: {agent_id}");
        }
        removed
    }

    /// Whether `agent_id` is registered in this runtime (Python `has_agent`).
    pub fn has_agent(&self, agent_id: &str) -> bool {
        self.agent_cards
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
            .contains_key(agent_id)
    }

    /// The card of a registered agent (Python `get_agent_card`).
    pub fn get_agent_card(&self, agent_id: &str) -> Option<AgentCard> {
        self.agent_cards
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
            .get(agent_id)
            .cloned()
    }

    /// Every registered agent id (Python `list_agents`; Python 是插入序 dict，
    /// Rust 侧顺序不保证——调用方按集合语义使用，见 M12 用例）。
    pub fn list_agents(&self) -> Vec<String> {
        self.agent_cards
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
            .keys()
            .cloned()
            .collect()
    }

    /// Number of registered agents (Python `get_agent_count`).
    pub fn get_agent_count(&self) -> usize {
        self.agent_cards
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
            .len()
    }

    // ========== Team sessions ==========

    /// Clean up all bus state for a finished session (Python
    /// `cleanup_session`).
    pub async fn cleanup_session(&self, session_id: &str) {
        self.message_bus.cleanup_session(session_id).await;
    }

    /// Bind a live team session (Python `bind_team_session`; the router reads it
    /// back through [`TeamSessionLookup`] when an envelope carries a session id).
    pub fn bind_team_session(&self, session: Arc<TeamSession>) {
        self.active_team_sessions
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
            .insert(session.get_session_id().to_string(), session);
    }

    /// Unbind a team session (Python `unbind_team_session`).
    pub fn unbind_team_session(&self, session_id: &str) {
        self.active_team_sessions
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
            .remove(session_id);
    }

    /// The active team session for `session_id` (Python `get_team_session`):
    /// `None` for `session_id == None` and for an unbound id.
    pub fn get_team_session(&self, session_id: Option<&str>) -> Option<Arc<TeamSession>> {
        let session_id = session_id?;
        self.active_team_sessions
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
            .get(session_id)
            .cloned()
    }

    // ========== Subscription query ==========

    /// Subscription state for debugging (Python `list_subscriptions`).
    pub fn list_subscriptions(&self, agent_id: Option<&str>) -> Value {
        self.message_bus.list_subscriptions(agent_id)
    }

    /// Total number of active topic subscriptions (Python
    /// `get_subscription_count`).
    pub fn get_subscription_count(&self) -> usize {
        self.message_bus.get_subscription_count()
    }

    // ========== Message communication ==========

    /// Send a P2P message to a registered agent and await its response
    /// (Python `send`).
    ///
    /// Validation order mirrors Python exactly: `sender` / `recipient` must be
    /// non-empty and the recipient must be registered, then `_ensure_started`,
    /// then the bus.
    pub async fn send(
        &self,
        message: Value,
        recipient: &str,
        sender: &str,
        session_id: Option<&str>,
        timeout: Option<f64>,
    ) -> Result<Value, BaseError> {
        self.send_with_metadata(
            message,
            recipient,
            sender,
            session_id,
            timeout,
            HashMap::new(),
        )
        .await
    }

    /// [`Self::send`] with envelope metadata (P3.4 task correlation). The
    /// router copies these keys onto the worker session state.
    pub async fn send_with_metadata(
        &self,
        message: Value,
        recipient: &str,
        sender: &str,
        session_id: Option<&str>,
        timeout: Option<f64>,
        metadata: HashMap<String, Value>,
    ) -> Result<Value, BaseError> {
        self.send_with_metadata_detailed(message, recipient, sender, session_id, timeout, metadata)
            .await
            .map_err(|failure| failure.error)
    }

    // 派发状态与真正决定发送的路由检查共用一次查询，避免并发注册使预查结果失效。
    pub(super) async fn send_with_metadata_detailed(
        &self,
        message: Value,
        recipient: &str,
        sender: &str,
        session_id: Option<&str>,
        timeout: Option<f64>,
        metadata: HashMap<String, Value>,
    ) -> Result<Value, P2pSendFailure> {
        let reject = |reason: &str| P2pSendFailure::rejected(execution_error(reason));
        if sender.is_empty() {
            return Err(reject("sender is required for message tracing"));
        }
        if recipient.is_empty() {
            return Err(reject("recipient is required"));
        }
        if !self.has_agent(recipient) {
            return Err(reject(&format!(
                "Recipient '{recipient}' not registered in runtime"
            )));
        }

        self.ensure_started().await;
        self.message_bus
            .send_with_metadata(
                message,
                recipient,
                Some(sender),
                session_id,
                timeout,
                metadata,
            )
            .await
            .map_err(|error| {
                // Python 分 TimeoutError / Exception 两条文案，码值同为 132002；
                // Rust 侧合流为 generic 分支（差异 4）。Python 在 except 里
                // 记一条 error 日志，照办。
                let error_msg =
                    format!("Failed to send message from '{sender}' to '{recipient}': {error}");
                log::error!("[TeamRuntime] {error_msg}");
                P2pSendFailure {
                    error: execution_error(&error_msg),
                    dispatch_attempted: true,
                }
            })
    }

    /// Publish a message to a topic (Python `publish`）。
    pub async fn publish(
        &self,
        message: Value,
        topic_id: &str,
        sender: &str,
        session_id: Option<&str>,
    ) -> Result<(), BaseError> {
        if sender.is_empty() {
            return Err(execution_error("sender is required for message tracing"));
        }
        if topic_id.is_empty() {
            return Err(execution_error("topic_id is required"));
        }

        self.ensure_started().await;
        self.message_bus
            .publish(message, topic_id, Some(sender), session_id)
            .await
            .map_err(|error| {
                let error_msg = format!(
                    "Failed to publish message from '{sender}' to topic '{topic_id}': {error}"
                );
                log::error!("[TeamRuntime] {error_msg}");
                execution_error(&error_msg)
            })
    }

    /// Subscribe an agent to a topic pattern (Python `subscribe`; no
    /// `_ensure_started` — Python doesn't start the runtime here either).
    pub async fn subscribe(&self, agent_id: &str, topic: &str) -> Result<(), BaseError> {
        if agent_id.is_empty() {
            return Err(execution_error("agent_id is required for subscription"));
        }
        if topic.is_empty() {
            return Err(execution_error("topic is required for subscription"));
        }
        self.message_bus.add_subscription(agent_id, topic);
        log::debug!("[TeamRuntime] Subscribed: {agent_id} -> {topic}");
        Ok(())
    }

    /// Unsubscribe an agent from a topic pattern (Python `unsubscribe`).
    pub async fn unsubscribe(&self, agent_id: &str, topic: &str) -> Result<(), BaseError> {
        if agent_id.is_empty() {
            return Err(execution_error("agent_id is required for unsubscription"));
        }
        if topic.is_empty() {
            return Err(execution_error("topic is required for unsubscription"));
        }
        self.message_bus.remove_subscription(agent_id, topic);
        log::debug!("[TeamRuntime] Unsubscribed: {agent_id} -> {topic}");
        Ok(())
    }
}

/// Python `_wrap_provider`（`team_runtime.py:214-252`）：把工厂包一层，agent
/// 创建出来先做自动绑定，再原样交回。
///
/// 包装器持 `Weak<TeamRuntime>`——它会被存进进程全局的注册表，强引用会让运行时
/// 永不析构（M13 差异 1）；运行时已析构时跳过绑定并记一条 warning。
fn wrap_provider(
    runtime: &Arc<TeamRuntime>,
    provider: AgentFactory,
    agent_id: &str,
) -> AgentFactory {
    let weak = Arc::downgrade(runtime);
    let agent_id = agent_id.to_string();
    Arc::new(move || {
        let mut agent = provider();
        match weak.upgrade() {
            Some(runtime) => bind_communicable(agent.as_mut(), &runtime, &agent_id),
            None => log::warn!(
                "[TeamRuntime] Agent '{agent_id}' was created after its runtime was dropped; \
                 runtime auto-bind skipped"
            ),
        }
        agent
    })
}

/// Python 包装器里的 `isinstance(agent, CommunicableAgent)` 分支：混入体就地
/// `bind_runtime`，其它 agent 照 Python 记一条 warning（send/publish/subscribe/
/// unsubscribe 在这个 agent 上不可用）。
fn bind_communicable(agent: &mut dyn BaseAgent, runtime: &Arc<TeamRuntime>, agent_id: &str) {
    let Some(state) = agent.mixin_state_mut() else {
        log::warn!(
            "[TeamRuntime] Agent '{agent_id}' does not inherit from CommunicableAgent. \
             Methods send(), publish(), subscribe(), unsubscribe() will not be available \
             on this agent."
        );
        return;
    };
    match state.downcast_mut::<CommunicableAgent>() {
        Some(mixin) => {
            mixin.bind_runtime(runtime, agent_id);
            log::debug!("[TeamRuntime] Auto-bound runtime to CommunicableAgent '{agent_id}'");
        }
        None => log::warn!(
            "[TeamRuntime] Agent '{agent_id}' exposes a mixin state that is not a \
             CommunicableAgent; runtime auto-bind skipped"
        ),
    }
}

/// Python `build_error(StatusCode.AGENT_TEAM_EXECUTION_ERROR, error_msg=…)`：
/// 模板渲染（Rust 侧是 D8 的同族文案 "agent group execution error, reason: …"）。
///
/// 与 Python 一样**只造错、不记日志**——Python 的校验失败是裸 `raise`，
/// 只有 `except` 分支才 `logger.error`。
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
    use std::sync::Mutex as StdMutex;
    use std::time::Duration;

    use crate::multi_agent_bridge::{TeamEvent, TeamEventPayload};
    use crate::runner::ResourceMgr;
    use crate::session::agent_team::create_agent_team_session;
    use crate::session::session::Session;
    use crate::session::stream::OutputSchema;
    use crate::agent_base::ability::BaseAbilityManager;
    use crate::agent_base::prompt_builder::SystemPromptBuilder;
    use crate::agent_base::rail::AgentRail;

    /// One recorded `run_agent` call. `session_*` / `source_team` come from the
    /// built session, which is how the two session paths are told apart
    /// (Python's `_build_agent_session`: a bound team session yields a **child**
    /// session sharing the team's id + `source_*` tags).
    struct Call {
        agent_id: String,
        inputs: Value,
        session_id: Option<String>,
        session_agent: Option<String>,
        source_team: Option<String>,
    }

    /// Stand-in for `Runner.run_agent`: records calls and answers with
    /// `"{agent_id}-response"`.
    #[derive(Default)]
    struct StubExecutor {
        calls: StdMutex<Vec<Call>>,
        /// Never answers — for the P2P timeout path.
        silent: bool,
    }

    #[async_trait::async_trait]
    impl TeamAgentExecutor for StubExecutor {
        async fn run_agent(
            &self,
            agent_id: &str,
            inputs: Value,
            session: Option<Session>,
        ) -> Result<Value, BaseError> {
            if self.silent {
                futures::future::pending::<()>().await;
                unreachable!("pending future never resolves")
            }
            let session_id = session
                .as_ref()
                .map(|session| session.get_session_id().to_string());
            let session_agent = session
                .as_ref()
                .and_then(|session| session.agent_id().map(str::to_string));
            let source_team = session
                .as_ref()
                .and_then(|session| session.source_metadata().get("source_team_id"))
                .and_then(Value::as_str)
                .map(str::to_string);
            self.calls.lock().expect("lock").push(Call {
                agent_id: agent_id.to_string(),
                inputs,
                session_id,
                session_agent,
                source_team,
            });
            Ok(Value::from(format!("{agent_id}-response")))
        }
    }

    /// Records every emitted event.
    #[derive(Default)]
    struct StubEvents {
        seen: StdMutex<Vec<(TeamEvent, TeamEventPayload)>>,
    }

    #[async_trait::async_trait]
    impl TeamEvents for StubEvents {
        async fn emit(&self, event: TeamEvent, payload: TeamEventPayload) {
            self.seen.lock().expect("lock").push((event, payload));
        }
    }

    /// Python `_make_card`.
    fn card(agent_id: &str) -> AgentCard {
        AgentCard::new(agent_id, agent_id, "test agent")
    }

    /// Python `_default_provider` stand-in: 这些用例只关心"注册"这一步，工厂
    /// 会被包装（M13 起 `register_agent` 一律包），但**没人调用**它——被叫到就
    /// 说明用例走到了不该走的分支。
    fn provider_not_called() -> AgentFactory {
        Arc::new(|| panic!("provider must not be called by this test"))
    }

    /// The `Runner.resource_mgr` analogue: a local A-class registry.
    fn new_registry() -> Arc<RwLock<ResourceMgr>> {
        Arc::new(RwLock::new(ResourceMgr::new()))
    }

    /// 最小 agent 桩：`comm = Some(..)` 时它就是 Python 的
    /// `class _CommAgent(CommunicableAgent, BaseAgent)`，`None` 时是普通 agent。
    /// 混入状态经 [`BaseAgent::mixin_state_mut`] 露给运行时包装器（M13 差异 3）。
    struct StubAgent {
        card: AgentCard,
        ability: BaseAbilityManager,
        prompt: SystemPromptBuilder,
        comm: Option<CommunicableAgent>,
    }

    impl StubAgent {
        fn new(agent_id: &str, communicable: bool) -> Self {
            Self {
                card: AgentCard::new(agent_id, agent_id, "test agent"),
                ability: BaseAbilityManager::new(),
                prompt: SystemPromptBuilder::new(),
                comm: communicable.then(CommunicableAgent::new),
            }
        }
    }

    #[async_trait::async_trait]
    impl BaseAgent for StubAgent {
        fn card(&self) -> &AgentCard {
            &self.card
        }
        fn ability_manager(&self) -> &BaseAbilityManager {
            &self.ability
        }
        fn ability_manager_mut(&mut self) -> &mut BaseAbilityManager {
            &mut self.ability
        }
        fn prompt_builder(&self) -> &SystemPromptBuilder {
            &self.prompt
        }
        fn prompt_builder_mut(&mut self) -> &mut SystemPromptBuilder {
            &mut self.prompt
        }
        async fn register_rail(&mut self, _rail: Box<dyn AgentRail>) -> Result<(), BaseError> {
            Ok(())
        }
        async fn invoke(
            &mut self,
            _inputs: Value,
            _session: Option<Session>,
        ) -> Result<Value, BaseError> {
            Ok(Value::from(format!("{}-response", self.card.id())))
        }
        fn stream(
            self: Box<Self>,
            _inputs: Value,
            _session: Option<Session>,
        ) -> std::pin::Pin<Box<dyn futures::Stream<Item = OutputSchema> + Send>> {
            drop(self);
            Box::pin(futures::stream::empty())
        }
        fn mixin_state_mut(&mut self) -> Option<&mut dyn std::any::Any> {
            self.comm
                .as_mut()
                .map(|mixin| mixin as &mut dyn std::any::Any)
        }
    }

    /// Python `lambda: MagicMock(spec=[])` 的替身：真的建一个 agent（自动绑定
    /// 用例必须走完"创建 → 绑定"这一段）。
    fn agent_factory(agent_id: &str, communicable: bool) -> AgentFactory {
        let agent_id = agent_id.to_string();
        Arc::new(move || Box::new(StubAgent::new(&agent_id, communicable)) as Box<dyn BaseAgent>)
    }

    fn runtime_with(
        executor: Option<Arc<dyn TeamAgentExecutor>>,
        events: Option<Arc<dyn TeamEvents>>,
    ) -> Arc<TeamRuntime> {
        TeamRuntime::new_with_ports(None, executor, events)
    }

    /// Python `_register`: register `agent_id` against `registry`.
    async fn register(
        runtime: &Arc<TeamRuntime>,
        registry: &Arc<RwLock<ResourceMgr>>,
        agent_id: &str,
    ) {
        runtime
            .register_agent_with(
                card(agent_id),
                provider_not_called(),
                Some(registry.clone()),
            )
            .await
            .expect("registration succeeds");
    }

    /// Poll until `expected` executor calls landed. Pub-Sub delivery is
    /// fire-and-forget (Python returns before the subscriber runs), so tests
    /// cannot assert immediately after `publish`.
    async fn wait_for_calls(executor: &Arc<StubExecutor>, expected: usize) {
        for _ in 0..200 {
            if executor.calls.lock().expect("lock").len() >= expected {
                return;
            }
            tokio::time::sleep(Duration::from_millis(10)).await;
        }
        panic!("timed out waiting for {expected} executor calls");
    }

    // ------------------------------------------------------------------
    // RuntimeConfig (Python `TestRuntimeConfig`)
    // ------------------------------------------------------------------

    /// Python `test_defaults`.
    #[test]
    fn runtime_config_defaults_match_python() {
        let config = RuntimeConfig::default();
        assert_eq!(config.team_id, "default");
        assert!(config.message_bus.is_none());
        assert_eq!(config.p2p_timeout, 1800.0);
    }

    /// Python `test_custom_team_id`.
    #[test]
    fn runtime_config_accepts_a_custom_team_id() {
        let config = RuntimeConfig {
            team_id: "my_team".to_string(),
            ..RuntimeConfig::default()
        };
        assert_eq!(config.team_id, "my_team");
    }

    /// Python `test_custom_message_bus`: the bus config nests inside the runtime
    /// config (and survives a serde round trip).
    #[test]
    fn runtime_config_nests_the_message_bus_config() {
        let bus_config = MessageBusConfig {
            max_queue_size: 50,
            ..MessageBusConfig::default()
        };
        let config = RuntimeConfig {
            team_id: "g".to_string(),
            message_bus: Some(bus_config),
            ..RuntimeConfig::default()
        };
        assert_eq!(
            config
                .message_bus
                .as_ref()
                .expect("bus config")
                .max_queue_size,
            50
        );
        let json = serde_json::to_value(&config).expect("serialize");
        assert_eq!(json["message_bus"]["max_queue_size"], 50);
        let back: RuntimeConfig = serde_json::from_value(json).expect("deserialize");
        assert_eq!(back, config);
    }

    /// Rust-native: an empty / partial JSON object fills Python's defaults
    /// (`team_id` is a `String`, not an `Option`).
    #[test]
    fn runtime_config_fills_defaults_from_partial_json() {
        let config: RuntimeConfig =
            serde_json::from_value(serde_json::json!({})).expect("deserialize");
        assert_eq!(config, RuntimeConfig::default());

        let config: RuntimeConfig =
            serde_json::from_value(serde_json::json!({"team_id": "t"})).expect("deserialize");
        assert_eq!(config.team_id, "t");
        assert_eq!(config.message_bus, None);
        assert_eq!(config.p2p_timeout, 1800.0);
    }

    // ------------------------------------------------------------------
    // Lifecycle (Python `TestTeamRuntimeLifecycle`)
    // ------------------------------------------------------------------

    /// Python `test_start_sets_running`.
    #[tokio::test]
    async fn start_sets_running() {
        let runtime = runtime_with(None, None);
        runtime.start().await;
        assert!(runtime.is_running());
        runtime.stop().await;
    }

    /// Python `test_stop_clears_running`.
    #[tokio::test]
    async fn stop_clears_running() {
        let runtime = runtime_with(None, None);
        runtime.start().await;
        runtime.stop().await;
        assert!(!runtime.is_running());
    }

    /// Python `test_start_is_idempotent`.
    #[tokio::test]
    async fn start_is_idempotent() {
        let runtime = runtime_with(None, None);
        runtime.start().await;
        runtime.start().await;
        assert!(runtime.is_running());
        runtime.stop().await;
    }

    /// Python `test_stop_when_not_running_is_safe`.
    #[tokio::test]
    async fn stop_when_not_running_is_safe() {
        let runtime = runtime_with(None, None);
        runtime.stop().await;
        assert!(!runtime.is_running());
    }

    // Python `test_async_context_manager_starts_and_stops` is **not ported**:
    // `__aenter__`/`__aexit__` have no Rust equivalent (差异 6); the two
    // lifecycle cases above cover the same behaviour through explicit calls.

    // ------------------------------------------------------------------
    // Agent registration (Python `TestTeamRuntimeAgentRegistration`)
    // ------------------------------------------------------------------

    /// Python `test_has_agent_false_before_registration`.
    #[test]
    fn has_agent_is_false_before_registration() {
        let runtime = runtime_with(None, None);
        assert!(!runtime.has_agent("unknown"));
    }

    /// Python `test_register_agent_stores_card`.
    #[tokio::test]
    async fn register_agent_stores_the_card() {
        let runtime = runtime_with(None, None);
        register(&runtime, &new_registry(), "agent_a").await;
        assert!(runtime.has_agent("agent_a"));
    }

    /// Rust-native: the card **and** the factory reach the A-class registry
    /// (Python asserts `mock_rm.add_agent.called`).
    #[tokio::test]
    async fn register_agent_writes_the_card_and_factory_to_the_registry() {
        let runtime = runtime_with(None, None);
        let registry = new_registry();
        register(&runtime, &registry, "agent_a").await;
        assert!(registry.read().await.get_agent_by_id("agent_a").is_some());
        assert_eq!(runtime.get_agent_count(), 1);
    }

    /// Rust-native: `None` registry is Python's `Runner.resource_mgr not
    /// available` branch. The local card stays behind, exactly as in Python
    /// (the card is inserted before the registry is touched).
    #[tokio::test]
    async fn register_agent_without_a_runner_reports_add_runtime_error() {
        let runtime = runtime_with(None, None);
        let error = runtime
            .register_agent_with(card("agent_x"), provider_not_called(), None)
            .await
            .expect_err("no runner must surface");
        assert_eq!(error.status(), StatusCode::AgentGroupAddRuntimeError);
        assert!(
            error
                .message()
                .contains("Runner.resource_mgr not available"),
            "{}",
            error.message()
        );
        assert!(runtime.has_agent("agent_x"));
    }

    /// Python `test_get_agent_card_returns_the_registered_card` (Rust returns a
    /// clone — the card table is behind a mutex).
    #[tokio::test]
    async fn get_agent_card_returns_the_registered_card() {
        let runtime = runtime_with(None, None);
        let expected = card("agent_b");
        runtime
            .register_agent_with(
                expected.clone(),
                provider_not_called(),
                Some(new_registry()),
            )
            .await
            .expect("registration succeeds");
        assert_eq!(runtime.get_agent_card("agent_b").as_ref(), Some(&expected));
    }

    /// Python `test_get_agent_card_returns_none_for_unknown`.
    #[test]
    fn get_agent_card_returns_none_for_unknown() {
        let runtime = runtime_with(None, None);
        assert!(runtime.get_agent_card("ghost").is_none());
    }

    /// Python `test_get_agent_count_increments`.
    #[tokio::test]
    async fn get_agent_count_increments() {
        let runtime = runtime_with(None, None);
        let registry = new_registry();
        assert_eq!(runtime.get_agent_count(), 0);
        register(&runtime, &registry, "a1").await;
        register(&runtime, &registry, "a2").await;
        assert_eq!(runtime.get_agent_count(), 2);
    }

    /// Python `test_list_agents_returns_all_ids`.
    #[tokio::test]
    async fn list_agents_returns_all_ids() {
        let runtime = runtime_with(None, None);
        let registry = new_registry();
        register(&runtime, &registry, "a1").await;
        register(&runtime, &registry, "a2").await;
        let mut ids = runtime.list_agents();
        ids.sort();
        assert_eq!(ids, vec!["a1".to_string(), "a2".to_string()]);
    }

    /// Python `test_unregister_agent_removes_card`.
    #[tokio::test]
    async fn unregister_agent_removes_the_card() {
        let runtime = runtime_with(None, None);
        let registry = new_registry();
        register(&runtime, &registry, "agent_c").await;
        let removed = runtime.unregister_agent("agent_c").expect("removed card");
        assert_eq!(removed.id(), "agent_c");
        assert!(!runtime.has_agent("agent_c"));
    }

    /// Python `test_unregister_unknown_agent_returns_none`.
    #[test]
    fn unregister_unknown_agent_returns_none() {
        let runtime = runtime_with(None, None);
        assert!(runtime.unregister_agent("nonexistent").is_none());
    }

    /// Python `test_wrap_provider_auto_binds_communicable_agent`（M12 顺延到
    /// M13 落地）。Python 从 mock 的 `add_agent` 调用参数里取回包装后的 provider；
    /// Rust 从注册表取回同一份——注册表里存的**就是包装后的工厂**，这是本用例
    /// 真正的断言点（`isinstance` 分支的等价物）。
    #[tokio::test]
    async fn wrapped_provider_auto_binds_a_communicable_agent() {
        let runtime = runtime_with(None, None);
        let registry = new_registry();
        runtime
            .register_agent_with(
                card("comm_agent"),
                agent_factory("comm_agent", true),
                Some(registry.clone()),
            )
            .await
            .expect("registration succeeds");

        let created = registry
            .read()
            .await
            .get_agent_by_id("comm_agent")
            .expect("registry holds the wrapped provider");
        let mut created = created.build();
        let mixin = created
            .mixin_state_mut()
            .expect("communicable stub exposes its mixin")
            .downcast_mut::<CommunicableAgent>()
            .expect("the mixin state is a CommunicableAgent");
        assert!(mixin.is_bound());
        assert_eq!(mixin.agent_id().expect("bound"), "comm_agent");
        assert!(Arc::ptr_eq(&mixin.runtime().expect("bound"), &runtime));
    }

    /// Rust 原生（Python 只覆盖告警分支的一半）：不实现混入的 agent 产出后
    /// 保持未绑定，工厂照常把它交回。
    #[tokio::test]
    async fn wrapped_provider_leaves_a_plain_agent_unbound() {
        let runtime = runtime_with(None, None);
        let registry = new_registry();
        runtime
            .register_agent_with(
                card("plain_agent"),
                agent_factory("plain_agent", false),
                Some(registry.clone()),
            )
            .await
            .expect("registration succeeds");

        let created = registry
            .read()
            .await
            .get_agent_by_id("plain_agent")
            .expect("registry holds the wrapped provider");
        let mut created = created.build();
        assert!(created.mixin_state_mut().is_none());
        assert_eq!(created.card().id(), "plain_agent");
    }

    // ------------------------------------------------------------------
    // Subscriptions (Python `TestTeamRuntimeSubscriptions`)
    // ------------------------------------------------------------------

    /// Python `test_subscribe_increments_count`.
    #[tokio::test]
    async fn subscribe_increments_count() {
        let runtime = runtime_with(None, None);
        runtime
            .subscribe("agent_a", "topic1")
            .await
            .expect("subscribe");
        assert_eq!(runtime.get_subscription_count(), 1);
        runtime.stop().await;
    }

    /// Python `test_unsubscribe_decrements_count`.
    #[tokio::test]
    async fn unsubscribe_decrements_count() {
        let runtime = runtime_with(None, None);
        runtime
            .subscribe("agent_a", "topic1")
            .await
            .expect("subscribe");
        runtime
            .unsubscribe("agent_a", "topic1")
            .await
            .expect("unsubscribe");
        assert_eq!(runtime.get_subscription_count(), 0);
        runtime.stop().await;
    }

    /// Python `test_list_subscriptions_all`.
    #[tokio::test]
    async fn list_subscriptions_returns_all() {
        let runtime = runtime_with(None, None);
        runtime.subscribe("agent_a", "t1").await.expect("subscribe");
        runtime.subscribe("agent_b", "t2").await.expect("subscribe");
        let result = runtime.list_subscriptions(None);
        assert!(result.get("subscriptions").is_some(), "{result}");
        assert!(result["subscriptions"].get("t1").is_some(), "{result}");
        assert!(result["subscriptions"].get("t2").is_some(), "{result}");
        runtime.stop().await;
    }

    /// Python `test_list_subscriptions_filtered_by_agent`.
    #[tokio::test]
    async fn list_subscriptions_filtered_by_agent() {
        let runtime = runtime_with(None, None);
        runtime.subscribe("agent_a", "t1").await.expect("subscribe");
        runtime.subscribe("agent_a", "t2").await.expect("subscribe");
        let result = runtime.list_subscriptions(Some("agent_a"));
        assert_eq!(result["agent_id"], Value::from("agent_a"));
        let topics = result["topics"].as_array().expect("topics array");
        assert!(topics.iter().any(|topic| topic == "t1"), "{result}");
        assert!(topics.iter().any(|topic| topic == "t2"), "{result}");
        runtime.stop().await;
    }

    /// Python `test_subscribe_empty_agent_id_raises`.
    #[tokio::test]
    async fn subscribe_with_an_empty_agent_id_errors() {
        let runtime = runtime_with(None, None);
        let error = runtime
            .subscribe("", "topic")
            .await
            .expect_err("empty agent id must surface");
        assert_eq!(error.status(), StatusCode::AgentGroupExecutionError);
        assert!(
            error
                .message()
                .contains("agent_id is required for subscription"),
            "{}",
            error.message()
        );
    }

    /// Python `test_subscribe_empty_topic_raises`.
    #[tokio::test]
    async fn subscribe_with_an_empty_topic_errors() {
        let runtime = runtime_with(None, None);
        let error = runtime
            .subscribe("agent_a", "")
            .await
            .expect_err("empty topic must surface");
        assert_eq!(error.status(), StatusCode::AgentGroupExecutionError);
    }

    /// Python `test_unsubscribe_empty_agent_id_raises`.
    #[tokio::test]
    async fn unsubscribe_with_an_empty_agent_id_errors() {
        let runtime = runtime_with(None, None);
        let error = runtime
            .unsubscribe("", "topic")
            .await
            .expect_err("empty agent id must surface");
        assert_eq!(error.status(), StatusCode::AgentGroupExecutionError);
        assert!(
            error
                .message()
                .contains("agent_id is required for unsubscription"),
            "{}",
            error.message()
        );
    }

    /// Python `test_unsubscribe_empty_topic_raises`.
    #[tokio::test]
    async fn unsubscribe_with_an_empty_topic_errors() {
        let runtime = runtime_with(None, None);
        let error = runtime
            .unsubscribe("agent_a", "")
            .await
            .expect_err("empty topic must surface");
        assert_eq!(error.status(), StatusCode::AgentGroupExecutionError);
    }

    /// Python `test_unregister_agent_clears_subscriptions`.
    #[tokio::test]
    async fn unregister_agent_clears_subscriptions() {
        let runtime = runtime_with(None, None);
        let registry = new_registry();
        register(&runtime, &registry, "agent_sub").await;
        runtime
            .subscribe("agent_sub", "events")
            .await
            .expect("subscribe");
        assert_eq!(runtime.get_subscription_count(), 1);
        runtime.unregister_agent("agent_sub");
        assert_eq!(runtime.get_subscription_count(), 0);
        runtime.stop().await;
    }

    /// Rust-native: `subscribe` does **not** start the runtime — Python's
    /// `subscribe` has no `_ensure_started` (only `send` / `publish` do).
    #[tokio::test]
    async fn subscribe_does_not_start_the_runtime() {
        let runtime = runtime_with(None, None);
        runtime.subscribe("agent_a", "t").await.expect("subscribe");
        assert!(!runtime.is_running());
    }

    // ------------------------------------------------------------------
    // send / publish validation (Python `TestTeamRuntimeSendPublishValidation`)
    // ------------------------------------------------------------------

    /// Python `test_send_raises_when_sender_empty`.
    #[tokio::test]
    async fn send_errors_when_sender_is_empty() {
        let runtime = runtime_with(None, None);
        let error = runtime
            .send(Value::from("msg"), "agent_b", "", None, None)
            .await
            .expect_err("empty sender must surface");
        assert_eq!(error.status(), StatusCode::AgentGroupExecutionError);
        assert!(
            error
                .message()
                .contains("sender is required for message tracing"),
            "{}",
            error.message()
        );
    }

    /// Python `test_send_raises_when_recipient_empty`.
    #[tokio::test]
    async fn send_errors_when_recipient_is_empty() {
        let runtime = runtime_with(None, None);
        let error = runtime
            .send(Value::from("msg"), "", "agent_a", None, None)
            .await
            .expect_err("empty recipient must surface");
        assert_eq!(error.status(), StatusCode::AgentGroupExecutionError);
    }

    /// Python `test_send_raises_when_recipient_not_registered`.
    #[tokio::test]
    async fn send_errors_when_recipient_is_not_registered() {
        let runtime = runtime_with(None, None);
        let error = runtime
            .send(Value::from("msg"), "ghost", "agent_a", None, None)
            .await
            .expect_err("unregistered recipient must surface");
        assert_eq!(error.status(), StatusCode::AgentGroupExecutionError);
        assert!(
            error
                .message()
                .contains("Recipient 'ghost' not registered in runtime"),
            "{}",
            error.message()
        );
    }

    /// Python `test_publish_raises_when_sender_empty`.
    #[tokio::test]
    async fn publish_errors_when_sender_is_empty() {
        let runtime = runtime_with(None, None);
        let error = runtime
            .publish(Value::from("msg"), "events", "", None)
            .await
            .expect_err("empty sender must surface");
        assert_eq!(error.status(), StatusCode::AgentGroupExecutionError);
    }

    /// Python `test_publish_raises_when_topic_id_empty`.
    #[tokio::test]
    async fn publish_errors_when_topic_id_is_empty() {
        let runtime = runtime_with(None, None);
        let error = runtime
            .publish(Value::from("msg"), "", "agent_a", None)
            .await
            .expect_err("empty topic must surface");
        assert_eq!(error.status(), StatusCode::AgentGroupExecutionError);
    }

    /// Python `test_send_routes_through_message_bus`. Python swaps the whole bus
    /// for an `AsyncMock`; Rust uses the **real** bus with an injected executor
    /// (the bridge slots are process-global, see the module doc / M11).
    #[tokio::test]
    async fn send_routes_through_the_message_bus() {
        let executor = Arc::new(StubExecutor::default());
        let runtime = runtime_with(Some(executor.clone()), None);
        register(&runtime, &new_registry(), "agent_b").await;

        let response = runtime
            .send(Value::from("hello"), "agent_b", "agent_a", None, None)
            .await
            .expect("send succeeds");
        assert_eq!(response, Value::from("agent_b-response"));
        let recorded = executor.calls.lock().expect("lock");
        assert_eq!(recorded.len(), 1);
        assert_eq!(recorded[0].agent_id, "agent_b");
        assert_eq!(recorded[0].inputs, Value::from("hello"));
        assert_eq!(recorded[0].session_id, None);
        drop(recorded);
        // The bus started on demand.
        assert!(runtime.is_running());
        runtime.stop().await;
    }

    /// Python `test_publish_routes_through_message_bus`. Python's mock records
    /// the delegation; here the subscriber has to actually run (fire-and-forget,
    /// so poll).
    #[tokio::test]
    async fn publish_routes_through_the_message_bus() {
        let executor = Arc::new(StubExecutor::default());
        let runtime = runtime_with(Some(executor.clone()), None);
        runtime
            .subscribe("agent_a", "my_topic")
            .await
            .expect("subscribe");

        runtime
            .publish(Value::from("event"), "my_topic", "agent_b", None)
            .await
            .expect("publish succeeds");
        wait_for_calls(&executor, 1).await;
        let recorded = executor.calls.lock().expect("lock");
        assert_eq!(recorded[0].agent_id, "agent_a");
        assert_eq!(recorded[0].inputs, Value::from("event"));
        drop(recorded);
        runtime.stop().await;
    }

    /// Rust-native: a silent recipient surfaces as the runtime's
    /// `AgentGroupExecutionError` (Python's `except asyncio.TimeoutError`
    /// branch — merged with the generic one, 差异 4; the timeout detail is
    /// preserved through the wrapped cause).
    #[tokio::test]
    async fn send_reports_a_timeout_as_an_execution_error() {
        let executor = Arc::new(StubExecutor {
            silent: true,
            ..Default::default()
        });
        let runtime = runtime_with(Some(executor), None);
        register(&runtime, &new_registry(), "agent_b").await;

        let error = runtime
            .send(Value::from("hi"), "agent_b", "agent_a", None, Some(0.05))
            .await
            .expect_err("silent recipient must time out");
        assert_eq!(error.status(), StatusCode::AgentGroupExecutionError);
        assert!(error.message().contains("timeout"), "{}", error.message());
        runtime.stop().await;
    }

    // ------------------------------------------------------------------
    // Rust-native: timeout / sessions / bus wiring
    // ------------------------------------------------------------------

    /// `RuntimeConfig.p2p_timeout` + `set_p2p_timeout` (Python property +
    /// setter; `hierarchical_team.py:64` writes it at construction).
    #[test]
    fn p2p_timeout_defaults_and_is_settable() {
        assert_eq!(runtime_with(None, None).p2p_timeout(), 1800.0);

        let runtime = TeamRuntime::new_with_ports(
            Some(RuntimeConfig {
                p2p_timeout: 30.0,
                ..RuntimeConfig::default()
            }),
            None,
            None,
        );
        assert_eq!(runtime.p2p_timeout(), 30.0);
        runtime.set_p2p_timeout(5.0);
        assert_eq!(runtime.p2p_timeout(), 5.0);
    }

    /// `RuntimeConfig.team_id` drives the bus namespace: Python overwrites
    /// `message_bus.team_id` with the runtime's id before building the bus
    /// (`team_runtime.py:73-75`), keeping the caller's other bus knobs.
    #[test]
    fn bus_inherits_the_runtime_team_id() {
        let runtime = TeamRuntime::new_with_ports(
            Some(RuntimeConfig {
                team_id: "team_a".to_string(),
                message_bus: Some(MessageBusConfig {
                    max_queue_size: 50,
                    team_id: Some("ignored".to_string()),
                    ..MessageBusConfig::default()
                }),
                ..RuntimeConfig::default()
            }),
            None,
            None,
        );
        assert_eq!(runtime.team_id(), "team_a");
        assert_eq!(runtime.message_bus().team_id(), "team_a");
        assert_eq!(runtime.message_bus().p2p_topic(None), "team_a__p2p__");
        assert_eq!(runtime.message_bus().config().max_queue_size, 50);
        assert_eq!(
            runtime
                .config()
                .message_bus
                .as_ref()
                .expect("bus config")
                .team_id
                .as_deref(),
            Some("team_a")
        );
    }

    /// Python `bind_team_session` / `unbind_team_session` / `get_team_session`
    /// (no Python case file covers them; they are the M10 lookup seam).
    #[tokio::test]
    async fn team_sessions_bind_unbind_and_look_up() {
        let runtime = runtime_with(None, None);
        let team_session = Arc::new(create_agent_team_session(
            Some("s-1"),
            None,
            Some("team-1"),
            true,
        ));
        runtime.bind_team_session(team_session.clone());

        let found = runtime
            .get_team_session(Some("s-1"))
            .expect("bound team session");
        assert!(Arc::ptr_eq(&found, &team_session));
        assert!(runtime.get_team_session(Some("missing")).is_none());
        assert!(runtime.get_team_session(None).is_none());

        runtime.unbind_team_session("s-1");
        assert!(runtime.get_team_session(Some("s-1")).is_none());
        runtime.unbind_team_session("s-1"); // second unbind is a no-op
    }

    /// The runtime is the real [`TeamSessionLookup`] (M10's seam): a bound team
    /// session makes the router build the **child** session for the recipient
    /// (Python `_build_agent_session`), which shows up as the `source_team_id`
    /// tag the bare-id fallback never sets.
    #[tokio::test]
    async fn the_router_resolves_a_bound_team_session_through_the_runtime() {
        let executor = Arc::new(StubExecutor::default());
        let runtime = runtime_with(Some(executor.clone()), None);
        register(&runtime, &new_registry(), "agent_b").await;
        runtime.bind_team_session(Arc::new(create_agent_team_session(
            Some("s-1"),
            None,
            Some("team-1"),
            true,
        )));

        runtime
            .send(Value::from("hi"), "agent_b", "agent_a", Some("s-1"), None)
            .await
            .expect("send succeeds");

        let recorded = executor.calls.lock().expect("lock");
        assert_eq!(recorded[0].session_id.as_deref(), Some("s-1"));
        assert_eq!(recorded[0].session_agent.as_deref(), Some("agent_b"));
        assert_eq!(recorded[0].source_team.as_deref(), Some("team-1"));
        drop(recorded);
        runtime.stop().await;
    }

    /// `cleanup_session` forwards to the bus, quirk 11 included: the session's
    /// topic is deactivated but never released, so the next send on the same
    /// session hits the queue's "already subscribed" error.
    #[tokio::test]
    async fn cleanup_session_delegates_to_the_bus() {
        let executor = Arc::new(StubExecutor::default());
        let runtime = runtime_with(Some(executor.clone()), None);
        register(&runtime, &new_registry(), "agent_b").await;

        runtime
            .send(Value::from(1), "agent_b", "agent_a", Some("s-1"), None)
            .await
            .expect("first send succeeds");
        runtime.cleanup_session("s-1").await;

        let error = runtime
            .send(Value::from(2), "agent_b", "agent_a", Some("s-1"), None)
            .await
            .expect_err("topic was deactivated, not released");
        assert_eq!(error.status(), StatusCode::AgentGroupExecutionError);
        assert!(
            error.message().contains("already subscribed"),
            "{}",
            error.message()
        );
        // Unknown sessions and repeated cleanups are no-ops.
        runtime.cleanup_session("never_seen").await;
        runtime.cleanup_session("s-1").await;
        runtime.stop().await;
    }
}
