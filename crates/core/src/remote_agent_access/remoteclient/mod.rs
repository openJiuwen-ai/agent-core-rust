//! Remote-client subsystem — mirrors Java
//! `com.openjiuwen.core.runner.drunner.remoteclient` in full (the Java package
//! holds every remote-client piece together: the shared abstractions +
//! protocol/config/factory + the A2A and MQ provider families).
//!
//! 1:1 Java-class mapping:
//! - `RemoteClient` / `RemoteClientConfig` / `ProtocolEnum` /
//!   `RemoteClientProvider` / `RemoteClientFactory` / `RemoteAgent` + the
//!   `A2aRemoteClient` impl: this `mod.rs`
//! - `A2aCapableRemoteAgent.java` → [`a2a_capable_remote_agent`]
//! - `StreamingRemoteAgent.java` → [`streaming_remote_agent`]
//! - `MqRemoteClient.java` → [`mq_remote_client`]
//! - `provider/A2ARemoteClientProvider.java` → the `A2aRemoteClientProvider`
//!   impl in this `mod.rs`; `provider/MqRemoteClientProvider.java` →
//!   [`mq_remote_client`]
//! - the agent registry (JNI-side `register_remote_agent` / `get_remote_agent`
//!   bridge) lives in [`remote_agent_registry`]
//! - [`attach`]: unified remote A2A attach/detach entry (SoftBus + HTTP A2A
//!   方案一 §4.3 minimal cut; no Java gold)
//! - [`card_adapter`]: remote A2A Agent Card → core `AgentCard` metadata
//!   adapter (方案一线 C; no Java gold)

// —— 2026-10-14（P7b）：本模块**两半分属两把刀**（§8-12）。
//    A2A 半边（本文件下半 + 下表三文件）随 `duplex_agent`；MQ 半边随 `runner`；
//    之上的共享抽象（`ProtocolEnum` / 配置 / 三个 trait / `RemoteClientFactory` /
//    `RemoteAgent` 一族）两半都用 ⇒ 恒在。模块本体在 `remote_agent_access/mod.rs`
//    按 `any(runner, duplex_agent)` 门控。 ——
#[cfg(feature = "duplex_agent")]
mod a2a_capable_remote_agent;
#[cfg(feature = "duplex_agent")]
pub mod attach;
#[cfg(feature = "duplex_agent")]
pub mod card_adapter;
#[cfg(feature = "runner")]
pub mod mq_remote_client;
#[cfg(feature = "duplex_agent")]
mod photo_attachment;
#[cfg(feature = "duplex_agent")]
mod remote_agent_registry;
#[cfg(feature = "duplex_agent")]
mod streaming_remote_agent;

#[cfg(feature = "duplex_agent")]
pub use a2a_capable_remote_agent::A2aCapableRemoteAgent;
#[cfg(feature = "duplex_agent")]
pub use attach::{
    attach_remote_a2a_agent, attached_agent_id_by_device, attached_remote_agent_ids,
    attached_remote_card, detach_remote_a2a_agent, set_remote_ability_lifecycle_hook,
    RemoteA2aAttachConfig, RemoteAbilityLifecycle,
};
#[cfg(feature = "duplex_agent")]
pub use card_adapter::{remote_card_to_agent_card, remote_tool_name};
#[cfg(feature = "runner")]
pub use mq_remote_client::{MqRemoteClient, MqRemoteClientProvider};
#[cfg(feature = "duplex_agent")]
pub use remote_agent_registry::{
    get_remote_agent, register_remote_agent, unregister_remote_agent,
};
#[cfg(feature = "duplex_agent")]
pub use streaming_remote_agent::{A2aTransportProvider, ResolvedTransport, StreamingRemoteAgent};

use std::collections::HashMap;
use std::sync::{Arc, Mutex, OnceLock};

use serde::{Deserialize, Serialize};

use crate::common::exception::{build_error, BaseError, StatusCode};
use crate::common::{tags_match, TagMatchStrategy};
// —— A2A 半边专用（P7b）——关刀态下这些依赖整个消失（`LfA2aClient` 随 `a2a_client`
//    刀，`duplex_agent` 的闭包硬带它）。 ——
#[cfg(feature = "duplex_agent")]
use std::collections::BTreeMap;
#[cfg(feature = "duplex_agent")]
use futures::StreamExt;
#[cfg(feature = "duplex_agent")]
use crate::common::pending_remote_delegation_keys::PendingRemoteDelegationKeys;
#[cfg(feature = "duplex_agent")]
use crate::a2a::client::LfA2aClient;
#[cfg(feature = "duplex_agent")]
use crate::a2a::common::a2a_json_trace_log;
#[cfg(feature = "duplex_agent")]
use crate::a2a::common::a2a_timing_log;
#[cfg(feature = "duplex_agent")]
use crate::a2a::{
    client_stream, event_merger, spec_mapper, transformer, A2aClient, A2aClientConfig,
    DEFAULT_TIMEOUT as A2A_DEFAULT_TIMEOUT,
};

// ---------------------------------------------------------------------------
// Final-output flush hook（依赖倒置：本模块不回指 duplexagent）
// ---------------------------------------------------------------------------

/// Process-wide hook that forwards a merged final output to the duplexagent
/// stream bridge. Installed by `remote_a2a_stream_bridge::bind` before any
/// streaming invoke runs; no-op until installed (mirrors the
/// `RemoteClientFactory::global()` OnceLock pattern). This inverts the former
/// direct call into `duplexagent`, keeping `remote_agent_access` free of any
/// upward dependency.
#[cfg(feature = "duplex_agent")]
static FINAL_OUTPUT_FLUSH_HOOK: OnceLock<
    Arc<dyn Fn(&serde_json::Value, &str, Option<&str>) + Send + Sync>,
> =
    OnceLock::new();

/// Install the final-output flush hook (idempotent; first installation wins).
/// 随 `duplex_agent` 刀（P7b）：安装方（`duplexagent/remote_a2a_stream_bridge.rs`）
/// 与读者（本文件的 A2A invoke 路径）都只在该刀内。
#[cfg(feature = "duplex_agent")]
pub fn set_final_output_flush_hook(
    hook: Arc<dyn Fn(&serde_json::Value, &str, Option<&str>) + Send + Sync>,
) {
    let _ = FINAL_OUTPUT_FLUSH_HOOK.set(hook);
}

