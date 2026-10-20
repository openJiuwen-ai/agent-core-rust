//! `MessageBus` - P2P and Pub-Sub message routing over the in-memory queue.
//!
//! Port of Python `openjiuwen.core.multi_agent.team_runtime.message_bus`. The
//! bus owns one in-memory queue ([`MessageQueueInMemory`], sunk to
//! `common/message_queue` by M04), a lazily-populated map of topic
//! subscriptions, the shared [`SubscriptionManager`] registry, and a
//! [`MessageRouter`] that does the actual agent invocation.
//!
//! Topic naming (Python `_P2P_TOPIC_SUFFIX` / `_PUBSUB_TOPIC_SUFFIX`):
//!
//! ```text
//! p2p(session)     = "{team_id}_{session}__p2p__"
//! p2p(None)        = "{team_id}__p2p__"
//! pubsub(session)  = "{team_id}_{session}__pubsub__"
//! pubsub(None)     = "{team_id}__pubsub__"
//! ```
//!
//! A session id that is empty is treated as absent - Python's `if session_id:`
//! truthiness (the same convention [`SubscriptionManager`] uses for its
//! `agent_id` filter).
//!
//! ## 与 Python 的差异
//!
//! 1. **信封过 JSON**：Python 把 `MessageEnvelope` **对象**塞进队列，Rust 的
//!    `TypedMessage.payload` 是 `serde_json::Value`（§5.3 已定），故出队时
//!    `serde_json::to_value` / 入队时 `from_value` 往返一次。载荷类型不对时
//!    Python 抛 `ValueError("Invalid payload type: …")`，Rust 报 serde 的错。
//! 2. **`publish` 用 `TypedMessage::Invoke` 并丢弃接收端**：Python 的
//!    `publish` 造基类 `QueueMessage`（**没有**应答通道），Rust 的
//!    [`TypedMessage`] 只有 `Invoke` / `Stream` 两态（镜像 java 的
//!    `instanceof` 分派），故取 `Invoke` 并立刻放手 —— 观察到的语义相同：
//!    处理器照跑、返回值被丢。
//! 3. **构造期不可失败**：Python 在 `__init__` / `start` 里 `try` 住
//!    `MessageQueueInMemory` 的构造与启动并转
//!    `MESSAGE_QUEUE_INITIATION_ERROR`；Rust 的 `MessageQueueInMemory::new` /
//!    `start` 不返回 `Result`，该分支**无对应**（同理，`send` / `publish` 里
//!    那两个 `ImportError` 分支是 Python 的延迟 import 产物，Rust 编译期消除）。
//! 4. **生产错误分支收敛**：Python 的 `produce_message` 可能抛异常并转
//!    `MESSAGE_QUEUE_TOPIC_MESSAGE_PRODUCTION_ERROR`，Rust 的
//!    `MessageQueueBase::produce_message` 返回 `()`（发送失败静默丢弃），
//!    该分支同样无对应。
//! 5. **订阅失败有了码**：Python 的 `mq.subscribe` 重名时抛裸 `ValueError`
//!    并原样冒泡，Rust 转 `MESSAGE_QUEUE_TOPIC_SUBSCRIPTION_ERROR`（110210），
//!    文案照该码的模板渲染。
//! 6. **超时转结构化错误**：Python `send(timeout=…)` 超时原样重抛
//!    `asyncio.TimeoutError`（无码）；Rust 的 `Result` 必须有 `BaseError`，
//!    落 `MESSAGE_QUEUE_MESSAGE_PROCESS_EXECUTION_ERROR`（110213），
//!    `reason` 写明超时值与去向。`timeout=0` 按 Python 的真值语义视为**不超时**。
//! 7. **应答失败丢内层文案**：处理器出错时 Rust 的 `complete_error` 只丢弃
//!    oneshot 发送端（`common/message_queue` 的既有形状），拿不到内层错误
//!    对象，故 `send` 只能报 110213 + "response channel closed"；**码位与
//!    Python 一致**（Python 也会把下游错误再包一层 110213），只是内层文案丢失。
//! 8. **`runtime=None` 退化为空查找**：Python 的独立总线（`runtime=None`）在
//!    `_build_agent_session` 里抛 `AttributeError`，被兜成
//!    `RUNNER_RUN_AGENT_ERROR`；Rust 用 [`NoTeamSessionLookup`] 表达"该 id 无
//!    团队会话"，不复制这条崩溃路径（详见 [`MessageRouter`] 的差异 1）。
//! 9. **`process_timeout` 传毫秒**：Python 的 `SubscriptionInMemory(timeout=…)`
//!    收秒（`anyio.fail_after`），Rust 的 `SubscriptionInMemory::new` 收毫秒且
//!    **当前忽略该值**（M04 下沉时的既有状态），故仅按 `×1000` 换算后照传。
//! 10. **订阅管理五方法全为同步**：Python 里 `add_subscription` /
//!    `remove_subscription` 标了 `async`（体内无 `await`），另三个是 `def`；
//!    Rust 统一成同步方法——登记表用 `std::sync::RwLock`（与 [`MessageRouter`]
//!    同一把），取即用即放，无需 `await`。
//!
//! ## 保留的 Python 怪癖
//!
//! 11. **`cleanup_session` 只停用、不释放 topic**：Python 的 `cleanup_session`
//!    做的是 `_active_subscriptions.pop(topic)` + `deactivate()`，**没有**
//!    调 `mq.unsubscribe(topic)`，于是队列自己的 topic 登记仍在；同一个
//!    session 之后再来 `send` 会走 `_ensure_subscription` → `mq.subscribe`
//!    并撞上 "already subscribed"。Rust 1:1 保留（该错转 110210）。注意
//!    `stop()` 不同——它调 `mq.stop()`，而 Rust 的 `MessageQueueInMemory::stop`
//!    会清空订阅表，故 stop→start 之后同 topic 可再订阅（这是 M04 下沉版
//!    相对 Python 的既有差异，不在本 commit 范围）。

