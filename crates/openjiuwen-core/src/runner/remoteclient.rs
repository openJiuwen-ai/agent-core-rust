//! Remote-client subsystem - `RemoteClient` trait + `RemoteClientConfig` +
//! `ProtocolEnum` + `RemoteClientProvider` + `RemoteClientFactory` +
//! `A2aCapableRemoteAgent` + `RemoteAgent`.
//!
//! Mirrors Java `com.openjiuwen.core.runner.remoteclient.*`. These are the
//! pure-foundation pieces: protocols, configs, the provider/factory registry,
//! and the `RemoteAgent`/`A2aCapableRemoteAgent` value objects. The actual
//! `run_agent` dispatch that drives a `RemoteAgent` against a live `RemoteClient`
//! is step-2 (C-tier) work (it couples to `BaseAgent` ↔ `AgentSessionApi`).

use std::collections::HashMap;
use std::sync::{Arc, Mutex, OnceLock};

use futures::{SinkExt, StreamExt};
use serde::{Deserialize, Serialize};

use crate::common::exception::{build_error, build_error_with_kv, BaseError, StatusCode};
use crate::extension::a2a::client::LfA2aClient;
use crate::extension::a2a::{A2aClient, A2aClientConfig, DEFAULT_TIMEOUT as A2A_DEFAULT_TIMEOUT};
use crate::runner::base::{tags_match, TagMatchStrategy};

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
/// `async fn` (the Java reactive variants become the async counterparts);
/// concrete providers (`MqRemoteClient`, `A2aRemoteClient`) land in step 2
/// together with the live dispatch path.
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
/// ServiceLoader; the JNI host wires providers at startup.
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
// ---------------------------------------------------------------------------

/// A [`RemoteClient`] backed by the A2A protocol, delegating to an internal
/// [`LfA2aClient`] (JSON-RPC over HTTP with SSE streaming).
///
/// Mirrors Java `A2ARemoteClient implements RemoteClient`: `start`/`stop` flip
/// a started flag; `invoke` sends a non-streaming `message/send` and returns
/// the final text under `"result"`; `stream` sends a streaming
/// `message/stream` and collects the A2A events into frames. The Java
/// extension's richer `JiuwenA2aRemoteClient` (with `invokeStreaming` /
/// `cancelTask`) stays in Java and registers its own provider over the JNI
/// boundary (step 3); this Rust default is the fallback when no Java provider
/// is registered.
pub struct A2aRemoteClient {
    config: RemoteClientConfig,
    client: LfA2aClient,
    started: Mutex<bool>,
}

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
            client: LfA2aClient::new(a2a_cfg),
            started: Mutex::new(false),
        })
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
}

#[async_trait::async_trait]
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
        self.ensure_started();
        let request = serde_json::to_value(&inputs)
            .unwrap_or_else(|_| serde_json::Value::Object(serde_json::Map::new()));
        let to = if timeout > 0.0 {
            timeout as f32
        } else {
            A2A_DEFAULT_TIMEOUT
        };
        let text = self.client.send_message(&request, to).await?;
        let mut result = HashMap::new();
        result.insert("result".to_string(), serde_json::Value::String(text));
        Ok(result)
    }

    async fn stream(
        &self,
        inputs: HashMap<String, serde_json::Value>,
        timeout: f64,
    ) -> Result<Vec<RemoteStreamFrame>, BaseError> {
        self.ensure_started();
        let request = serde_json::to_value(&inputs)
            .unwrap_or_else(|_| serde_json::Value::Object(serde_json::Map::new()));
        let to = if timeout > 0.0 {
            timeout as f32
        } else {
            A2A_DEFAULT_TIMEOUT
        };
        let mut event_stream = self.client.send_streaming(&request, to).await?;
        let mut frames = Vec::new();
        while let Some(item) = event_stream.next().await {
            match item {
                Ok(event) => {
                    let payload = serde_json::to_value(&event).ok();
                    frames.push(RemoteStreamFrame {
                        payload,
                        done: Some(false),
                        error: None,
                    });
                }
                Err(err) => {
                    frames.push(RemoteStreamFrame {
                        payload: None,
                        done: Some(true),
                        error: Some(err.to_string()),
                    });
                    return Ok(frames);
                }
            }
        }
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
}

/// Provider SPI for [`A2aRemoteClient`] - mirrors Java
/// `A2ARemoteClientProvider` (`typeName="A2A"`). Registered under `"a2a"` (the
/// [`ProtocolEnum::A2a`] string) so `RemoteClientFactory::create` picks it up
/// for A2A-protocol configs when no Java provider is registered.
pub struct A2aRemoteClientProvider;