// ---------------------------------------------------------------------------
// ProtocolEnum
// ---------------------------------------------------------------------------

/// Remote-client protocol.
///
/// Mirrors Java `ProtocolEnum` (MQ / A2A).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum ProtocolEnum {
    Mq,
    A2a,
}

impl ProtocolEnum {
    pub fn as_str(&self) -> &'static str {
        match self {
            ProtocolEnum::Mq => "mq",
            ProtocolEnum::A2a => "a2a",
        }
    }

    pub fn from_str(s: &str) -> Option<Self> {
        match s.to_ascii_lowercase().as_str() {
            "mq" => Some(ProtocolEnum::Mq),
            "a2a" => Some(ProtocolEnum::A2a),
            _ => None,
        }
    }
}

impl Default for ProtocolEnum {
    fn default() -> Self {
        ProtocolEnum::Mq
    }
}

// ---------------------------------------------------------------------------
// RemoteClientConfig
// ---------------------------------------------------------------------------

/// Configuration for a single remote client.
///
/// Mirrors Java `RemoteClientConfig` (`@Data @Builder`):
/// id / version / name / description / protocol / type / topic / url / kwargs.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct RemoteClientConfig {
    #[serde(default)]
    pub id: String,
    #[serde(default = "default_version")]
    pub version: String,
    #[serde(default)]
    pub name: String,
    #[serde(default)]
    pub description: String,
    #[serde(default)]
    pub protocol: ProtocolEnum,
    /// MQ backend type string (e.g. "pulsar" / "fake") when protocol == Mq.
    /// Wire key is `type` (java `RemoteClientConfig.type`).
    #[serde(rename = "type", default)]
    pub type_: String,
    #[serde(default)]
    pub topic: String,
    #[serde(default)]
    pub url: String,
    /// Headers injected on every outbound request (mirrors java
    /// `RemoteClientConfig.authHeaders`). Re-read per request by the A2A client
    /// so a rotating token takes effect without rebuilding the transport.
    #[serde(default)]
    pub auth_headers: HashMap<String, String>,
    /// Verify the remote certificate chain (mirrors java
    /// `RemoteClientConfig.verifySsl`, default `true`).
    #[serde(default = "default_verify_ssl")]
    pub verify_ssl: bool,
    /// Filesystem path to a PEM CA bundle (mirrors java
    /// `RemoteClientConfig.sslCert` — a path, not the certificate body).
    #[serde(default)]
    pub ssl_cert: Option<String>,
    #[serde(default)]
    pub kwargs: HashMap<String, serde_json::Value>,
}

fn default_version() -> String {
    "v1".to_string()
}

fn default_verify_ssl() -> bool {
    true
}

impl Default for RemoteClientConfig {
    fn default() -> Self {
        Self {
            id: String::new(),
            version: default_version(),
            name: String::new(),
            description: String::new(),
            protocol: ProtocolEnum::default(),
            type_: String::new(),
            topic: String::new(),
            url: String::new(),
            auth_headers: HashMap::new(),
            verify_ssl: default_verify_ssl(),
            ssl_cert: None,
            kwargs: HashMap::new(),
        }
    }
}

impl RemoteClientConfig {
    pub fn builder() -> RemoteClientConfigBuilder {
        RemoteClientConfigBuilder::default()
    }
}

#[derive(Default)]
pub struct RemoteClientConfigBuilder {
    id: Option<String>,
    version: Option<String>,
    name: Option<String>,
    description: Option<String>,
    protocol: Option<ProtocolEnum>,
    type_: Option<String>,
    topic: Option<String>,
    url: Option<String>,
    auth_headers: Option<HashMap<String, String>>,
    verify_ssl: Option<bool>,
    ssl_cert: Option<String>,
    kwargs: Option<HashMap<String, serde_json::Value>>,
}

impl RemoteClientConfigBuilder {
    pub fn id(mut self, v: impl Into<String>) -> Self {
        self.id = Some(v.into());
        self
    }
    pub fn version(mut self, v: impl Into<String>) -> Self {
        self.version = Some(v.into());
        self
    }
    pub fn name(mut self, v: impl Into<String>) -> Self {
        self.name = Some(v.into());
        self
    }
    pub fn description(mut self, v: impl Into<String>) -> Self {
        self.description = Some(v.into());
        self
    }
    pub fn protocol(mut self, v: ProtocolEnum) -> Self {
        self.protocol = Some(v);
        self
    }
    pub fn type_(mut self, v: impl Into<String>) -> Self {
        self.type_ = Some(v.into());
        self
    }
    pub fn topic(mut self, v: impl Into<String>) -> Self {
        self.topic = Some(v.into());
        self
    }
    pub fn url(mut self, v: impl Into<String>) -> Self {
        self.url = Some(v.into());
        self
    }
    pub fn auth_headers(mut self, v: HashMap<String, String>) -> Self {
        self.auth_headers = Some(v);
        self
    }
    pub fn verify_ssl(mut self, v: bool) -> Self {
        self.verify_ssl = Some(v);
        self
    }
    pub fn ssl_cert(mut self, v: impl Into<String>) -> Self {
        self.ssl_cert = Some(v.into());
        self
    }
    pub fn kwargs(mut self, v: HashMap<String, serde_json::Value>) -> Self {
        self.kwargs = Some(v);
        self
    }

    pub fn build(self) -> RemoteClientConfig {
        RemoteClientConfig {
            id: self.id.unwrap_or_default(),
            version: self.version.unwrap_or_else(default_version),
            name: self.name.unwrap_or_default(),
            description: self.description.unwrap_or_default(),
            protocol: self.protocol.unwrap_or_default(),
            type_: self.type_.unwrap_or_default(),
            topic: self.topic.unwrap_or_default(),
            url: self.url.unwrap_or_default(),
            auth_headers: self.auth_headers.unwrap_or_default(),
            verify_ssl: self.verify_ssl.unwrap_or_else(default_verify_ssl),
            ssl_cert: self.ssl_cert,
            kwargs: self.kwargs.unwrap_or_default(),
        }
    }
}

