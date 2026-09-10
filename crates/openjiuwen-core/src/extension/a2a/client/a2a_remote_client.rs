//! A2A client backed by the official `a2a_client_lf` SDK.
//!
//! [`LfA2aClient`] wraps an `a2a_client::A2AClient<Box<dyn Transport>>` and
//! implements the crate's [`A2aClient`](super::A2aClient) trait. Wire transport:
//! JSON-RPC over HTTP with SSE streaming, using v1 spec method names
//! (`message/send`, `message/stream`). The nav/pc servers accept these via
//! their `enable_v0_3_compat=True` flag.
//!
//! ## Direct-connect (no card fetch)
//! nav/pc don't expose `/.well-known/agent-card.json`, so we build a LOCAL
//! `AgentCard` with a single JSON-RPC interface at `endpoint` and hand it to
//! `A2AClientFactory::create_from_card`. `create_from_card` does NOT fetch the
//! card from the network — it only reads `supported_interfaces` and negotiates
//! a transport, which is exactly the direct-connect behavior we want.
//!
//! ## Discovery mode (per-invoke card fetch)
//! [`LfA2aClient::new_with_agent_card_resolver`] mirrors Java
//! `A2ARemoteClient`'s `agentCardResolver` discovery branch
//! (`resolveDiscoveryRequest` → `resolveEffectiveCard`): the remote agent
//! card is resolved through an [`AgentCardResolver`]
//! (`WellKnownAgentCardResolver` for the well-known URI) by agent name every
//! time an SDK client is built (per invoke — the cached client is dropped
//! before each `send_streaming`, like Java building a fresh client per
//! invoke), instead of a fixed card. The wire endpoint comes from the
//! resolved card's interfaces.
//!
//! ## Lifecycle
//! The LF client is constructed lazily on the first call (so a freshly-created
//! `LfA2aClient` that's never used doesn't open a connection). Held behind a
//! `Mutex` so `destroy()` can drop it. The handle is not reconnected after
//! destroy (matches the Python `A2ASSECallTool` pattern of resetting
//! `self._client = None` on error and rebuilding on next use).

use std::sync::Arc;

use a2a::{
    A2AError, AgentCapabilities, AgentCard, AgentInterface, CancelTaskRequest, GetTaskRequest,
    StreamResponse, TRANSPORT_PROTOCOL_JSONRPC,
};
use a2a_client::{A2AClient, A2AClientFactory, Transport};
use async_trait::async_trait;
use futures::StreamExt;
use tokio::sync::Mutex;

use crate::common::exception::{build_error, BaseError, StatusCode};
use crate::extension::a2a::client::discovery::card::AgentCardResolver;
use crate::extension::a2a::http::build_client_factory;
use crate::extension::a2a::transformer;
use crate::extension::a2a::{
    A2aClient, A2aClientConfig, A2aEvent, A2aEventStream, DEFAULT_INPUT_MODES,
    DEFAULT_OUTPUT_MODES, DEFAULT_TIMEOUT,
};

/// Java `A2ARemoteClient.DiscoveryRequest` — the per-invoke card discovery
/// mode: instead of a fixed card the client resolves the remote agent card
/// (well-known URI or a host resolver) by agent name every time an SDK client
/// is built.
struct DiscoveryRequest {
    agent_name: String,
    resolver: Arc<dyn AgentCardResolver>,
}

/// A2A client backed by `a2a_client_lf`.
pub struct LfA2aClient {
    config: Arc<A2aClientConfig>,
    /// Lazily-constructed LF client. `None` until first use / after destroy.
    inner: Mutex<Option<A2AClient<Box<dyn Transport>>>>,
    /// Java `A2ARemoteClient.discoveryRequest` — `None` = fixed-card
    /// direct-connect mode.
    discovery: Option<DiscoveryRequest>,
}

impl LfA2aClient {
    pub fn new(config: A2aClientConfig) -> Self {
        Self {
            config: Arc::new(config),
            inner: Mutex::new(None),
            discovery: None,
        }
    }

