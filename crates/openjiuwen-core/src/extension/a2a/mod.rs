//! A2A (Agent2Agent) protocol client + server — Rust implementation.
//!
//! Mirrors Python `openjiuwen.extensions.a2a` and the Java
//! `com.openjiuwen.extensions.a2a` package, but sinks the protocol layer into
//! Rust on top of the official a2aproject LF SDK:
//! - [`a2a_client_lf`] (wire client: JSON-RPC over HTTP, SSE streaming)
//! - [`a2a_server_lf`] (wire server: axum JSON-RPC + REST + agent-card routes)
//!
//! Wire compatibility: the LF SDK uses A2A v1 spec method names
//! (`message/send`, `message/stream`, `tasks/get`, `tasks/cancel`). The
//! nav/pc A2A servers (Python `openjiuwen.A2AServer`) set
//! `enable_v0_3_compat=True`, so they accept BOTH the v1 spec names AND the
//! legacy Google names (`SendMessage` / `SendStreamingMessage`) the Python +
//! Java SDKs currently send. So a Rust LF client interops with nav/pc as-is.
//!
//! ## Modules
//! - [`client`]: [`LfA2aClient`] wraps `a2a_client_lf::A2AClient` — sends a
//!   streaming message and surfaces events as [`A2aEvent`].
//! - [`transformer`]: dict ↔ A2A message conversion, aligned with Python
//!   `A2ATransformer` (`to_a2a_request`, `collect_final_text` with the
//!   `*_chunk` artifact-id filtering convention nav/pc rely on).
//! - [`server`]: axum-backed A2A server (for future agents that expose
//!   themselves as A2A endpoints, like jiuwen_nav/pc).
//! - [`stream_mapper`]: pure controller/react chunk → [`server::StreamResponse`]
//!   mapping used by host A2A executors (JNI `RustA2aExecutor`).
//!
//! ## Host bindings (same pattern as `foundation::tool::mcp`)
//! - PyO3: `openjiuwen-py/src/a2a.rs` (`PyA2aClient` pyclass).
//! - JNI: `openjiuwen-jni/src/jni_a2a.rs` (`JniA2aClient` Java wrapper + handle registry).
//!
//! JSON is the boundary format at both edges (config JSON in, event/result
//! JSON out), matching the MCP bridge.

pub mod agent_registry;
pub mod client;
pub mod client_stream;
pub mod discovery;
pub mod dispatch;
pub mod executor;
pub mod host_event;
pub mod http;
pub mod server;
pub mod stream_mapper;
pub mod task_store;
pub mod transformer;

use std::pin::Pin;
use std::sync::Arc;

use async_trait::async_trait;
use futures::Stream;
use serde::{Deserialize, Serialize};

use crate::common::exception::BaseError;

/// A boxed, sendable async stream of A2A events. `Pin<Box<...>>` because the
/// underlying LF SDK returns `BoxStream` (`Pin<Box<dyn Stream + Send>>`); we
/// preserve that shape so the host can drive it with `StreamExt::next`.
pub type A2aEventStream = Pin<Box<dyn Stream<Item = Result<A2aEvent, BaseError>> + Send>>;

/// Default call timeout in seconds (mirrors Python `A2ASSECallTool` 180s default).
pub const DEFAULT_TIMEOUT: f32 = 180.0;
/// No-timeout sentinel (mirrors Python `NO_TIMEOUT` / MCP `NO_TIMEOUT`).
pub const NO_TIMEOUT: f32 = -1.0;

/// Default agent-card input modes. Mirrors Java
/// `com.openjiuwen.extensions.a2a.common.A2aConstants.DEFAULT_INPUT_MODES`
/// (`text/plain` + `application/json`) — not bare `"text"`. The SDK uses these
/// verbatim as the AgentCard's claimed media types.
pub const DEFAULT_INPUT_MODES: [&str; 2] = ["text/plain", "application/json"];
/// Default agent-card output modes (see [`DEFAULT_INPUT_MODES`]).
pub const DEFAULT_OUTPUT_MODES: [&str; 2] = ["text/plain", "application/json"];