// ---------------------------------------------------------------------------
// RemoteClient + RemoteClientProvider + RemoteClientFactory
// ---------------------------------------------------------------------------

/// Output of a remote invocation - opaque map (mirrors Java `Map<String,Object>`).
pub type RemoteInvokeResult = HashMap<String, serde_json::Value>;

/// A streaming frame emitted by `RemoteClient::stream` / `stream_async`.
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct RemoteStreamFrame {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub payload: Option<serde_json::Value>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub done: Option<bool>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub error: Option<String>,
}

/// Remote-client contract.
///
/// Mirrors Java `RemoteClient` interface: synchronous `invoke`/`stream` plus
/// reactive async defaults. The Rust trait exposes `invoke`/`stream` as
/// `async fn` (the Java reactive variants become the async counterparts).
/// Concrete impls: `MqRemoteClient` and `A2aRemoteClient` (the pure-Rust A2A
/// transport — the JNI bridge keeps Java to a thin data pipe: per-invoke
/// endpoint resolution + config, everything else runs here).
#[async_trait::async_trait]
pub trait RemoteClient: Send + Sync {
    fn protocol(&self) -> ProtocolEnum;

    async fn start(&self) -> Result<(), BaseError>;
    async fn stop(&self) -> Result<(), BaseError>;
    fn is_started(&self) -> bool;
    fn is_stopped(&self) -> bool;

    /// Invoke the remote agent with inputs and a timeout (seconds).
    async fn invoke(
        &self,
        inputs: HashMap<String, serde_json::Value>,
        timeout: f64,
    ) -> Result<RemoteInvokeResult, BaseError>;

    /// Stream from the remote agent. Yields frames until a `done`/`error` frame.
    async fn stream(
        &self,
        inputs: HashMap<String, serde_json::Value>,
        timeout: f64,
    ) -> Result<Vec<RemoteStreamFrame>, BaseError>;

    /// Cancel a remote task by id. Returns `Ok(true)` if the cancellation was
    /// accepted, `Ok(false)` if the client does not support cancellation or the
    /// task id is unknown. Mirrors Java `A2ARemoteClient.cancelTask(String)`:
    /// only A2A-backed clients implement it; MQ clients default to `false`.
    ///
    /// The default returns `Ok(false)` so non-A2A `RemoteClient` impls (e.g.
    /// `MqRemoteClient`) are unaffected.
    async fn cancel_task(&self, _task_id: &str) -> Result<bool, BaseError> {
        Ok(false)
    }
}

/// Provider SPI for `RemoteClient`.
///
/// Mirrors Java `RemoteClientProvider`: a `typeName` + a factory that builds a
/// client from a `RemoteClientConfig`.
pub trait RemoteClientProvider: Send + Sync {
    fn type_name(&self) -> &'static str;
    fn create(&self, config: RemoteClientConfig) -> Result<Arc<dyn RemoteClient>, BaseError>;
}

/// Registry of remote-client providers.
///
/// Mirrors Java `RemoteClientFactory.REGISTRY` (ConcurrentHashMap) + ServiceLoader
/// discovery. Rust uses an explicit `register` API instead of classpath
/// ServiceLoader; the bundled A2A provider is pre-registered and hosts may
/// register more.
pub struct RemoteClientFactory {
    providers: Mutex<HashMap<String, Arc<dyn RemoteClientProvider>>>,
}

impl RemoteClientFactory {
    fn new() -> Self {
        let factory = Self {
            providers: Mutex::new(HashMap::new()),
        };
        // Built-in default: the A2A provider (mirrors Java's bundled
        // `A2ARemoteClientProvider`). The Java host's richer
        // `JiuwenA2aRemoteClientProvider` overrides "a2a" via `register` once
        // the JNI bridge wires it; this Rust default is the fallback when no
        // Java provider is registered.
        // 随 `duplex_agent` 刀（P7b）：预注册的是 A2A provider，且**关刀态下没有任何
        // provider 会被预注册**（MQ provider 在 Java/Rust 两侧都靠扩展方 `register`，
        // 见 `mq_remote_client.rs` 的文件头）⇒ 工厂在关刀态是一张空表，行为与今天
        // 「A2A provider 挂着但从不被 MQ 配置命中」在 MQ 路径上完全一致。
        #[cfg(feature = "duplex_agent")]
        let _ = factory.register_internal("a2a", Arc::new(A2aRemoteClientProvider));
        factory
    }

    fn global() -> &'static RemoteClientFactory {
        static FACTORY: OnceLock<RemoteClientFactory> = OnceLock::new();
        FACTORY.get_or_init(RemoteClientFactory::new)
    }

    fn register_internal(&self, type_name: &str, provider: Arc<dyn RemoteClientProvider>) {
        if let Ok(mut map) = self.providers.lock() {
            map.insert(type_name.to_string(), provider);
        }
    }

    /// Register a provider under its `typeName`, case-insensitively (mirrors
    /// Java `register(provider)`, which keys on `typeName` and is overridden by
    /// a later registration with the same name). Lower-casing lets a Java
    /// provider registered as `"A2A"` override the bundled `"a2a"` default.
    pub fn register(provider: Arc<dyn RemoteClientProvider>) {
        let name = provider.type_name().to_lowercase();
        Self::global().register_internal(&name, provider);
    }

    /// Whether a provider is registered for the given type name
    /// (case-insensitive lookup).
    pub fn has_provider(type_name: &str) -> bool {
        let key = type_name.to_lowercase();
        Self::global()
            .providers
            .lock()
            .map(|m| m.contains_key(&key))
            .unwrap_or(false)
    }

    /// Create a client from config. Lookup order: `type` (case-insensitive),
    /// then protocol name (`"a2a"` / `"mq"`). Mirrors Java
    /// `RemoteClientFactory.create`, which resolves by protocol and throws
    /// `REMOTE_AGENT_EXECUTION_ERROR` when no provider is registered.
    pub fn create(config: RemoteClientConfig) -> Result<Arc<dyn RemoteClient>, BaseError> {
        let map = Self::global().providers.lock().map_err(|e| {
            build_error(
                StatusCode::ResourceProviderInvalid,
                format!("provider registry lock poisoned: {e}"),
            )
        })?;
        // Try type-specific provider first (case-insensitive).
        if !config.type_.is_empty() {
            if let Some(p) = map.get(&config.type_.to_lowercase()) {
                return p.create(config);
            }
        }
        // Then protocol name.
        if let Some(p) = map.get(config.protocol.as_str()) {
            return p.create(config);
        }
        Err(build_error(
            StatusCode::RemoteAgentExecutionError,
            format!(
                "agent_id={}, reason=No RemoteClientProvider registered for protocol={:?} type={}",
                config.id, config.protocol, config.type_
            ),
        ))
    }
}