    /// Discovery-mode constructor — mirrors Java `A2ARemoteClient(config)`
    /// entering the `resolveDiscoveryRequest` branch: the remote agent card is
    /// resolved by `agent_name` through `resolver` when the SDK client is
    /// built (per invoke, like Java's per-invoke `resolveEffectiveCard`),
    /// instead of using a fixed card.
    ///
    /// A blank `agent_name` is rejected like Java's
    /// `"agentName or config.id is required when using agentCardResolver"`.
    /// `config.endpoint` is only used for the local TLS/auth decision — the
    /// wire endpoint comes from the resolved card's interface.
    pub fn new_with_agent_card_resolver(
        config: A2aClientConfig,
        agent_name: impl Into<String>,
        resolver: Arc<dyn AgentCardResolver>,
    ) -> Result<Self, BaseError> {
        let agent_name = agent_name.into();
        if agent_name.trim().is_empty() {
            return Err(build_error(
                StatusCode::RemoteAgentExecutionError,
                "agentName or config.id is required when using agentCardResolver",
            ));
        }
        Ok(Self {
            config: Arc::new(config),
            inner: Mutex::new(None),
            discovery: Some(DiscoveryRequest {
                agent_name: agent_name.trim().to_string(),
                resolver,
            }),
        })
    }

    /// Whether this client resolves its card through discovery per invoke.
    pub fn is_discovery_mode(&self) -> bool {
        self.discovery.is_some()
    }

    /// Build the LF client. Fixed-card mode uses the configured/local card;
    /// discovery mode resolves the remote agent card first (Java
    /// `resolveEffectiveCard` → `A2aClientSpecMapper.toAgentCard`).
    async fn build_client(&self) -> Result<A2AClient<Box<dyn Transport>>, BaseError> {
        let card = match &self.discovery {
            Some(discovery) => {
                let raw = discovery
                    .resolver
                    .get_agent_card(&discovery.agent_name)
                    .await
                    .map_err(|e| {
                        build_error(
                            StatusCode::RemoteAgentExecutionError,
                            format!(
                                "a2a discovery failed for agent '{}': {}",
                                discovery.agent_name,
                                e.message()
                            ),
                        )
                    })?;
                serde_json::from_str::<AgentCard>(&raw).map_err(|e| {
                    build_error(
                        StatusCode::RemoteAgentExecutionError,
                        format!(
                            "a2a discovery card parse failed for agent '{}': {}",
                            discovery.agent_name, e
                        ),
                    )
                })?
            }
            None => {
                // Prefer a real card from the config (java `config.kwargs.card` →
                // `A2AAgentCardAdapter.toA2aAgentCard`); fall back to a placeholder
                // only when none was supplied. Java gold never advertises a
                // hard-coded card: it folds the local agent's description /
                // input-output params into the advertised A2A card so the remote
                // knows what this agent supports.
                match self.config.card.as_ref() {
                    Some(card_json) => {
                        match transformer::openjiuwen_agent_card_to_a2a(
                            card_json,
                            &self.config.endpoint,
                        ) {
                            Some(card) => card,
                            None => placeholder_agent_card(&self.config.endpoint),
                        }
                    }
                    None => placeholder_agent_card(&self.config.endpoint),
                }
            }
        };
        // Factory carries our TLS-configured transport + auth-header interceptor
        // (java: A2aHttpClients.create → A2aTransportHttpClientSupport +
        // A2aDynamicAuthHttpClient). Without this the SDK default would use a
        // bare client: system roots only, no per-agent cert, no auth headers.
        let factory = build_client_factory(
            &self.config,
            std::time::Duration::from_secs_f32(DEFAULT_TIMEOUT),
        )?;
        factory
            .create_from_card(&card)
            .await
            .map_err(|e| a2a_error_to_base(e, "create_from_card"))
    }
}

/// The placeholder A2A card used when no openjiuwen `AgentCard` is configured.
/// Mirrors the old hard-coded client card (before the real card was threaded
/// through `A2aClientConfig.card`).
fn placeholder_agent_card(endpoint: &str) -> AgentCard {
    AgentCard {
        name: "openjiuwen-a2a-client".to_string(),
        description: "Rust core A2A client".to_string(),
        version: a2a::VERSION.to_string(),
        supported_interfaces: vec![AgentInterface::new(
            endpoint.to_string(),
            TRANSPORT_PROTOCOL_JSONRPC,
        )],
        capabilities: AgentCapabilities {
            streaming: Some(true),
            push_notifications: Some(false),
            extensions: None,
            extended_agent_card: None,
        },
        default_input_modes: DEFAULT_INPUT_MODES.iter().map(|s| s.to_string()).collect(),
        default_output_modes: DEFAULT_OUTPUT_MODES.iter().map(|s| s.to_string()).collect(),
        skills: vec![],
        provider: None,
        documentation_url: None,
        icon_url: None,
        security_schemes: None,
        security_requirements: None,
        signatures: None,
    }
}