impl RemoteClientProvider for A2aRemoteClientProvider {
    fn type_name(&self) -> &'static str {
        "a2a"
    }

    fn create(&self, config: RemoteClientConfig) -> Result<Arc<dyn RemoteClient>, BaseError> {
        Ok(Arc::new(A2aRemoteClient::new(config)?))
    }
}

// ---------------------------------------------------------------------------
// A2aCapableRemoteAgent
// ---------------------------------------------------------------------------

/// Capability trait for agents that can be driven over A2A.
///
/// Mirrors Java `A2aCapableRemoteAgent`: getAgentId / isStreamingEnabled /
/// invoke / invokeStreaming(inputs, Consumer) / cancelRemoteTask / stop.
///
/// The streaming variant uses a channel sender as the `Consumer` analogue.
/// Implementations land in step 2 with the live dispatch path.
#[async_trait::async_trait]
pub trait A2aCapableRemoteAgent: Send + Sync {
    fn agent_id(&self) -> &str;

    fn is_streaming_enabled(&self) -> bool;

    async fn invoke(
        &self,
        inputs: HashMap<String, serde_json::Value>,
    ) -> Result<RemoteInvokeResult, BaseError>;

    /// Stream frames to `sink` until done/error. Returns the final result map.
    async fn invoke_streaming(
        &self,
        inputs: HashMap<String, serde_json::Value>,
        sink: futures::channel::mpsc::Sender<RemoteStreamFrame>,
    ) -> Result<RemoteInvokeResult, BaseError>;

    /// Cancel a remote task by id. Mirrors Java
    /// `A2aCapableRemoteAgent.cancelRemoteTask(String taskId)`.
    async fn cancel_remote_task(&self, task_id: &str) -> Result<(), BaseError>;
    async fn stop(&self) -> Result<(), BaseError>;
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
/// `RemoteClientFactory::create`. In the pure-foundation slice the client is
/// optional; step-2 dispatch attaches the live client.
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

// ---------------------------------------------------------------------------
// StreamingRemoteAgent
// ---------------------------------------------------------------------------

/// A streaming A2A remote-agent facade.
///
/// Mirrors Java `com.openjiuwen.core.runner.drunner.remoteclient.StreamingRemoteAgent`:
/// holds a [`RemoteClient`], drives `invoke` / `invokeStreaming` /
/// `cancelRemoteTask` / `stop` against it, and translates timeouts /
/// cancellations into [`BaseError`] (mirrors Java `translateRuntime` /
/// `timeoutError` / `cancelledError`).
///
/// The concrete `RemoteClient` is supplied by the host: the JNI bridge wraps
/// the Java `A2ARemoteClient` (which owns the `agentCardResolver`-based
/// dynamic url discovery + the `JniA2aClient` native path) as a
/// `RemoteClient` impl and passes it in, so this struct is agnostic of how
/// the endpoint url is discovered. The `streaming_enabled` flag mirrors
/// Java's `kwargs["streaming"]` resolution.
pub struct StreamingRemoteAgent {
    agent_id: String,
    streaming_enabled: bool,
    client: Arc<dyn RemoteClient>,
}

impl StreamingRemoteAgent {
    /// Build a streaming remote agent over an existing `RemoteClient`.
    pub fn new(agent_id: String, streaming_enabled: bool, client: Arc<dyn RemoteClient>) -> Self {
        Self {
            agent_id,
            streaming_enabled,
            client,
        }
    }

    /// The underlying client (for hosts that need to drive lifecycle directly).
    pub fn client(&self) -> &Arc<dyn RemoteClient> {
        &self.client
    }
}

#[async_trait::async_trait]
impl A2aCapableRemoteAgent for StreamingRemoteAgent {
    fn agent_id(&self) -> &str {
        &self.agent_id
    }

    fn is_streaming_enabled(&self) -> bool {
        self.streaming_enabled
    }

    async fn invoke(
        &self,
        inputs: HashMap<String, serde_json::Value>,
    ) -> Result<RemoteInvokeResult, BaseError> {
        self.client
            .start()
            .await
            .map_err(|e| translate_remote_runtime(&self.agent_id, e, None))?;
        self.client
            .invoke(inputs, 0.0)
            .await
            .map_err(|e| translate_remote_runtime(&self.agent_id, e, None))
    }