use std::collections::HashMap;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, RwLock};
use std::time::Duration;

use async_trait::async_trait;
use serde::{Deserialize, Serialize};
use serde_json::Value;
use tokio::sync::Mutex;

use crate::common::exception::{build_error_with_kv, BaseError, StatusCode};
use crate::common::message_queue::{
    AsyncMessageHandler, HandlerResponse, InvokeQueueMessage, MessageQueueBase,
    MessageQueueInMemory, SubscriptionBase, TypedMessage, DEFAULT_TIMEOUT_MS,
};
use crate::multi_agent_bridge::{self, TeamAgentExecutor, TeamEvents};
use crate::session::agent_team::TeamSession;

use super::envelope::MessageEnvelope;
use super::message_router::{MessageRouter, TeamSessionLookup};
use super::subscription_manager::SubscriptionManager;

/// Topic suffix marking a per-session P2P topic (Python `_P2P_TOPIC_SUFFIX`).
const P2P_TOPIC_SUFFIX: &str = "__p2p__";
/// Topic suffix marking a per-session Pub-Sub topic (Python
/// `_PUBSUB_TOPIC_SUFFIX`).
const PUBSUB_TOPIC_SUFFIX: &str = "__pubsub__";

/// Default queue capacity (Python `MessageBusConfig.max_queue_size`).
const DEFAULT_MAX_QUEUE_SIZE: usize = 1000;
/// Default handler/response timeout in seconds (Python
/// `MessageBusConfig.process_timeout`).
const DEFAULT_PROCESS_TIMEOUT: f64 = 1800.0;
/// Team id used when the config leaves it unset (Python `"default"`).
const DEFAULT_TEAM_ID: &str = "default";

fn default_max_queue_size() -> usize {
    DEFAULT_MAX_QUEUE_SIZE
}

fn default_process_timeout() -> Option<f64> {
    Some(DEFAULT_PROCESS_TIMEOUT)
}

/// Message bus configuration (Python `MessageBusConfig`, a pydantic model).
///
/// `team_id` is mutated by [`TeamRuntime`](super::team_runtime::TeamRuntime)
/// to the runtime's own team id before the bus is built (Python
/// `self._config.message_bus.team_id = self._team_id`).
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct MessageBusConfig {
    /// Maximum message queue size (Python default `1000`).
    #[serde(default = "default_max_queue_size")]
    pub max_queue_size: usize,
    /// Message processing timeout in seconds (Python default `1800.0`; `None`
    /// disables the timeout).
    #[serde(default = "default_process_timeout")]
    pub process_timeout: Option<f64>,
    /// Team id for topic isolation (Python default `None`).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub team_id: Option<String>,
}

impl Default for MessageBusConfig {
    fn default() -> Self {
        Self {
            max_queue_size: DEFAULT_MAX_QUEUE_SIZE,
            process_timeout: Some(DEFAULT_PROCESS_TIMEOUT),
            team_id: None,
        }
    }
}

/// Lookup used for a bus built without a runtime (Python
/// `MessageBus(runtime=None)`): there is no team session to find, so routing
/// falls back to the bare session id (see the module doc, divergence 8).
struct NoTeamSessionLookup;

impl TeamSessionLookup for NoTeamSessionLookup {
    fn get_team_session(&self, _session_id: Option<&str>) -> Option<Arc<TeamSession>> {
        None
    }
}

/// Queue handler for a session's P2P topic: deserializes the envelope and
/// routes it to the recipient, returning that agent's response (Python
/// `MessageBus._handle_p2p_message`).
struct P2pHandler {
    router: Arc<MessageRouter>,
}

#[async_trait]
impl AsyncMessageHandler for P2pHandler {
    async fn handle(&self, payload: Value) -> Result<HandlerResponse, BaseError> {
        let envelope = match deserialize_envelope(payload, "P2P") {
            Ok(envelope) => envelope,
            Err(e) => {
                log::error!("[MessageBus] {}", e.message());
                return Err(e);
            }
        };
        log::debug!(
            "[MessageBus] Processing P2P message: {} -> {:?}",
            envelope.message_id,
            envelope.recipient
        );
        match self.router.route_p2p_message(&envelope).await {
            Ok(response) => Ok(HandlerResponse::Value(response)),
            Err(e) => {
                // Python wraps any routing failure into
                // MESSAGE_QUEUE_MESSAGE_PROCESS_EXECUTION_ERROR here; the code
                // is what `send` surfaces, so keep the same wrap.
                let error_msg = format!("Error handling P2P message: {}", e.message());
                log::error!("[MessageBus] {}", error_msg);
                Err(build_error_with_kv(
                    StatusCode::MessageQueueMessageProcessExecutionError,
                    "",
                    &[("reason", Value::from(error_msg))],
                ))
            }
        }
    }
}

/// Queue handler for a session's Pub-Sub topic: fans the envelope out to all
/// matching subscribers. Errors are logged but never re-raised (Python
/// `MessageBus._handle_pubsub_message`, fire-and-forget).
struct PubSubHandler {
    router: Arc<MessageRouter>,
}

#[async_trait]
impl AsyncMessageHandler for PubSubHandler {
    async fn handle(&self, payload: Value) -> Result<HandlerResponse, BaseError> {
        match deserialize_envelope(payload, "Pub-Sub") {
            Ok(envelope) => {
                log::debug!(
                    "[MessageBus] Processing Pub-Sub message: {} -> topic:{:?}",
                    envelope.message_id,
                    envelope.topic_id
                );
                // The router logs every per-subscriber failure itself and never
                // returns one (Python catches them inside `_invoke_subscriber`
                // the same way), so there is nothing left to re-raise here.
                self.router.route_pubsub_message(&envelope).await;
            }
            Err(e) => log::error!("[MessageBus] {}", e.message()),
        }
        // Python returns None; the subscription drops it.
        Ok(HandlerResponse::Value(Value::Null))
    }
}