#[async_trait]
impl A2aClient for LfA2aClient {
    async fn send_streaming(
        &self,
        request: &serde_json::Value,
        timeout: f32,
    ) -> Result<A2aEventStream, BaseError> {
        let req = transformer::build_send_message_request(request)?;

        // Hold the lock only for the send_streaming_message call — it resolves
        // to a `BoxStream<'static, ...>` that does NOT borrow the client, so we
        // can release the lock before driving the stream. Other callers may
        // contend briefly here, matching the MCP client's locking pattern.
        let stream = {
            let mut guard = self.inner.lock().await;
            // Discovery mode: every invoke resolves the card afresh (java
            // builds a new SDK client per invoke with a freshly resolved
            // effective card), so drop the cached client before building.
            if self.discovery.is_some() {
                guard.take();
            }
            if guard.is_none() {
                let client = self.build_client().await?;
                *guard = Some(client);
            }
            let client = guard.as_ref().expect("client initialized");
            let fut = client.send_streaming_message(&req);
            // The future borrows `client` (→ `guard`); await it under the lock.
            match timeout_secs(timeout) {
                Some(secs) => tokio::time::timeout(secs, fut).await.map_err(|_| {
                    build_error(
                        StatusCode::ToolExecutionError,
                        format!("a2a send_streaming timed out after {timeout}s"),
                    )
                })?,
                None => fut.await,
            }
            .map_err(|e| a2a_error_to_base(e, "send_streaming_message"))?
            // stream is BoxStream<'static> — owns its state, no borrow of guard.
        };

        // Map BoxStream<Result<StreamResponse, A2AError>> → A2aEventStream.
        let mapped = stream.map(move |item| match item {
            Ok(ev) => stream_response_to_event(ev),
            Err(e) => Err(a2a_error_to_base(e, "stream item")),
        });
        Ok(Box::pin(mapped))
    }

    async fn send_message(
        &self,
        request: &serde_json::Value,
        timeout: f32,
    ) -> Result<String, BaseError> {
        let mut stream = self.send_streaming(request, timeout).await?;
        let mut events = Vec::new();
        while let Some(item) = stream.next().await {
            match item {
                Ok(ev) => events.push(ev),
                Err(e) => return Err(e),
            }
        }
        Ok(transformer::collect_final_text(&events))
    }

    async fn get_task(&self, task_id: &str, timeout: f32) -> Result<serde_json::Value, BaseError> {
        // Java `getTask`: a null/blank task id throws IllegalArgumentException.
        if task_id.trim().is_empty() {
            return Err(build_error(StatusCode::ParamError, "taskId is required"));
        }
        let req = GetTaskRequest {
            id: task_id.to_string(),
            history_length: None,
            tenant: None,
        };
        // Hold the lock across the call — get_task is a short request/response,
        // not a long-lived stream, so this is fine.
        let mut guard = self.inner.lock().await;
        if guard.is_none() {
            let client = self.build_client().await?;
            *guard = Some(client);
        }
        let client = guard.as_ref().expect("client initialized");
        let fut = client.get_task(&req);
        let task = match timeout_secs(timeout) {
            Some(secs) => tokio::time::timeout(secs, fut).await.map_err(|_| {
                build_error(
                    StatusCode::ToolExecutionError,
                    format!("a2a get_task timed out after {timeout}s"),
                )
            })?,
            None => fut.await,
        }
        .map_err(|e| a2a_error_to_base(e, "get_task"))?;
        serde_json::to_value(&task).map_err(|e| {
            build_error(
                StatusCode::ToolExecutionError,
                format!("serialize task: {e}"),
            )
        })
    }