    async fn invoke_streaming(
        &self,
        inputs: HashMap<String, serde_json::Value>,
        mut sink: futures::channel::mpsc::Sender<RemoteStreamFrame>,
    ) -> Result<RemoteInvokeResult, BaseError> {
        self.client
            .start()
            .await
            .map_err(|e| translate_remote_runtime(&self.agent_id, e, None))?;
        let frames = self
            .client
            .stream(inputs, 0.0)
            .await
            .map_err(|e| translate_remote_runtime(&self.agent_id, e, None))?;

        // Push each frame to the sink (the JNI bridge forwards it to the Java
        // `Consumer<Map<String,Object>>` analogue). Track the last non-empty
        // payload as the final result, mirroring Java's `invokeStreaming` which
        // returns the merged final result map.
        let mut final_result: RemoteInvokeResult = HashMap::new();
        for frame in frames {
            if let Some(payload) = &frame.payload {
                if let Some(obj) = payload.as_object() {
                    if !obj.is_empty() {
                        final_result = obj.iter().map(|(k, v)| (k.clone(), v.clone())).collect();
                    }
                } else if !payload.is_null() {
                    // Non-object payload: wrap as {"output": payload}.
                    final_result.clear();
                    final_result.insert("output".to_string(), payload.clone());
                }
            }
            if sink.send(frame).await.is_err() {
                // Receiver dropped (e.g. Java consumer short-circuited): stop pushing.
                break;
            }
        }
        Ok(final_result)
    }

    async fn cancel_remote_task(&self, task_id: &str) -> Result<(), BaseError> {
        self.client
            .start()
            .await
            .map_err(|e| translate_remote_runtime(&self.agent_id, e, None))?;
        self.client
            .cancel_task(task_id)
            .await
            .map_err(|e| translate_remote_runtime(&self.agent_id, e, None))?;
        Ok(())
    }