// ---------------------------------------------------------------------------
// A2aRemoteClient - RemoteClient backed by the A2A LF SDK
// —— 以下至 `A2aRemoteClientProvider` 的 impl 结束，整段是 **A2A 半边**（P7b）：
//    凡命名 `LfA2aClient` / `client_stream` / `event_merger` / `spec_mapper` /
//    `transformer` / 两个 a2a 日志面或 flush hook 的项，一律随 `duplex_agent` 刀。 ——
// ---------------------------------------------------------------------------

/// A [`RemoteClient`] backed by the A2A protocol, delegating to an internal
/// [`LfA2aClient`] (JSON-RPC over HTTP with SSE streaming).
///
/// Mirrors Java `A2ARemoteClient implements RemoteClient`: `start`/`stop` flip
/// a started flag; `invoke` mirrors Java `invoke` = `invokeStreaming(inputs,
/// null)` — it drives the native streaming poll loop
/// ([`client_stream::send_streaming`], the same driver the JNI poll loop used),
/// merges the raw events ([`event_merger`]), injects `task_id` /
/// `remote_base_url`, and flushes the final output to the tool column (the
/// no-onEvent path); `stream` yields the raw A2A events as frames (the caller
/// merges). This client is the pure-Rust transport — the JNI host resolves the
/// per-invoke endpoint (dynamic `agentCardResolver` discovery) and supplies it
/// via the config, so no Java client object is wrapped on the hot path.
#[cfg(feature = "duplex_agent")]
pub struct A2aRemoteClient {
    config: RemoteClientConfig,
    client: Arc<LfA2aClient>,
    /// The resolved service base url (java `A2aClientSpecMapper.resolveServiceBaseUrl`),
    /// injected into merged results under `remote_base_url` so the sticky-url
    /// delegation chain can re-resolve on resume.
    base_url: Option<String>,
    started: Mutex<bool>,
}

#[cfg(feature = "duplex_agent")]
impl A2aRemoteClient {
    /// Build an A2A remote client from a config (requires a non-empty `url`).
    /// Mirrors Java `A2ARemoteClient(RemoteClientConfig)`, which throws
    /// `IllegalArgumentException` on a blank endpoint.
    pub fn new(config: RemoteClientConfig) -> Result<Self, BaseError> {
        if config.url.is_empty() {
            return Err(build_error(
                StatusCode::RemoteAgentExecutionError,
                format!(
                    "agent_id={}, reason=A2A remote client requires a non-empty url",
                    config.id
                ),
            ));
        }
        // Thread the TLS / auth fields through to the A2A client, mirroring java
        // `JiuwenA2aRemoteClientFactory` → `A2aHttpClients.create(config)`
        // (TLS via A2aTransportHttpClientSupport / SslUtils, headers via
        // A2aDynamicAuthHttpClient's per-request re-read). `kwargs["card"]`
        // carries the local openjiuwen `AgentCard`, folded into the advertised
        // A2A card (java `A2ARemoteClient.resolveCard`).
        let card = config.kwargs.get("card").filter(|v| !v.is_null()).cloned();
        let a2a_cfg = A2aClientConfig {
            endpoint: config.url.clone(),
            streaming: true,
            auth_headers: config.auth_headers.clone(),
            verify_ssl: config.verify_ssl,
            ssl_cert: config.ssl_cert.clone(),
            card,
        };
        Ok(Self {
            config,
            client: Arc::new(LfA2aClient::new(a2a_cfg)),
            base_url: None,
            started: Mutex::new(false),
        })
    }

    /// Attach the resolved service base url (mirrors java
    /// `resolveServiceBaseUrl` → merged `remote_base_url` injection).
    pub fn with_base_url(mut self, base_url: String) -> Self {
        self.base_url = Some(base_url);
        self
    }

    fn ensure_started(&self) {
        if let Ok(mut s) = self.started.lock() {
            *s = true;
        }
    }

    /// The bound config (for diagnostics).
    pub fn config(&self) -> &RemoteClientConfig {
        &self.config
    }

    /// Agent name for A2A trace logs — mirrors Java
    /// `A2ARemoteClient.resolveAgentName(effectiveCard)` (card name; falls back
    /// to the config id and finally a diagnostics placeholder).
    fn agent_name(&self) -> String {
        if !self.config.name.trim().is_empty() {
            self.config.name.clone()
        } else if !self.config.id.trim().is_empty() {
            self.config.id.clone()
        } else {
            "a2a-remote-agent".to_string()
        }
    }
}

/// Build the client timing correlation extras from the outbound request —
/// mirrors Java `A2aTimingLog.messageCorrelation(taskId, contextId, messageId)`
/// resolved from the assembled outbound message.
#[cfg(feature = "duplex_agent")]
fn outbound_message_correlation(request: &serde_json::Value) -> BTreeMap<String, serde_json::Value> {
    a2a_timing_log::message_correlation(
        outbound_task_id(request).as_deref(),
        outbound_context_id(request).as_deref(),
        outbound_message_id(request).as_deref(),
    )
}

#[cfg(feature = "duplex_agent")]
fn outbound_task_id(request: &serde_json::Value) -> Option<String> {
    request
        .as_object()?
        .get("task_id")
        .or_else(|| request.as_object()?.get("taskId"))
        .and_then(serde_json::Value::as_str)
        .filter(|s| !s.trim().is_empty())
        .map(String::from)
}