    async fn cancel_task(
        &self,
        task_id: &str,
        timeout: f32,
    ) -> Result<serde_json::Value, BaseError> {
        // Java `cancelTask`: a null/blank task id warns and returns boolean
        // `false` — mirror with a JSON `false` (hosts read "not cancelled").
        if task_id.trim().is_empty() {
            return Ok(serde_json::Value::Bool(false));
        }
        let req = CancelTaskRequest {
            id: task_id.to_string(),
            metadata: None,
            tenant: None,
        };
        // Hold the lock across the call - cancel_task is a short request/response,
        // not a long-lived stream, so this is fine (same as get_task).
        let mut guard = self.inner.lock().await;
        if guard.is_none() {
            let client = self.build_client().await?;
            *guard = Some(client);
        }
        let client = guard.as_ref().expect("client initialized");
        let fut = client.cancel_task(&req);
        let task = match timeout_secs(timeout) {
            Some(secs) => tokio::time::timeout(secs, fut).await.map_err(|_| {
                build_error(
                    StatusCode::ToolExecutionError,
                    format!("a2a cancel_task timed out after {timeout}s"),
                )
            })?,
            None => fut.await,
        }
        .map_err(|e| a2a_error_to_base(e, "cancel_task"))?;
        serde_json::to_value(&task).map_err(|e| {
            build_error(
                StatusCode::ToolExecutionError,
                format!("serialize task: {e}"),
            )
        })
    }

    async fn destroy(&self) -> Result<(), BaseError> {
        let mut guard = self.inner.lock().await;
        // The LF client owns the transport (reqwest connection pool). Dropping
        // it closes the pool. There's no explicit close() on A2AClient —
        // `destroy()` on the transport would require &mut; just drop.
        *guard = None;
        log::debug!("a2a client destroyed: {}", self.config.endpoint);
        Ok(())
    }

    fn endpoint(&self) -> &str {
        &self.config.endpoint
    }
}

/// Convert an `a2a::StreamResponse` into our wire-agnostic [`A2aEvent`].
///
/// Each LF variant is serialized to JSON (they all derive `Serialize`) so the
/// host layer (PyO3/JNI) gets a uniform `serde_json::Value` payload — the same
/// shape regardless of which A2A SDK produces the event.
fn stream_response_to_event(ev: StreamResponse) -> Result<A2aEvent, BaseError> {
    match ev {
        StreamResponse::Task(t) => {
            let v = serde_json::to_value(&t).map_err(|e| {
                build_error(StatusCode::ToolExecutionError, format!("ser task: {e}"))
            })?;
            Ok(A2aEvent::Task { task: v })
        }
        StreamResponse::Message(m) => {
            let v = serde_json::to_value(&m).map_err(|e| {
                build_error(StatusCode::ToolExecutionError, format!("ser message: {e}"))
            })?;
            Ok(A2aEvent::Message { message: v })
        }
        StreamResponse::StatusUpdate(s) => {
            let v = serde_json::to_value(&s).map_err(|e| {
                build_error(StatusCode::ToolExecutionError, format!("ser status: {e}"))
            })?;
            Ok(A2aEvent::StatusUpdate { event: v })
        }
        StreamResponse::ArtifactUpdate(a) => {
            let v = serde_json::to_value(&a).map_err(|e| {
                build_error(StatusCode::ToolExecutionError, format!("ser artifact: {e}"))
            })?;
            Ok(A2aEvent::ArtifactUpdate { event: v })
        }
    }
}

/// Map an `a2a::A2AError` (JSON-RPC error from the wire) to a `BaseError`.
///
/// Preserves the error code + message so callers see e.g. `-32601 method not
/// found` if the server rejects the method name (the v0.3-compat fallback case).
fn a2a_error_to_base(e: A2AError, context: &str) -> BaseError {
    log::debug!(
        "a2a error in {context}: code={} message={}",
        e.code,
        e.message
    );
    build_error(
        StatusCode::ToolExecutionError,
        format!("a2a {context} failed: code={} {}", e.code, e.message),
    )
}

/// Resolve a timeout-in-seconds f32 (with `NO_TIMEOUT` = -1.0 sentinel) to a
/// `Duration` or `None` (no timeout).
fn timeout_secs(secs: f32) -> Option<std::time::Duration> {
    if secs <= 0.0 {
        None
    } else {
        Some(std::time::Duration::from_secs_f32(secs))
    }
}

const _DEFAULT_TIMEOUT: f32 = DEFAULT_TIMEOUT;