/// Decode a queue payload into an envelope (Python
/// `MessageBus._extract_envelope_from_payload`, which raises `ValueError` on
/// anything that is not a `MessageEnvelope`). `kind` feeds the message text
/// (`"P2P"` / `"Pub-Sub"`), matching Python's two call sites.
fn deserialize_envelope(payload: Value, kind: &str) -> Result<MessageEnvelope, BaseError> {
    serde_json::from_value::<MessageEnvelope>(payload).map_err(|e| {
        build_error_with_kv(
            StatusCode::MessageQueueMessageProcessExecutionError,
            "",
            &[(
                "reason",
                Value::from(format!("Invalid {kind} message payload: {e}")),
            )],
        )
    })
}

/// Message bus providing P2P and Pub-Sub routing for agent communication
/// (Python `MessageBus`).
pub struct MessageBus {
    /// The resolved config (kept for introspection; the queue got its values at
    /// construction, mirroring Python).
    config: MessageBusConfig,
    /// `config.team_id` or `"default"` - the topic namespace (Python
    /// `self._team_id`).
    team_id: String,
    /// The in-memory queue (Python `self._mq`).
    mq: MessageQueueInMemory,
    /// Lazily created queue subscriptions, keyed by topic (Python
    /// `self._active_subscriptions`; the mutex is Python's
    /// `self._subscription_lock` too - every access goes through it).
    active_subscriptions: Mutex<HashMap<String, Arc<dyn SubscriptionBase>>>,
    /// Agent-to-pattern registry, **shared with the router** (Python
    /// `self._subscription_manager`).
    subscription_manager: Arc<RwLock<SubscriptionManager>>,
    /// Routes envelopes to agents (Python `self._router`).
    router: Arc<MessageRouter>,
    /// Started flag (Python `self._running`).
    running: AtomicBool,
}

impl MessageBus {
    /// Build a bus whose router takes its ports from the process-global
    /// [`multi_agent_bridge`] (Python `MessageBus(config, runtime)`).
    pub fn new(
        config: Option<MessageBusConfig>,
        runtime: Option<Arc<dyn TeamSessionLookup>>,
    ) -> Self {
        Self::new_with_ports(
            config,
            runtime,
            multi_agent_bridge::executor(),
            multi_agent_bridge::events(),
        )
    }

    /// Build a bus with explicit routing ports. The bridge slots are
    /// process-global one-shot `OnceLock`s (see [`MessageRouter::with_ports`]),
    /// so tests and embedders inject their own `Runner` stand-ins here.
    pub(crate) fn new_with_ports(
        config: Option<MessageBusConfig>,
        runtime: Option<Arc<dyn TeamSessionLookup>>,
        executor: Option<Arc<dyn TeamAgentExecutor>>,
        events: Option<Arc<dyn TeamEvents>>,
    ) -> Self {
        let config = config.unwrap_or_default();
        let team_id = config
            .team_id
            .clone()
            .unwrap_or_else(|| DEFAULT_TEAM_ID.to_string());
        // The in-memory queue ignores the timeout (see the module doc,
        // divergence 9); carry it through in millis for intent only.
        let timeout_ms = config
            .process_timeout
            .map(|seconds| (seconds * 1000.0) as u64)
            .unwrap_or(DEFAULT_TIMEOUT_MS);
        let mq = MessageQueueInMemory::new(config.max_queue_size, timeout_ms);
        let subscription_manager = Arc::new(RwLock::new(SubscriptionManager::new()));
        let lookup = runtime.unwrap_or_else(|| Arc::new(NoTeamSessionLookup));
        let router = Arc::new(
            MessageRouter::new(subscription_manager.clone(), lookup).with_ports(executor, events),
        );
        log::info!("[MessageBus] Initialized with team_id: {team_id}");
        Self {
            config,
            team_id,
            mq,
            active_subscriptions: Mutex::new(HashMap::new()),
            subscription_manager,
            router,
            running: AtomicBool::new(false),
        }
    }

    /// The resolved config.
    pub fn config(&self) -> &MessageBusConfig {
        &self.config
    }

    /// The topic namespace (`config.team_id` or `"default"`).
    pub fn team_id(&self) -> &str {
        &self.team_id
    }

    /// Whether the bus has been started (Python `self._running`).
    pub fn is_running(&self) -> bool {
        self.running.load(Ordering::SeqCst)
    }

    // ========== Topic helpers ==========

    /// The P2P topic for a session (Python `_get_p2p_topic`). An absent or
    /// empty session id yields the session-less topic.
    pub fn p2p_topic(&self, session_id: Option<&str>) -> String {
        match session_id.filter(|id| !id.is_empty()) {
            Some(session_id) => format!("{}_{}{}", self.team_id, session_id, P2P_TOPIC_SUFFIX),
            None => format!("{}{}", self.team_id, P2P_TOPIC_SUFFIX),
        }
    }

    /// The Pub-Sub topic for a session (Python `_get_pubsub_topic`).
    pub fn pubsub_topic(&self, session_id: Option<&str>) -> String {
        match session_id.filter(|id| !id.is_empty()) {
            Some(session_id) => format!("{}_{}{}", self.team_id, session_id, PUBSUB_TOPIC_SUFFIX),
            None => format!("{}{}", self.team_id, PUBSUB_TOPIC_SUFFIX),
        }
    }