#[cfg(feature = "duplex_agent")]
fn outbound_context_id(request: &serde_json::Value) -> Option<String> {
    request
        .as_object()?
        .get("context_id")
        .or_else(|| request.as_object()?.get("contextId"))
        .and_then(serde_json::Value::as_str)
        .filter(|s| !s.trim().is_empty())
        .map(String::from)
}

#[cfg(feature = "duplex_agent")]
fn outbound_message_id(request: &serde_json::Value) -> Option<String> {
    request
        .as_object()?
        .get("message_id")
        .or_else(|| request.as_object()?.get("messageId"))
        .and_then(serde_json::Value::as_str)
        .filter(|s| !s.trim().is_empty())
        .map(String::from)
}

#[cfg(feature = "duplex_agent")]
fn event_count_fields(
    task_id: Option<&str>,
    event_count: usize,
) -> BTreeMap<String, serde_json::Value> {
    let mut fields = a2a_timing_log::extra_kv("taskId", task_id.map(|s| serde_json::json!(s)));
    fields.insert(
        "eventCount".to_string(),
        serde_json::Value::from(event_count as u64),
    );
    fields
}

#[async_trait::async_trait]
#[cfg(feature = "duplex_agent")]
impl RemoteClient for A2aRemoteClient {
    fn protocol(&self) -> ProtocolEnum {
        ProtocolEnum::A2a
    }

    async fn start(&self) -> Result<(), BaseError> {
        if let Ok(mut s) = self.started.lock() {
            *s = true;
        }
        Ok(())
    }

    async fn stop(&self) -> Result<(), BaseError> {
        if let Ok(mut s) = self.started.lock() {
            *s = false;
        }
        Ok(())
    }

    fn is_started(&self) -> bool {
        self.started.lock().map(|s| *s).unwrap_or(false)
    }

    fn is_stopped(&self) -> bool {
        !self.is_started()
    }

    async fn invoke(
        &self,
        inputs: HashMap<String, serde_json::Value>,
        timeout: f64,
    ) -> Result<RemoteInvokeResult, BaseError> {
        // Mirrors Java `A2ARemoteClient.invoke` = `invokeStreaming(inputs,
        // null)`: stream all events, merge the raw events, inject `task_id` +
        // `remote_base_url`, and flush the final output to the tool column (the
        // no-onEvent path). A mid-stream error throws, like Java's poll loop.
        self.ensure_started();
        let mut request = serde_json::to_value(&inputs)
            .unwrap_or_else(|_| serde_json::Value::Object(serde_json::Map::new()));
        let outbound_message = transformer::prepare_outbound_message(&mut request)?;
        let to = if timeout > 0.0 {
            timeout as f32
        } else {
            A2A_DEFAULT_TIMEOUT
        };
        let agent_name = self.agent_name();
        let outbound_ids = outbound_message_correlation(&outbound_message);
        let mut timing = a2a_timing_log::client_span(&agent_name);
        timing.mark_with("invoke_start", &outbound_ids);
        let mut event_stream = client_stream::send_streaming(self.client.clone(), &request, to).await?;
        timing.mark_with("message_sent", &outbound_ids);
        a2a_json_trace_log::log_assembled_sa_to_da_outbound(
            Some(&agent_name),
            outbound_task_id(&outbound_message).as_deref(),
            outbound_context_id(&outbound_message).as_deref(),
            outbound_message_id(&outbound_message).as_deref(),
            &outbound_message,
        );

        let mut raw_events: Vec<serde_json::Value> = Vec::new();
        let mut task_id: Option<String> = None;
        let mut event_counter = 0usize;
        while let Some(item) = event_stream.next().await {
            let event = item?;
            let value = event_merger::client_event_to_map(&event);
            if let Some(t) = spec_mapper::extract_task_id_from_map(&value) {
                task_id = Some(t);
            }
            // Mid-stream progress/status delta — mirrors Java handleSdkEvent →
            // maybeLogSaReceivedDelta (skips input-required + terminal settle).
            let input_required = spec_mapper::is_input_required_client_event(&event);
            let terminal = spec_mapper::is_terminal_client_event(&event);
            if !input_required && !terminal {
                let transformed = transformer::from_a2a_response(&value);
                if let Some(delta) = transformed.as_object() {
                    a2a_json_trace_log::log_assembled_da_to_sa_delta(
                        Some(&agent_name),
                        task_id.as_deref(),
                        delta,
                    );
                }
            }
            event_counter += 1;
            if terminal {
                timing.mark_with(
                    "terminal_event",
                    &event_count_fields(task_id.as_deref(), event_counter),
                );
            }
            raw_events.push(value);
        }
        timing.complete_with(
            "invoke_complete",
            &event_count_fields(task_id.as_deref(), event_counter),
        );

        a2a_json_trace_log::log_merge_input(
            Some(&agent_name),
            task_id.as_deref(),
            &raw_events,
        );
        let merged = event_merger::merge_raw_events(&raw_events);
        let mut map = enrich_assembled_result(merged, task_id.as_deref(), self.base_url.as_deref());
        // Photo attachments (remote camera results): structured data parts
        // lifted into the invoke result + output hint for the caller planner.
        photo_attachment::apply_photo_attachments(&mut map, &raw_events);
        let merged_value = serde_json::Value::Object(
            map.iter().map(|(k, v)| (k.clone(), v.clone())).collect(),
        );
        let merged_task_id = merged_value
            .get("task_id")
            .and_then(serde_json::Value::as_str)
            .filter(|s| !s.trim().is_empty())
            .or(task_id.as_deref());
        a2a_json_trace_log::log_assembled_da_to_sa(
            Some(&agent_name),
            merged_task_id,
            &merged_value,
        );
        // Final output flush (mirrors Java `JniRemoteToolColumn.flushFinalOutput`
        // on the no-onEvent path).
        let host_tool_call_id = request
            .as_object()
            .and_then(|o| o.get(client_stream::HOST_TOOL_CALL_ID_KEY))
            .and_then(serde_json::Value::as_str);
        if let Some(hook) = FINAL_OUTPUT_FLUSH_HOOK.get() {
            hook(&merged_value, "", host_tool_call_id);
        }
        Ok(map)
    }