/// A2A client configuration — passed across the PyO3/JNI boundary as JSON.
///
/// ```json
/// {
///   "endpoint": "https://127.0.0.1:8001/a2a/jsonrpc/",
///   "streaming": true,
///   "verify_ssl": true,
///   "ssl_cert": "/opt/certs/ca.pem",
///   "auth_headers": { "Authorization": "Bearer …" }
/// }
/// ```
///
/// `endpoint` is the JSON-RPC URL of the remote agent. `streaming` defaults to
/// true (SSE); when false, `send_streaming` still works — the LF SDK yields a
/// single synthetic event for non-streaming `message/send`.
///
/// The TLS / auth fields mirror Java `RemoteClientConfig` (`verifySsl` /
/// `sslCert` / `authHeaders`), which the Java A2A client threads through
/// `A2aTransportHttpClientSupport.buildClientBuilder` (TLS, via
/// `SslUtils.configureHttpClientSsl`) and `A2aDynamicAuthHttpClient` (headers,
/// re-read per request). Applied here by [`http::build_http_client`] and
/// [`http::AuthHeaderInterceptor`].
#[derive(Debug, Clone, Deserialize)]
pub struct A2aClientConfig {
    pub endpoint: String,
    #[serde(default = "default_streaming")]
    pub streaming: bool,
    /// Verify the remote certificate chain. Mirrors Java `RemoteClientConfig.verifySsl`
    /// (default `true`); `false` selects the trust-all path for explicit opt-out.
    #[serde(default = "default_verify_ssl")]
    pub verify_ssl: bool,
    /// Filesystem path to a PEM CA bundle. Mirrors Java `RemoteClientConfig.sslCert`
    /// — a *path*, not the certificate body; it is resolved and sandbox-checked
    /// against `SAFE_CERT_DIR` by [`crate::common::security::validate_cert_path`].
    #[serde(default)]
    pub ssl_cert: Option<String>,
    /// Headers injected on every outbound request. Mirrors Java
    /// `RemoteClientConfig.authHeaders`; re-read per request so a rotating token
    /// takes effect without rebuilding the client.
    #[serde(default)]
    pub auth_headers: std::collections::HashMap<String, String>,
    /// The local openjiuwen `AgentCard` JSON (from `config.kwargs.card`), used to
    /// build the A2A client card instead of a hard-coded placeholder. Mirrors Java
    /// `A2ARemoteClient.kwargs["card"]` → `A2AAgentCardAdapter.toA2aAgentCard`.
    /// `None` ≤ no card (server-side agent, or caller supplies none) — the client
    /// falls back to a placeholder card.
    #[serde(default)]
    pub card: Option<serde_json::Value>,
}

fn default_streaming() -> bool {
    true
}

fn default_verify_ssl() -> bool {
    true
}

impl A2aClientConfig {
    /// Config for `endpoint` with every other field at its documented default
    /// (streaming on, TLS verified, no extra CA, no auth headers).
    pub fn new(endpoint: impl Into<String>) -> Self {
        Self {
            endpoint: endpoint.into(),
            streaming: default_streaming(),
            verify_ssl: default_verify_ssl(),
            ssl_cert: None,
            auth_headers: std::collections::HashMap::new(),
            card: None,
        }
    }

    /// Same as [`Self::new`] with an explicit `streaming` flag.
    pub fn with_streaming(endpoint: impl Into<String>, streaming: bool) -> Self {
        Self {
            streaming,
            ..Self::new(endpoint)
        }
    }
}

/// A single streamed A2A event — mirrors the Python `StreamResponse` oneof
/// (`task | message | status_update | artifact_update`).
///
/// Serialized as a tagged enum (`{"kind": "ArtifactUpdate", "event": {...}}`)
/// so the PyO3/JNI layer can hand the host language a uniform shape. The
/// `event`/`task`/`message` payloads are the raw LF SDK JSON (serde_json::Value),
/// preserving whatever the server sent.
#[derive(Debug, Clone, Serialize)]
#[serde(tag = "kind")]
pub enum A2aEvent {
    /// A full Task snapshot (submitted/working/completed/...).
    Task { task: serde_json::Value },
    /// A standalone message (non-task response).
    Message { message: serde_json::Value },
    /// A status-only update (no artifact).
    StatusUpdate { event: serde_json::Value },
    /// An artifact update — carries `artifact.artifact_id` and `artifact.parts`.
    /// Intermediate token chunks use an id ending in `_chunk`; the final answer
    /// uses `_result` / `error` (the nav/pc convention — see [`transformer`]).
    ArtifactUpdate { event: serde_json::Value },
}