    /// Lazily create the queue subscription for `topic` (Python
    /// `_ensure_subscription`, double-checked under one lock).
    async fn ensure_subscription(&self, topic: &str) -> Result<(), BaseError> {
        if self.active_subscriptions.lock().await.contains_key(topic) {
            return Ok(());
        }
        let mut subscriptions = self.active_subscriptions.lock().await;
        if subscriptions.contains_key(topic) {
            return Ok(());
        }

        let subscription = self.mq.subscribe(topic).await.map_err(|reason| {
            let error_msg = format!("subscribe topic error: {reason}");
            log::error!("[MessageBus] {error_msg}");
            build_error_with_kv(
                StatusCode::MessageQueueTopicSubscriptionError,
                "",
                &[
                    ("topic", Value::from(topic)),
                    ("reason", Value::from(reason)),
                ],
            )
        })?;

        if topic.contains(P2P_TOPIC_SUFFIX) {
            subscription
                .set_message_handler(Arc::new(P2pHandler {
                    router: self.router.clone(),
                }))
                .await;
        } else if topic.contains(PUBSUB_TOPIC_SUFFIX) {
            subscription
                .set_message_handler(Arc::new(PubSubHandler {
                    router: self.router.clone(),
                }))
                .await;
        }

        subscription.activate().await;
        subscriptions.insert(topic.to_string(), subscription);
        Ok(())
    }

    // ========== Lifecycle ==========

    /// Remove the P2P and Pub-Sub subscriptions created for one session
    /// (Python `cleanup_session`).
    pub async fn cleanup_session(&self, session_id: &str) {
        let topics = [
            self.p2p_topic(Some(session_id)),
            self.pubsub_topic(Some(session_id)),
        ];
        let mut subscriptions = self.active_subscriptions.lock().await;
        for topic in topics {
            let Some(subscription) = subscriptions.remove(&topic) else {
                continue;
            };
            subscription.deactivate().await;
            log::debug!("[MessageBus] cleanup_session: deactivated {topic}");
        }
    }

    /// Start the bus (Python `start`; idempotent).
    pub async fn start(&self) {
        if self.running.swap(true, Ordering::SeqCst) {
            log::warn!("[MessageBus] Already running");
            return;
        }
        self.mq.start().await;
        log::info!("[MessageBus:{}] Started", self.team_id);
    }

    /// Stop the bus and deactivate every subscription (Python `stop`;
    /// no-op when not running).
    pub async fn stop(&self) {
        if !self.running.swap(false, Ordering::SeqCst) {
            return;
        }
        log::info!("[MessageBus:{}] Stopping...", self.team_id);

        let mut subscriptions = self.active_subscriptions.lock().await;
        for (topic, subscription) in subscriptions.iter() {
            subscription.deactivate().await;
            log::debug!("[MessageBus] Deactivated subscription: {topic}");
        }
        subscriptions.clear();
        drop(subscriptions);

        self.mq.stop().await;
        log::info!("[MessageBus:{}] Stopped", self.team_id);
    }

    // ========== Messaging ==========

    /// Send a P2P message and wait for the recipient's response (Python
    /// `send`).
    pub async fn send(
        &self,
        message: Value,
        recipient: &str,
        sender: Option<&str>,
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

    /// [`Self::send`] carrying envelope metadata (P3.4 task correlation).
    /// Metadata rides on the envelope, never on the agent-facing payload.
    pub async fn send_with_metadata(
        &self,
        message: Value,
        recipient: &str,
        sender: Option<&str>,
        session_id: Option<&str>,
        timeout: Option<f64>,
        metadata: HashMap<String, Value>,
    ) -> Result<Value, BaseError> {
        let topic = self.p2p_topic(session_id);
        self.ensure_subscription(&topic).await?;

        let mut envelope = self.build_envelope(message, sender, None, recipient, session_id);
        envelope.metadata = metadata;
        let (queue_msg, response_rx) = InvokeQueueMessage::with_payload(
            envelope.message_id.clone(),
            serialize_envelope(&envelope)?,
        );
        self.mq
            .produce_message(&topic, TypedMessage::Invoke(Box::new(queue_msg)))
            .await;
        log::debug!(
            "[MessageBus] Sent to {topic}: {sender:?} -> {recipient}, session={session_id:?}"
        );

        // Python: `if timeout:` - zero means "no timeout".
        let response = match timeout.filter(|seconds| *seconds != 0.0) {
            Some(seconds) => {
                match tokio::time::timeout(Duration::from_secs_f64(seconds), response_rx).await {
                    Ok(Ok(response)) => response,
                    Ok(Err(_)) => return Err(response_channel_error()),
                    Err(_) => {
                        let error_msg = format!(
                            "P2P message timeout after {seconds}s: {} -> {recipient}",
                            envelope.message_id
                        );
                        log::error!("[MessageBus] {error_msg}");
                        return Err(build_error_with_kv(
                            StatusCode::MessageQueueMessageProcessExecutionError,
                            "",
                            &[("reason", Value::from(error_msg))],
                        ));
                    }
                }
            }
            None => match response_rx.await {
                Ok(response) => response,
                Err(_) => return Err(response_channel_error()),
            },
        };
        Ok(response)
    }

    /// Publish a message to a topic (Python `publish`, fire-and-forget).
    pub async fn publish(
        &self,
        message: Value,
        topic_id: &str,
        sender: Option<&str>,
        session_id: Option<&str>,
    ) -> Result<(), BaseError> {
        let topic = self.pubsub_topic(session_id);
        self.ensure_subscription(&topic).await?;

        let envelope = self.build_envelope(message, sender, Some(topic_id), "", session_id);
        // The response receiver is dropped on purpose: Python publishes a base
        // `QueueMessage`, which carries no response channel at all.
        let (queue_msg, _response_rx) = InvokeQueueMessage::with_payload(
            envelope.message_id.clone(),
            serialize_envelope(&envelope)?,
        );
        self.mq
            .produce_message(&topic, TypedMessage::Invoke(Box::new(queue_msg)))
            .await;
        log::debug!(
            "[MessageBus] Published to {topic}: topic_id={topic_id}, session={session_id:?}"
        );
        Ok(())
    }

    /// Build an envelope with a fresh message id (Python constructs
    /// `MessageEnvelope(message_id=str(uuid.uuid4()), …)` inline at both call
    /// sites). `recipient` is empty for the Pub-Sub shape, which Python leaves
    /// unset.
    fn build_envelope(
        &self,
        message: Value,
        sender: Option<&str>,
        topic_id: Option<&str>,
        recipient: &str,
        session_id: Option<&str>,
    ) -> MessageEnvelope {
        let mut envelope = MessageEnvelope::new(&uuid::Uuid::new_v4().to_string(), message);
        if let Some(sender) = sender.filter(|s| !s.is_empty()) {
            envelope = envelope.with_sender(sender);
        }
        if !recipient.is_empty() {
            envelope = envelope.with_recipient(recipient);
        }
        if let Some(topic_id) = topic_id.filter(|t| !t.is_empty()) {
            envelope = envelope.with_topic_id(topic_id);
        }
        if let Some(session_id) = session_id.filter(|s| !s.is_empty()) {
            envelope = envelope.with_session_id(session_id);
        }
        envelope
    }

    // ========== Subscription management ==========

    /// Register `agent_id` as a subscriber of `topic` (Python
    /// `add_subscription`).
    pub fn add_subscription(&self, agent_id: &str, topic: &str) {
        self.registry_write().subscribe(agent_id, topic);
    }

    /// Drop one pattern subscription of `agent_id` (Python
    /// `remove_subscription`).
    pub fn remove_subscription(&self, agent_id: &str, topic: &str) {
        self.registry_write().unsubscribe(agent_id, topic);
    }

    /// Drop every pattern subscription of `agent_id` (Python
    /// `remove_all_subscriptions`).
    pub fn remove_all_subscriptions(&self, agent_id: &str) {
        self.registry_write().unsubscribe_all(agent_id);
    }

    /// Subscription state for debugging (Python `list_subscriptions`).
    pub fn list_subscriptions(&self, agent_id: Option<&str>) -> Value {
        self.registry_read().list_subscriptions(agent_id)
    }

    /// Total number of registered subscriptions (Python
    /// `get_subscription_count`).
    pub fn get_subscription_count(&self) -> usize {
        self.registry_read().get_subscription_count()
    }

    /// Poison-safe write guard on the shared registry (see [`MessageRouter`],
    /// which uses the same recovery on its read path).
    fn registry_write(&self) -> std::sync::RwLockWriteGuard<'_, SubscriptionManager> {
        self.subscription_manager
            .write()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
    }