    async fn stream(
        &self,
        inputs: HashMap<String, serde_json::Value>,
        timeout: f64,
    ) -> Result<Vec<RemoteStreamFrame>, BaseError> {
        self.ensure_started();
        let mut request = serde_json::to_value(&inputs)
            .unwrap_or_else(|_| serde_json::Value::Object(serde_json::Map::new()));
        let outbound_message = transformer::prepare_outbound_message(&mut request)?;
        let to = if timeout > 0.0 {
            timeout as f32
        } else {
            A2A_DEFAULT_TIMEOUT
        };
        let agent_name = self.agent_name();
        let outbound_ids = outbound_message_correlation(&outbound_message);
        let mut timing = a2a_timing_log::client_span(&agent_name);
        timing.mark_with("invoke_start", &outbound_ids);
        let mut event_stream = client_stream::send_streaming(self.client.clone(), &request, to).await?;
        timing.mark_with("message_sent", &outbound_ids);
        a2a_json_trace_log::log_assembled_sa_to_da_outbound(
            Some(&agent_name),
            outbound_task_id(&outbound_message).as_deref(),
            outbound_context_id(&outbound_message).as_deref(),
            outbound_message_id(&outbound_message).as_deref(),
            &outbound_message,
        );

        let mut frames = Vec::new();
        let mut task_id: Option<String> = None;
        let mut event_counter = 0usize;
        while let Some(item) = event_stream.next().await {
            // Raw wire events (the caller merges + host-transforms). A
            // mid-stream error throws, like Java's poll loop.
            let event = item?;
            let value = event_merger::client_event_to_map(&event);
            if let Some(t) = spec_mapper::extract_task_id_from_map(&value) {
                task_id = Some(t);
            }
            let input_required = spec_mapper::is_input_required_client_event(&event);
            let terminal = spec_mapper::is_terminal_client_event(&event);
            if !input_required && !terminal {
                let transformed = transformer::from_a2a_response(&value);
                if let Some(delta) = transformed.as_object() {
                    a2a_json_trace_log::log_assembled_da_to_sa_delta(
                        Some(&agent_name),
                        task_id.as_deref(),
                        delta,
                    );
                }
            }
            event_counter += 1;
            if terminal {
                timing.mark_with(
                    "terminal_event",
                    &event_count_fields(task_id.as_deref(), event_counter),
                );
            }
            let payload = Some(value);
            frames.push(RemoteStreamFrame {
                payload,
                done: Some(false),
                error: None,
            });
        }
        timing.complete_with(
            "invoke_complete",
            &event_count_fields(task_id.as_deref(), event_counter),
        );
        // Mirrors Java `A2ARemoteClient.invokeStreaming` → logMergeInput +
        // logAssembledDaToSa after the caller merges; here raw frames carry the
        // events for the caller's merge (StreamingRemoteAgent), so log the merge
        // inputs + merged snapshot at collection end.
        let raw_values: Vec<serde_json::Value> = frames
            .iter()
            .filter_map(|f| f.payload.clone())
            .collect();
        a2a_json_trace_log::log_merge_input(Some(&agent_name), task_id.as_deref(), &raw_values);
        let merged = event_merger::merge_raw_events(&raw_values);
        // Java enriches the merged result before emitting the assembled
        // DA→SA trace.  Keep the streaming frames untouched for the caller,
        // but log the same final structure (task id + remote endpoint) that
        // the host receives after StreamingRemoteAgent's merge.
        let mut assembled =
            enrich_assembled_result(merged, task_id.as_deref(), self.base_url.as_deref());
        // Keep the assembled trace consistent with the invoke path (photo
        // attachments + output hint).
        photo_attachment::apply_photo_attachments(&mut assembled, &raw_values);
        let assembled = serde_json::Value::Object(assembled.into_iter().collect());
        let merged_task_id = assembled
            .get("task_id")
            .and_then(serde_json::Value::as_str)
            .filter(|s| !s.trim().is_empty())
            .or(task_id.as_deref());
        a2a_json_trace_log::log_assembled_da_to_sa(
            Some(&agent_name),
            merged_task_id,
            &assembled,
        );
        // Mark the final frame as done (empty stream -> single synthetic done).
        if let Some(last) = frames.last_mut() {
            last.done = Some(true);
        } else {
            frames.push(RemoteStreamFrame {
                payload: None,
                done: Some(true),
                error: None,
            });
        }
        Ok(frames)
    }

    async fn cancel_task(&self, task_id: &str) -> Result<bool, BaseError> {
        self.ensure_started();
        self.client
            .cancel_task(task_id, A2A_DEFAULT_TIMEOUT)
            .await
            .map(|_| true)
    }
}

/// Convert a merged event `Value` into an invoke result map. A non-object
/// merged value degrades to an empty map (Java `merge(List.of())` → `Map`).
#[cfg(feature = "duplex_agent")]
fn value_to_invoke_result(value: serde_json::Value) -> RemoteInvokeResult {
    match value {
        serde_json::Value::Object(obj) => obj.into_iter().collect(),
        _ => HashMap::new(),
    }
}

/// Apply the client-owned fields after A2A event merge. Java performs this
/// enrichment for both unary and streaming invocation before writing the
/// `SA-merged` trace; keeping it in one helper prevents the two Rust paths
/// from drifting again.
#[cfg(feature = "duplex_agent")]
fn enrich_assembled_result(
    merged: serde_json::Value,
    task_id: Option<&str>,
    remote_base_url: Option<&str>,
) -> RemoteInvokeResult {
    let mut result = value_to_invoke_result(merged);
    let missing_task_id = result
        .get("task_id")
        .and_then(serde_json::Value::as_str)
        .is_none_or(|value| value.trim().is_empty());
    if missing_task_id {
        if let Some(task_id) = task_id.filter(|value| !value.trim().is_empty()) {
            result.insert(
                "task_id".to_string(),
                serde_json::Value::String(task_id.to_string()),
            );
        }
    }
    result.insert(
        PendingRemoteDelegationKeys::REMOTE_BASE_URL.to_string(),
        remote_base_url
            .map(|value| serde_json::Value::String(value.to_string()))
            .unwrap_or(serde_json::Value::Null),
    );
    result
}