/// A2A client trait. Method names align with `a2a_client_lf::A2AClient` so the
/// concrete impl is a thin wrapper and could be swapped to a different backend
/// later without touching the trait.
#[async_trait]
pub trait A2aClient: Send + Sync {
    /// Send a message and stream back events (SSE). Each item is one [`A2aEvent`].
    ///
    /// `request` is the host-side inputs (`{"query": "...", "conversation_id": "..."}`)
    /// — [`transformer::to_a2a_request`] builds the actual `SendMessageRequest`.
    async fn send_streaming(
        &self,
        request: &serde_json::Value,
        timeout: f32,
    ) -> Result<A2aEventStream, BaseError>;

    /// Non-streaming send: run `send_streaming` to completion and return the
    /// final text with `*_chunk` artifacts filtered out (mirrors Python
    /// `A2ASSECallTool.invoke`'s `last_text` logic).
    async fn send_message(
        &self,
        request: &serde_json::Value,
        timeout: f32,
    ) -> Result<String, BaseError>;

    /// Fetch a task by id (`tasks/get`). Returns the raw Task JSON.
    async fn get_task(&self, task_id: &str, timeout: f32) -> Result<serde_json::Value, BaseError>;

    /// Cancel a task by id (`tasks/cancel`). Returns the cancelled Task JSON.
    async fn cancel_task(
        &self,
        task_id: &str,
        timeout: f32,
    ) -> Result<serde_json::Value, BaseError>;

    /// Tear down the transport (mirrors Python `client.close()`).
    async fn destroy(&self) -> Result<(), BaseError>;

    /// The configured endpoint URL.
    fn endpoint(&self) -> &str;
}

/// Factory: build a boxed A2A client from a config. Currently always
/// [`client::LfA2aClient`]; kept as a function (not `LfA2aClient::new` direct)
/// to mirror `foundation::tool::mcp::build_client` and leave room for future
/// transport dispatch.
pub fn build_client(config: A2aClientConfig) -> Arc<dyn A2aClient> {
    Arc::new(client::LfA2aClient::new(config))
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Wire defaults must match Java `RemoteClientConfig`: TLS verified unless
    /// explicitly disabled, no CA override, no auth headers.
    #[test]
    fn config_defaults_match_java_remote_client_config() {
        let c: A2aClientConfig =
            serde_json::from_value(serde_json::json!({"endpoint": "http://h:1/a2a/jsonrpc/"}))
                .expect("minimal config deserializes");
        assert_eq!(c.endpoint, "http://h:1/a2a/jsonrpc/");
        assert!(c.streaming, "streaming defaults to true");
        assert!(c.verify_ssl, "verifySsl defaults to true (java parity)");
        assert!(c.ssl_cert.is_none());
        assert!(c.auth_headers.is_empty());
    }

    /// Field names are snake_case on the wire (rule 4: rust core field =
    /// snake_case of the java gold field).
    #[test]
    fn config_reads_snake_case_tls_and_auth_fields() {
        let c: A2aClientConfig = serde_json::from_value(serde_json::json!({
            "endpoint": "https://h:1/a2a/jsonrpc/",
            "streaming": false,
            "verify_ssl": false,
            "ssl_cert": "/opt/certs/ca.pem",
            "auth_headers": {"Authorization": "Bearer t0"}
        }))
        .expect("full config deserializes");
        assert!(!c.streaming);
        assert!(!c.verify_ssl);
        assert_eq!(c.ssl_cert.as_deref(), Some("/opt/certs/ca.pem"));
        assert_eq!(
            c.auth_headers.get("Authorization").map(String::as_str),
            Some("Bearer t0")
        );
    }

    #[test]
    fn config_constructors_use_documented_defaults() {
        let c = A2aClientConfig::new("http://h:1/");
        assert!(c.streaming);
        assert!(c.verify_ssl);

        let c = A2aClientConfig::with_streaming("http://h:1/", false);
        assert!(!c.streaming);
        assert!(c.verify_ssl, "with_streaming must not weaken TLS");
    }
}