    /// Poison-safe read guard on the shared registry.
    fn registry_read(&self) -> std::sync::RwLockReadGuard<'_, SubscriptionManager> {
        self.subscription_manager
            .read()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
    }

    /// The agent-to-pattern registry, shared with the router (Python exposes
    /// the same object as `self._subscription_manager`).
    pub fn subscription_manager(&self) -> Arc<RwLock<SubscriptionManager>> {
        self.subscription_manager.clone()
    }
}

/// The `send` error for a response channel that closed without a value (the
/// handler failed; see the module doc, divergence 7).
fn response_channel_error() -> BaseError {
    let error_msg = "Failed to get P2P message response: response channel closed".to_string();
    log::error!("[MessageBus] {error_msg}");
    build_error_with_kv(
        StatusCode::MessageQueueMessageProcessExecutionError,
        "",
        &[("reason", Value::from(error_msg))],
    )
}

/// Serialize an envelope into the queue's JSON payload domain. The envelope is
/// plain JSON (M08), so this only fails on a poisoned map key - treat any
/// failure as a production error (Python has no analogue; it enqueues the
/// live object).
fn serialize_envelope(envelope: &MessageEnvelope) -> Result<Value, BaseError> {
    serde_json::to_value(envelope).map_err(|e| {
        let error_msg = format!("Failed to serialize message envelope: {e}");
        log::error!("[MessageBus] {error_msg}");
        build_error_with_kv(
            StatusCode::MessageQueueTopicMessageProductionError,
            "",
            &[
                ("topic", Value::from("")),
                ("message", Value::from(envelope.message_id.clone())),
                ("reason", Value::from(error_msg)),
            ],
        )
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::multi_agent_bridge::{TeamEvent, TeamEventPayload};
    use std::sync::Mutex as StdMutex;

    /// One recorded `run_agent` call.
    #[derive(Debug, PartialEq)]
    struct Call {
        agent_id: String,
        inputs: Value,
        session_id: Option<String>,
    }

    /// Stand-in for `Runner.run_agent`: records calls, answers with
    /// `"{agent_id}-response"`, and can fail or nest a send on demand.
    #[derive(Default)]
    struct StubExecutor {
        calls: StdMutex<Vec<Call>>,
        /// Agents whose invocation fails.
        failing: Vec<String>,
        /// Agent whose invocation performs a nested `send` onto the same topic.
        nested_from: Option<String>,
        /// `(recipient, bus)` for the nested send.
        nested: StdMutex<Option<(String, Arc<MessageBus>)>>,
    }

    #[async_trait]
    impl TeamAgentExecutor for StubExecutor {
        async fn run_agent(
            &self,
            agent_id: &str,
            inputs: Value,
            session: Option<crate::session::session::Session>,
        ) -> Result<Value, BaseError> {
            self.calls.lock().expect("lock").push(Call {
                agent_id: agent_id.to_string(),
                inputs,
                session_id: session.as_ref().map(|s| s.get_session_id().to_string()),
            });
            if self.failing.iter().any(|id| id == agent_id) {
                return Err(build_error_with_kv(
                    StatusCode::RunnerRunAgentError,
                    "",
                    &[("agent", Value::from(agent_id))],
                ));
            }
            // Take the nested-send plan out under a scoped lock: the guard is
            // not `Send`, so it must not be alive across the await below.
            let nested = { self.nested.lock().expect("lock").take() };
            if self.nested_from.as_deref() == Some(agent_id) {
                if let Some((recipient, bus)) = nested {
                    // Reentrant: we are running inside the P2P consumer task of
                    // the very topic this send targets.
                    bus.send(
                        Value::from("nested"),
                        &recipient,
                        Some(agent_id),
                        None,
                        None,
                    )
                    .await?;
                }
            }
            Ok(Value::from(format!("{agent_id}-response")))
        }
    }

    /// Never answers - for the P2P timeout path.
    struct SilentExecutor;

    #[async_trait]
    impl TeamAgentExecutor for SilentExecutor {
        async fn run_agent(
            &self,
            _agent_id: &str,
            _inputs: Value,
            _session: Option<crate::session::session::Session>,
        ) -> Result<Value, BaseError> {
            futures::future::pending::<()>().await;
            unreachable!("pending future never resolves")
        }
    }

    /// Records every emitted event.
    #[derive(Default)]
    struct StubEvents {
        seen: StdMutex<Vec<(TeamEvent, TeamEventPayload)>>,
    }

    #[async_trait]
    impl TeamEvents for StubEvents {
        async fn emit(&self, event: TeamEvent, payload: TeamEventPayload) {
            self.seen.lock().expect("lock").push((event, payload));
        }
    }

    fn empty_events() -> Arc<StubEvents> {
        Arc::new(StubEvents::default())
    }

    /// A started bus wired to `executor`.
    async fn started_bus_with(
        executor: Arc<dyn TeamAgentExecutor>,
    ) -> (Arc<MessageBus>, Arc<StubEvents>) {
        let events = empty_events();
        let bus = Arc::new(MessageBus::new_with_ports(
            None,
            None,
            Some(executor),
            Some(events.clone()),
        ));
        bus.start().await;
        (bus, events)
    }

    /// A started bus wired to a recording stub.
    async fn started_bus() -> (Arc<MessageBus>, Arc<StubExecutor>, Arc<StubEvents>) {
        let stub = Arc::new(StubExecutor::default());
        let (bus, events) = started_bus_with(stub.clone()).await;
        (bus, stub, events)
    }

    #[test]
    fn config_defaults_match_python() {
        let config = MessageBusConfig::default();
        assert_eq!(config.max_queue_size, 1000);
        assert_eq!(config.process_timeout, Some(1800.0));
        assert_eq!(config.team_id, None);
    }

    #[test]
    fn config_fills_defaults_from_partial_json() {
        let config: MessageBusConfig = serde_json::from_value(serde_json::json!({})).unwrap();
        assert_eq!(config, MessageBusConfig::default());

        let config: MessageBusConfig =
            serde_json::from_value(serde_json::json!({"max_queue_size": 50})).unwrap();
        assert_eq!(config.max_queue_size, 50);
        assert_eq!(config.process_timeout, Some(1800.0));
        assert_eq!(config.team_id, None);
    }

    #[test]
    fn config_accepts_an_explicit_null_timeout() {
        // Python `process_timeout: Optional[float]` - an explicit null means
        // "no timeout" rather than "use the default".
        let config: MessageBusConfig =
            serde_json::from_value(serde_json::json!({"process_timeout": null})).unwrap();
        assert_eq!(config.process_timeout, None);
    }

    #[test]
    fn topics_use_the_default_team_id_and_suffixes() {
        let bus = MessageBus::new(None, None);
        assert_eq!(bus.team_id(), "default");
        assert_eq!(bus.p2p_topic(None), "default__p2p__");
        assert_eq!(bus.p2p_topic(Some("s1")), "default_s1__p2p__");
        assert_eq!(bus.pubsub_topic(None), "default__pubsub__");
        assert_eq!(bus.pubsub_topic(Some("s1")), "default_s1__pubsub__");
    }

    #[test]
    fn topics_treat_an_empty_session_id_as_absent() {
        // Python `if session_id:` - "" is falsy.
        let bus = MessageBus::new(None, None);
        assert_eq!(bus.p2p_topic(Some("")), "default__p2p__");
        assert_eq!(bus.pubsub_topic(Some("")), "default__pubsub__");
    }

    #[test]
    fn topics_use_the_configured_team_id() {
        let config = MessageBusConfig {
            team_id: Some("team_a".to_string()),
            ..Default::default()
        };
        let bus = MessageBus::new(Some(config), None);
        assert_eq!(bus.p2p_topic(None), "team_a__p2p__");
        assert_eq!(bus.p2p_topic(Some("s1")), "team_a_s1__p2p__");
        assert_eq!(bus.pubsub_topic(Some("s1")), "team_a_s1__pubsub__");
    }

    #[tokio::test]
    async fn start_and_stop_are_idempotent() {
        let bus = MessageBus::new_with_ports(None, None, None, None);
        assert!(!bus.is_running());
        bus.start().await;
        assert!(bus.is_running());
        bus.start().await; // second start is a no-op
        assert!(bus.is_running());
        bus.stop().await;
        assert!(!bus.is_running());
        bus.stop().await; // stopping twice is a no-op
        assert!(!bus.is_running());
    }

    #[tokio::test]
    async fn send_returns_the_recipients_response() {
        let (bus, stub, _events) = started_bus().await;
        let response = bus
            .send(Value::from("hello"), "b", Some("a"), None, None)
            .await
            .unwrap();
        assert_eq!(response, Value::from("b-response"));
        let calls = stub.calls.lock().expect("lock");
        assert_eq!(calls.len(), 1);
        assert_eq!(calls[0].agent_id, "b");
        assert_eq!(calls[0].inputs, Value::from("hello"));
        assert_eq!(calls[0].session_id, None);
    }

    #[tokio::test]
    async fn send_carries_the_session_id_to_the_executor() {
        let (bus, stub, _events) = started_bus().await;
        bus.send(Value::from(1), "b", Some("a"), Some("s-42"), None)
            .await
            .unwrap();
        // No runtime lookup is installed, so the bare session id is carried.
        let calls = stub.calls.lock().expect("lock");
        assert_eq!(calls[0].session_id.as_deref(), Some("s-42"));
    }

    #[tokio::test]
    async fn send_without_a_session_id_passes_no_session() {
        let (bus, stub, _events) = started_bus().await;
        bus.send(Value::from(1), "b", None, None, None)
            .await
            .unwrap();
        let calls = stub.calls.lock().expect("lock");
        assert_eq!(calls[0].session_id, None);
    }

    #[tokio::test]
    async fn send_emits_the_p2p_event() {
        let (bus, _stub, events) = started_bus().await;
        bus.send(Value::from(1), "b", Some("a"), Some("sess"), None)
            .await
            .unwrap();
        let seen = events.seen.lock().expect("lock");
        assert_eq!(seen.len(), 1);
        assert_eq!(seen[0].0, TeamEvent::P2pReceived);
        assert_eq!(seen[0].1.get("sender"), Some(&Value::from("a")));
        assert_eq!(seen[0].1.get("recipient"), Some(&Value::from("b")));
    }

    #[tokio::test]
    async fn send_reports_a_recipient_failure_as_a_process_error() {
        let stub = Arc::new(StubExecutor {
            failing: vec!["b".to_string()],
            ..Default::default()
        });
        let (bus, _events) = started_bus_with(stub).await;
        let error = bus
            .send(Value::from(1), "b", None, None, None)
            .await
            .unwrap_err();
        // The router's error is wrapped into 110213 by the bus's P2P handler;
        // the response channel then closes, which `send` reports with the same
        // code (Python double-wraps identically - module doc, divergence 7).
        assert_eq!(
            error.status(),
            StatusCode::MessageQueueMessageProcessExecutionError
        );
    }

    #[tokio::test]
    async fn send_without_an_executor_fails() {
        let bus = MessageBus::new_with_ports(None, None, None, None);
        bus.start().await;
        let error = bus
            .send(Value::from(1), "b", None, None, None)
            .await
            .unwrap_err();
        assert_eq!(
            error.status(),
            StatusCode::MessageQueueMessageProcessExecutionError
        );
    }

    #[tokio::test]
    async fn send_times_out_on_a_silent_recipient() {
        let (bus, _events) = started_bus_with(Arc::new(SilentExecutor)).await;
        let error = bus
            .send(Value::from(1), "b", None, None, Some(0.05))
            .await
            .unwrap_err();
        assert_eq!(
            error.status(),
            StatusCode::MessageQueueMessageProcessExecutionError
        );
        assert!(error.message().contains("timeout"), "{}", error.message());
    }

    #[tokio::test]
    async fn a_zero_timeout_means_no_timeout() {
        // Python `if timeout:` - 0 is falsy, so the reply is awaited forever.
        let (bus, _stub, _events) = started_bus().await;
        let response = bus
            .send(Value::from(1), "b", None, None, Some(0.0))
            .await
            .unwrap();
        assert_eq!(response, Value::from("b-response"));
    }

    #[tokio::test]
    async fn publish_invokes_every_subscriber() {
        let (bus, stub, _events) = started_bus().await;
        bus.add_subscription("a", "code_events");
        bus.add_subscription("b", "code_events");
        bus.publish(Value::from("payload"), "code_events", Some("sender"), None)
            .await
            .unwrap();
        assert_eq!(
            wait_for_calls(&stub, 2).await,
            vec!["a".to_string(), "b".to_string()]
        );
    }

    #[tokio::test]
    async fn publish_without_subscribers_is_not_an_error() {
        let (bus, stub, _events) = started_bus().await;
        bus.publish(Value::from(1), "nobody_listens", None, None)
            .await
            .unwrap();
        tokio::time::sleep(Duration::from_millis(50)).await;
        assert!(called_agents(&stub).is_empty());
    }

    #[tokio::test]
    async fn publish_uses_wildcard_patterns() {
        let (bus, stub, _events) = started_bus().await;
        bus.add_subscription("a", "code_*");
        bus.publish(Value::from(1), "code_events", None, None)
            .await
            .unwrap();
        assert_eq!(wait_for_calls(&stub, 1).await, vec!["a".to_string()]);
    }

    #[tokio::test]
    async fn publish_keeps_going_when_a_subscriber_fails() {
        let stub = Arc::new(StubExecutor {
            failing: vec!["a".to_string()],
            ..Default::default()
        });
        let (bus, _events) = started_bus_with(stub.clone()).await;
        bus.add_subscription("a", "t");
        bus.add_subscription("b", "t");
        bus.publish(Value::from(1), "t", None, None).await.unwrap();
        assert_eq!(
            wait_for_calls(&stub, 2).await,
            vec!["a".to_string(), "b".to_string()]
        );
    }

    #[tokio::test]
    async fn publish_emits_one_event_per_subscriber() {
        let (bus, _stub, events) = started_bus().await;
        bus.add_subscription("a", "t");
        bus.publish(Value::from(1), "t", Some("s"), Some("sess"))
            .await
            .unwrap();
        assert_eq!(wait_for_events(&events, 1).await, 1);
        let seen = events.seen.lock().expect("lock");
        assert_eq!(seen.len(), 1);
        assert_eq!(seen[0].0, TeamEvent::PubSubReceived);
        assert_eq!(seen[0].1.get("subscriber"), Some(&Value::from("a")));
        assert_eq!(seen[0].1.get("topic_id"), Some(&Value::from("t")));
        assert_eq!(seen[0].1.get("session_id"), Some(&Value::from("sess")));
    }

    #[tokio::test]
    async fn publish_without_a_session_uses_the_session_less_topic() {
        let (bus, stub, _events) = started_bus().await;
        bus.add_subscription("a", "t");
        bus.publish(Value::from(1), "t", None, None).await.unwrap();
        assert_eq!(wait_for_calls(&stub, 1).await, vec!["a".to_string()]);
        // Session-scoped publishes use the same pattern registry, so the
        // subscriber is reached from both topics (Python's design).
        bus.publish(Value::from(1), "t", None, Some("s2"))
            .await
            .unwrap();
        assert_eq!(wait_for_calls(&stub, 2).await.len(), 2);
    }

    #[tokio::test]
    async fn cleanup_session_deactivates_without_releasing_the_topic() {
        // Python's `cleanup_session` deactivates the subscription and drops it
        // from `_active_subscriptions`, but never touches the queue's own topic
        // registry, so a later send on the same session topic raises
        // "already subscribed" (rust maps that to 110210). Kept 1:1 - see the
        // module doc, quirk 11.
        let (bus, _stub, _events) = started_bus().await;
        bus.send(Value::from(1), "b", None, Some("s1"), None)
            .await
            .unwrap();
        bus.publish(Value::from(1), "t", None, Some("s1"))
            .await
            .unwrap();
        bus.cleanup_session("s1").await;

        let error = bus
            .send(Value::from(2), "b", None, Some("s1"), None)
            .await
            .unwrap_err();
        assert_eq!(
            error.status(),
            StatusCode::MessageQueueTopicSubscriptionError
        );

        // Other sessions are untouched, and cleanup of an unknown session is a
        // no-op.
        bus.send(Value::from(2), "b", None, Some("s2"), None)
            .await
            .unwrap();
        bus.cleanup_session("s1").await;
        bus.cleanup_session("never_seen").await;
    }

    #[tokio::test]
    async fn stop_deactivates_subscriptions_so_topics_can_be_reused() {
        let (bus, _stub, _events) = started_bus().await;
        bus.send(Value::from(1), "b", None, Some("s1"), None)
            .await
            .unwrap();
        bus.stop().await;
        bus.start().await;
        bus.send(Value::from(2), "b", None, Some("s1"), None)
            .await
            .unwrap();
    }

    #[tokio::test]
    async fn subscriptions_are_registered_and_listed() {
        let bus = MessageBus::new_with_ports(None, None, None, None);
        bus.add_subscription("a", "code_events");
        bus.add_subscription("a", "code_*");
        bus.add_subscription("b", "review");
        assert_eq!(bus.get_subscription_count(), 3);

        let all = bus.list_subscriptions(None);
        assert_eq!(
            all,
            serde_json::json!({
                "subscriptions": {"code_events": ["a"], "code_*": ["a"], "review": ["b"]}
            })
        );

        let one = bus.list_subscriptions(Some("a"));
        assert_eq!(
            one,
            serde_json::json!({"agent_id": "a", "topics": ["code_*", "code_events"]})
        );

        bus.remove_subscription("a", "code_events");
        assert_eq!(bus.get_subscription_count(), 2);
        bus.remove_all_subscriptions("a");
        assert_eq!(bus.get_subscription_count(), 1);
    }

    #[tokio::test]
    async fn subscriptions_are_shared_with_the_router() {
        // One registry: a pattern registered through the bus is what the router
        // matches a published envelope against.
        let (bus, stub, _events) = started_bus().await;
        bus.add_subscription("a", "t");
        let envelope = MessageEnvelope::new("m1", Value::from(1)).with_topic_id("t");
        bus.router.route_pubsub_message(&envelope).await;
        assert_eq!(called_agents(&stub), vec!["a".to_string()]);
    }

    #[test]
    fn envelope_decode_rejects_non_envelopes() {
        let error = deserialize_envelope(Value::from("nope"), "P2P").unwrap_err();
        assert_eq!(
            error.status(),
            StatusCode::MessageQueueMessageProcessExecutionError
        );
        assert!(error.message().contains("Invalid P2P message payload"));
    }

    #[test]
    fn envelope_decode_round_trips_through_the_queue_payload() {
        let envelope = MessageEnvelope::new("m1", Value::from("payload"))
            .with_sender("a")
            .with_recipient("b");
        let payload = serde_json::to_value(&envelope).unwrap();
        assert_eq!(deserialize_envelope(payload, "P2P").unwrap(), envelope);
    }

    #[tokio::test]
    async fn nested_send_does_not_deadlock() {
        // Reentrancy: an agent invoked by the P2P consumer of topic T sends
        // another P2P message onto the *same* topic - there is one P2P topic
        // per session, not per agent. Python spawns the handler task for
        // exactly this reason; awaiting the handler inline in the consumer
        // would deadlock here.
        let stub = Arc::new(StubExecutor {
            nested_from: Some("b".to_string()),
            ..Default::default()
        });
        let (bus, _events) = started_bus_with(stub.clone()).await;
        *stub.nested.lock().expect("lock") = Some(("c".to_string(), bus.clone()));

        let response = tokio::time::timeout(
            Duration::from_secs(5),
            bus.send(Value::from("outer"), "b", None, None, None),
        )
        .await
        .expect("nested send deadlocked")
        .unwrap();
        assert_eq!(response, Value::from("b-response"));
        let mut called = called_agents(&stub);
        called.sort();
        assert_eq!(called, vec!["b".to_string(), "c".to_string()]);
    }

    fn called_agents(stub: &Arc<StubExecutor>) -> Vec<String> {
        stub.calls
            .lock()
            .expect("lock")
            .iter()
            .map(|call| call.agent_id.clone())
            .collect()
    }

    /// Pub-Sub is fire-and-forget (Python `publish` returns as soon as the
    /// envelope is enqueued), so deliveries are observed by polling.
    async fn wait_for_calls(stub: &Arc<StubExecutor>, expected: usize) -> Vec<String> {
        for _ in 0..200 {
            if called_agents(stub).len() >= expected {
                break;
            }
            tokio::time::sleep(Duration::from_millis(10)).await;
        }
        let mut called = called_agents(stub);
        called.sort();
        called
    }

    /// Same as [`wait_for_calls`], for emitted events.
    async fn wait_for_events(events: &Arc<StubEvents>, expected: usize) -> usize {
        for _ in 0..200 {
            let seen = events.seen.lock().expect("lock").len();
            if seen >= expected {
                return seen;
            }
            tokio::time::sleep(Duration::from_millis(10)).await;
        }
        events.seen.lock().expect("lock").len()
    }
}