/// Provider SPI for [`A2aRemoteClient`] - mirrors Java
/// `A2ARemoteClientProvider` (`typeName="A2A"`). Registered under `"a2a"` (the
/// [`ProtocolEnum::A2a`] string) so `RemoteClientFactory::create` picks it up
/// for A2A-protocol configs when no Java provider is registered.
#[cfg(feature = "duplex_agent")]
pub struct A2aRemoteClientProvider;

#[cfg(feature = "duplex_agent")]
impl RemoteClientProvider for A2aRemoteClientProvider {
    fn type_name(&self) -> &'static str {
        "a2a"
    }

    fn create(&self, config: RemoteClientConfig) -> Result<Arc<dyn RemoteClient>, BaseError> {
        Ok(Arc::new(A2aRemoteClient::new(config)?))
    }
}
// ---------------------------------------------------------------------------
// RemoteAgent
// ---------------------------------------------------------------------------

/// A remote-agent descriptor + bound client.
///
/// Mirrors Java `RemoteAgent`: carries agentId / version / description / topic
/// / protocol, and a `client` built via `RemoteClientFactory.create` from the
/// descriptor. The descriptor is a pure value; the client is `Option` because
/// constructing it may fail or be deferred (mirrors Java's lazy build).
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct RemoteAgentDescriptor {
    #[serde(default)]
    pub agent_id: String,
    #[serde(default = "default_version")]
    pub version: String,
    #[serde(default)]
    pub description: String,
    #[serde(default)]
    pub topic: String,
    #[serde(default)]
    pub protocol: ProtocolEnum,
    /// Wire key is `type`, matching [`RemoteClientConfig::type_`] — this
    /// descriptor is deserialized from the same remote-agent config block and
    /// feeds it via [`RemoteAgentDescriptor::to_client_config`].
    #[serde(rename = "type", default)]
    pub type_: String,
    #[serde(default)]
    pub url: String,
    #[serde(default)]
    pub kwargs: HashMap<String, serde_json::Value>,
}

impl Default for RemoteAgentDescriptor {
    fn default() -> Self {
        Self {
            agent_id: String::new(),
            version: default_version(),
            description: String::new(),
            topic: String::new(),
            protocol: ProtocolEnum::default(),
            type_: String::new(),
            url: String::new(),
            kwargs: HashMap::new(),
        }
    }
}

impl RemoteAgentDescriptor {
    /// Build a `RemoteClientConfig` from this descriptor (for `RemoteClientFactory`).
    pub fn to_client_config(&self, name: &str) -> RemoteClientConfig {
        RemoteClientConfig {
            id: self.agent_id.clone(),
            version: self.version.clone(),
            name: name.to_string(),
            description: self.description.clone(),
            protocol: self.protocol,
            type_: self.type_.clone(),
            topic: self.topic.clone(),
            url: self.url.clone(),
            auth_headers: HashMap::new(),
            verify_ssl: default_verify_ssl(),
            ssl_cert: None,
            kwargs: self.kwargs.clone(),
        }
    }
}

/// A bound remote agent: descriptor + (optionally) a live client.
///
/// Mirrors Java `RemoteAgent`. The client is built lazily via
/// `RemoteClientFactory::create`. The client is optional; the host attaches
/// the live client via [`RemoteAgent::build_client`].
pub struct RemoteAgent {
    pub descriptor: RemoteAgentDescriptor,
    pub client: Option<Arc<dyn RemoteClient>>,
}

impl RemoteAgent {
    pub fn new(descriptor: RemoteAgentDescriptor) -> Self {
        Self {
            descriptor,
            client: None,
        }
    }

    /// Build a client from the descriptor and attach it.
    /// Idempotent: returns the existing client if already built.
    pub fn build_client(&mut self) -> Result<Arc<dyn RemoteClient>, BaseError> {
        if let Some(c) = &self.client {
            return Ok(c.clone());
        }
        let cfg = self.descriptor.to_client_config(&self.descriptor.agent_id);
        let c = RemoteClientFactory::create(cfg)?;
        self.client = Some(c.clone());
        Ok(c)
    }

    pub fn agent_id(&self) -> &str {
        &self.descriptor.agent_id
    }
    pub fn version(&self) -> &str {
        &self.descriptor.version
    }
    pub fn protocol(&self) -> ProtocolEnum {
        self.descriptor.protocol
    }
}

// ---------------------------------------------------------------------------
// Tag-based filtering for remote agents (mirrors ResourceMgr tag matching).
// ---------------------------------------------------------------------------