    async fn stop(&self) -> Result<(), BaseError> {
        self.client.stop().await
    }
}

/// Translate a `RemoteClient` runtime error into a `BaseError` mirroring Java's
/// `StreamingRemoteAgent.translateRuntime`: attach the `agent_id` param so the
/// error context survives across the boundary.
///
/// The incoming `BaseError` already carries its `StatusCode` (timeout /
/// cancellation / generic remote-agent error) set by the client impl; this
/// helper preserves that status and only attaches the `agent_id` param,
/// mirroring Java's `Map.of("agent_id", agentId, ...)`.
fn translate_remote_runtime(agent_id: &str, error: BaseError, _timeout: Option<f64>) -> BaseError {
    let status = error.status();
    let message = error.message().to_string();
    build_error_with_kv(
        status,
        message,
        &[("agent_id", serde_json::Value::String(agent_id.to_string()))],
    )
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
    fn factory_a2a_provider_registered_by_default() {
        // The A2A default provider is auto-registered under "a2a".
        assert!(RemoteClientFactory::has_provider("a2a"));
        assert!(RemoteClientFactory::has_provider("A2A"));
    }

    #[test]
    fn a2a_remote_client_requires_url() {
        let cfg = RemoteClientConfig::builder()
            .id("a2a-1")
            .protocol(ProtocolEnum::A2a)
            .build();
        let res = A2aRemoteClient::new(cfg);
        assert!(res.is_err());
    }

    #[test]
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
        let s = crate::runner::base::TagMatchStrategy::All;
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

    // ----- StreamingRemoteAgent tests (mock-backed) -----

    use std::sync::atomic::{AtomicBool, AtomicU8, Ordering};

    /// A mock `RemoteClient` that records lifecycle + returns canned frames.
    struct MockRemoteClient {
        started: AtomicBool,
        stopped: AtomicBool,
        cancel_calls: AtomicU8,
        frames: Vec<RemoteStreamFrame>,
        invoke_result: RemoteInvokeResult,
    }

    impl MockRemoteClient {
        fn new(frames: Vec<RemoteStreamFrame>, invoke_result: RemoteInvokeResult) -> Self {
            Self {
                started: AtomicBool::new(false),
                stopped: AtomicBool::new(false),
                cancel_calls: AtomicU8::new(0),
                frames,
                invoke_result,
            }
        }
    }

    #[async_trait::async_trait]
    impl RemoteClient for MockRemoteClient {
        fn protocol(&self) -> ProtocolEnum {
            ProtocolEnum::A2a
        }
        async fn start(&self) -> Result<(), BaseError> {
            self.started.store(true, Ordering::SeqCst);
            Ok(())
        }
        async fn stop(&self) -> Result<(), BaseError> {
            self.stopped.store(true, Ordering::SeqCst);
            Ok(())
        }
        fn is_started(&self) -> bool {
            self.started.load(Ordering::SeqCst)
        }
        fn is_stopped(&self) -> bool {
            self.stopped.load(Ordering::SeqCst)
        }
        async fn invoke(
            &self,
            _inputs: HashMap<String, serde_json::Value>,
            _timeout: f64,
        ) -> Result<RemoteInvokeResult, BaseError> {
            Ok(self.invoke_result.clone())
        }
        async fn stream(
            &self,
            _inputs: HashMap<String, serde_json::Value>,
            _timeout: f64,
        ) -> Result<Vec<RemoteStreamFrame>, BaseError> {
            Ok(self.frames.clone())
        }
        async fn cancel_task(&self, _task_id: &str) -> Result<bool, BaseError> {
            self.cancel_calls.fetch_add(1, Ordering::SeqCst);
            Ok(true)
        }
    }

    #[tokio::test]
    async fn streaming_remote_agent_invoke_starts_client_and_returns_result() {
        let mut expected = HashMap::new();
        expected.insert("output".to_string(), serde_json::json!("hello"));
        let client = Arc::new(MockRemoteClient::new(vec![], expected.clone()));
        let agent = StreamingRemoteAgent::new("a1".to_string(), true, client.clone());
        let res = agent.invoke(HashMap::new()).await.unwrap();
        assert_eq!(res.get("output").and_then(|v| v.as_str()), Some("hello"));
        assert!(client.started.load(Ordering::SeqCst));
    }

    #[tokio::test]
    async fn streaming_remote_agent_invoke_streaming_pushes_frames_and_merges_final() {
        let frame1 = RemoteStreamFrame {
            payload: Some(serde_json::json!({"output": "chunk1"})),
            done: Some(false),
            error: None,
        };
        let frame2 = RemoteStreamFrame {
            payload: Some(serde_json::json!({"output": "final", "result_type": "answer"})),
            done: Some(true),
            error: None,
        };
        let client = Arc::new(MockRemoteClient::new(vec![frame1, frame2], HashMap::new()));
        let agent = StreamingRemoteAgent::new("a2".to_string(), true, client.clone());
        let (tx, mut rx) = futures::channel::mpsc::channel::<RemoteStreamFrame>(8);
        let result = agent.invoke_streaming(HashMap::new(), tx).await.unwrap();
        // The last non-empty object payload wins.
        assert_eq!(result.get("output").and_then(|v| v.as_str()), Some("final"));
        assert_eq!(
            result.get("result_type").and_then(|v| v.as_str()),
            Some("answer")
        );
        // Both frames pushed to the sink.
        let mut received = Vec::new();
        while let Ok(Some(f)) = rx.try_next() {
            received.push(f);
        }
        assert_eq!(received.len(), 2);
        assert_eq!(received[1].done, Some(true));
    }

    #[tokio::test]
    async fn streaming_remote_agent_cancel_delegates_to_client() {
        let client = Arc::new(MockRemoteClient::new(vec![], HashMap::new()));
        let agent = StreamingRemoteAgent::new("a3".to_string(), true, client.clone());
        agent.cancel_remote_task("task-99").await.unwrap();
        assert_eq!(client.cancel_calls.load(Ordering::SeqCst), 1);
    }

    #[tokio::test]
    async fn streaming_remote_agent_stop_stops_client() {
        let client = Arc::new(MockRemoteClient::new(vec![], HashMap::new()));
        let agent = StreamingRemoteAgent::new("a4".to_string(), true, client.clone());
        agent.stop().await.unwrap();
        assert!(client.stopped.load(Ordering::SeqCst));
    }

    #[tokio::test]
    async fn streaming_remote_agent_invoke_error_wraps_with_agent_id() {
        struct ErrorClient;
        #[async_trait::async_trait]
        impl RemoteClient for ErrorClient {
            fn protocol(&self) -> ProtocolEnum {
                ProtocolEnum::A2a
            }
            async fn start(&self) -> Result<(), BaseError> {
                Ok(())
            }
            async fn stop(&self) -> Result<(), BaseError> {
                Ok(())
            }
            fn is_started(&self) -> bool {
                true
            }
            fn is_stopped(&self) -> bool {
                false
            }
            async fn invoke(
                &self,
                _inputs: HashMap<String, serde_json::Value>,
                _timeout: f64,
            ) -> Result<RemoteInvokeResult, BaseError> {
                Err(build_error(
                    StatusCode::RemoteAgentExecutionTimeout,
                    "timed out",
                ))
            }
            async fn stream(
                &self,
                _inputs: HashMap<String, serde_json::Value>,
                _timeout: f64,
            ) -> Result<Vec<RemoteStreamFrame>, BaseError> {
                Ok(vec![])
            }
        }
        let agent = StreamingRemoteAgent::new("err-agent".to_string(), true, Arc::new(ErrorClient));
        let err = agent.invoke(HashMap::new()).await.unwrap_err();
        // Status preserved (timeout) + agent_id attached (params live in to_map).
        assert_eq!(err.status(), StatusCode::RemoteAgentExecutionTimeout);
        let map = err.to_map();
        let serialized = serde_json::to_string(&map).unwrap_or_default();
        assert!(
            serialized.contains("err-agent"),
            "agent_id missing: {serialized}"
        );
        // params carries agent_id explicitly.
        assert_eq!(
            err.params().get("agent_id").and_then(|v| v.as_str()),
            Some("err-agent")
        );
    }
}