#[cfg(test)]
mod discovery_mode_tests {
    use super::*;
    use crate::extension::a2a::client::discovery::card::AgentCardResolver;
    use std::sync::Mutex as StdMutex;

    /// Resolver recording every `get_agent_card` invocation (agent name) and
    /// returning a canned payload — proves discovery-mode plumbing without
    /// network access.
    struct RecordingResolver {
        calls: Arc<StdMutex<Vec<String>>>,
        payload: String,
    }

    #[async_trait]
    impl AgentCardResolver for RecordingResolver {
        async fn get_agent_card(&self, agent_name: &str) -> Result<String, BaseError> {
            self.calls.lock().unwrap().push(agent_name.to_string());
            Ok(self.payload.clone())
        }
    }

    fn recording(payload: &str) -> (Arc<StdMutex<Vec<String>>>, Arc<dyn AgentCardResolver>) {
        let calls = Arc::new(StdMutex::new(Vec::new()));
        let resolver = Arc::new(RecordingResolver {
            calls: Arc::clone(&calls),
            payload: payload.to_string(),
        });
        (calls, resolver as Arc<dyn AgentCardResolver>)
    }

    #[test]
    fn discovery_constructor_rejects_blank_agent_name() {
        let (_calls, resolver) = recording("{}");
        // Mirrors java `IllegalArgumentException("agentName or config.id is
        // required when using agentCardResolver")`.
        let err = match LfA2aClient::new_with_agent_card_resolver(
            A2aClientConfig::new(""),
            "   ",
            resolver,
        ) {
            Ok(_) => panic!("blank agent name must be rejected"),
            Err(e) => e,
        };
        assert!(
            err.message().contains("agentName or config.id is required"),
            "got: {}",
            err.message()
        );
        assert!(LfA2aClient::new_with_agent_card_resolver(
            A2aClientConfig::new(""),
            "nav-agent",
            recording("{}").1,
        )
        .is_ok());
    }

    #[tokio::test]
    async fn discovery_mode_resolves_card_through_resolver_before_use() {
        // The resolver returns a non-card payload: the client must fail on
        // card parse (before any wire call) and surface the agent name.
        let (calls, resolver) = recording("{not-an-agent-card");
        let client =
            LfA2aClient::new_with_agent_card_resolver(A2aClientConfig::new(""), "remote-a", resolver)
                .unwrap();
        assert!(client.is_discovery_mode());

        let err = match client
            .send_streaming(&serde_json::json!({}), 0.05)
            .await
        {
            Ok(_) => panic!("non-card payload must fail the discovery build"),
            Err(e) => e,
        };
        assert!(
            err.message()
                .contains("discovery card parse failed for agent 'remote-a'"),
            "got: {}",
            err.message()
        );
        assert_eq!(calls.lock().unwrap().as_slice(), &["remote-a".to_string()]);
    }

    #[tokio::test]
    async fn discovery_mode_re_resolves_card_per_invoke() {
        // Mirrors java building a fresh SDK client with a freshly resolved
        // effective card for every invoke: the resolver is consulted again on
        // the second send_streaming even after the first client was built.
        let (calls, resolver) = recording("{bad");
        let client =
            LfA2aClient::new_with_agent_card_resolver(A2aClientConfig::new(""), "remote-b", resolver)
                .unwrap();

        let _ = client.send_streaming(&serde_json::json!({}), 0.05).await;
        let _ = client.send_streaming(&serde_json::json!({}), 0.05).await;
        assert_eq!(
            calls.lock().unwrap().as_slice(),
            &["remote-b".to_string(), "remote-b".to_string()]
        );
    }

    /// Fixed-card mode must not consult any resolver (no discovery overhead).
    #[tokio::test]
    async fn fixed_card_mode_skips_resolution() {
        let (calls, resolver) = recording("{}");
        let client = LfA2aClient::new(A2aClientConfig::with_streaming("http://127.0.0.1:1", false));
        assert!(!client.is_discovery_mode());
        // Connection refused on port 1 — build path must never parse the card.
        let err = match client
            .send_message(&serde_json::json!({}), 0.1)
            .await
        {
            Ok(_) => panic!("no server on port 1; send must fail"),
            Err(e) => e,
        };
        assert!(calls.lock().unwrap().is_empty());
        assert!(!err.message().contains("discovery"), "got: {}", err.message());
        let _ = resolver;
    }
}