/// Decide whether a remote agent whose tags are `resource_tags` matches a
/// query for `query_tags` under `strategy`. Re-exported from base::tags_match.
pub fn remote_tags_match(
    resource_tags: &[String],
    query_tags: &[String],
    strategy: &TagMatchStrategy,
) -> bool {
    tags_match(resource_tags, query_tags, *strategy)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn protocol_roundtrip() {
        assert_eq!(ProtocolEnum::from_str("mq"), Some(ProtocolEnum::Mq));
        assert_eq!(ProtocolEnum::from_str("A2A"), Some(ProtocolEnum::A2a));
        assert_eq!(ProtocolEnum::from_str("nope"), None);
        assert_eq!(ProtocolEnum::default(), ProtocolEnum::Mq);
    }

    #[test]
    fn config_builder_roundtrip() {
        let cfg = RemoteClientConfig::builder()
            .id("agent-1")
            .version("v2")
            .name("name")
            .protocol(ProtocolEnum::A2a)
            .topic("t")
            .url("http://x")
            .build();
        assert_eq!(cfg.id, "agent-1");
        assert_eq!(cfg.version, "v2");
        assert_eq!(cfg.protocol, ProtocolEnum::A2a);
        assert_eq!(cfg.url, "http://x");
    }

    #[test]
    fn factory_create_without_provider_errors() {
        // MQ has no built-in provider (A2A does), so this hits the
        // "no provider registered" branch.
        let cfg = RemoteClientConfig::builder()
            .id("nope")
            .protocol(ProtocolEnum::Mq)
            .type_("__missing__")
            .build();
        let res = RemoteClientFactory::create(cfg);
        assert!(res.is_err());
    }

    struct DummyProvider;
    impl RemoteClientProvider for DummyProvider {
        fn type_name(&self) -> &'static str {
            "dummy"
        }
        fn create(&self, _config: RemoteClientConfig) -> Result<Arc<dyn RemoteClient>, BaseError> {
            Err(build_error(StatusCode::ResourceProviderInvalid, "dummy"))
        }
    }

    #[test]
    fn factory_register_and_has_provider() {
        RemoteClientFactory::register(Arc::new(DummyProvider));
        // Case-insensitive lookup (registered "dummy", queried "DUMMY").
        assert!(RemoteClientFactory::has_provider("dummy"));
        assert!(RemoteClientFactory::has_provider("DUMMY"));
    }

    #[test]
    #[cfg(feature = "duplex_agent")]
    fn factory_a2a_provider_registered_by_default() {
        // The A2A default provider is auto-registered under "a2a".
        assert!(RemoteClientFactory::has_provider("a2a"));
        assert!(RemoteClientFactory::has_provider("A2A"));
    }

    #[test]
    #[cfg(feature = "duplex_agent")]
    fn a2a_remote_client_requires_url() {
        let cfg = RemoteClientConfig::builder()
            .id("a2a-1")
            .protocol(ProtocolEnum::A2a)
            .build();
        let res = A2aRemoteClient::new(cfg);
        assert!(res.is_err());
    }

    #[test]
    #[cfg(feature = "duplex_agent")]
    fn a2a_remote_client_lifecycle() {
        let cfg = RemoteClientConfig::builder()
            .id("a2a-2")
            .protocol(ProtocolEnum::A2a)
            .url("http://127.0.0.1:8001/a2a/jsonrpc/")
            .build();
        let client = A2aRemoteClient::new(cfg).expect("valid url builds a client");
        assert_eq!(client.protocol(), ProtocolEnum::A2a);
        assert!(!client.is_started());
        assert!(client.is_stopped());
        // start/stop are async; drive them on a fresh runtime.
        let rt = tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()
            .expect("runtime builds");
        rt.block_on(async {
            client.start().await.expect("start ok");
            assert!(client.is_started());
            client.stop().await.expect("stop ok");
            assert!(!client.is_started());
        });
    }

    #[test]
    #[cfg(feature = "duplex_agent")]
    fn a2a_provider_create_returns_client() {
        let cfg = RemoteClientConfig::builder()
            .id("a2a-3")
            .protocol(ProtocolEnum::A2a)
            .url("http://127.0.0.1:8001/a2a/jsonrpc/")
            .build();
        let client = RemoteClientFactory::create(cfg).expect("A2A provider builds a client");
        assert_eq!(client.protocol(), ProtocolEnum::A2a);
        assert!(client.is_stopped());
    }

    #[test]
    #[cfg(feature = "duplex_agent")]
    fn assembled_result_has_java_client_fields() {
        let result = enrich_assembled_result(
            serde_json::json!({
                "status": "completed",
                "_meta": {"stage": "cancelled", "sessionId": "parent"}
            }),
            Some("task-1"),
            Some("http://127.0.0.1:8085"),
        );
        assert_eq!(result["task_id"], serde_json::json!("task-1"));
        assert_eq!(
            result[PendingRemoteDelegationKeys::REMOTE_BASE_URL],
            serde_json::json!("http://127.0.0.1:8085")
        );
        assert_eq!(result["_meta"]["stage"], serde_json::json!("cancelled"));
        assert_eq!(result["_meta"]["sessionId"], serde_json::json!("parent"));
    }

    /// Wire JSON must use `type`, not the rust `type_` ident — java
    /// `RemoteClientConfig.type` is the counterpart field, and `type_` would
    /// silently deserialize to the empty string (mq backend lost) because the
    /// field carries `#[serde(default)]`.
    #[test]
    fn remote_client_config_serde_uses_type_not_type_underscore() {
        let mut cfg = RemoteClientConfig::default();
        cfg.type_ = "pulsar".into();
        let v = serde_json::to_value(&cfg).unwrap();
        assert!(
            v.get("type").is_some(),
            "top-level key must be `type`, got {v}"
        );
        assert!(
            v.get("type_").is_none(),
            "must not emit rust field name type_"
        );
        assert_eq!(v["type"], "pulsar");
        let back: RemoteClientConfig = serde_json::from_value(v).unwrap();
        assert_eq!(back.type_, "pulsar");
    }

    /// Same contract as [`RemoteClientConfig`] — the descriptor is read from
    /// the same remote-agent config block and forwards `type_` into the client
    /// config, so a mismatched wire key would drop the mq backend there too.
    #[test]
    fn remote_agent_descriptor_serde_uses_type_not_type_underscore() {
        let mut d = RemoteAgentDescriptor::default();
        d.type_ = "pulsar".into();
        let v = serde_json::to_value(&d).unwrap();
        assert!(
            v.get("type").is_some(),
            "top-level key must be `type`, got {v}"
        );
        assert!(
            v.get("type_").is_none(),
            "must not emit rust field name type_"
        );
        let back: RemoteAgentDescriptor = serde_json::from_value(v).unwrap();
        assert_eq!(back.type_, "pulsar");
        assert_eq!(back.to_client_config("nm").type_, "pulsar");
    }

    #[test]
    fn descriptor_to_client_config_carries_fields() {
        let mut d = RemoteAgentDescriptor::default();
        d.agent_id = "a1".into();
        d.version = "v9".into();
        d.protocol = ProtocolEnum::A2a;
        d.topic = "topic".into();
        let cfg = d.to_client_config("nm");
        assert_eq!(cfg.id, "a1");
        assert_eq!(cfg.version, "v9");
        assert_eq!(cfg.name, "nm");
        assert_eq!(cfg.topic, "topic");
        assert_eq!(cfg.protocol, ProtocolEnum::A2a);
    }

    #[test]
    fn remote_tags_match_delegates_to_base() {
        let s = crate::common::TagMatchStrategy::All;
        assert!(remote_tags_match(&["t1".into()], &[], &s));
        assert!(remote_tags_match(
            &["t1".into(), "t2".into()],
            &["t1".into()],
            &s
        ));
        assert!(!remote_tags_match(
            &["t1".into()],
            &["t1".into(), "t2".into()],
            &s
        ));
    }
}
