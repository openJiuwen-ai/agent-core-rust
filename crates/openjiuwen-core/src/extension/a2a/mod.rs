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

pub mod client;
pub mod dispatch;
pub mod discovery;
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
pub type A2aEventStream =
    Pin<Box<dyn Stream<Item = Result<A2aEvent, BaseError>> + Send>>;

/// Default call timeout in seconds (mirrors Python `A2ASSECallTool` 180s default).
pub const DEFAULT_TIMEOUT: f32 = 180.0;
/// No-timeout sentinel (mirrors Python `NO_TIMEOUT` / MCP `NO_TIMEOUT`).
pub const NO_TIMEOUT: f32 = -1.0;

/// A2A client configuration — passed across the PyO3/JNI boundary as JSON.
///
/// ```json
/// { "endpoint": "http://127.0.0.1:8001/a2a/jsonrpc/", "streaming": true }
/// ```
///
/// `endpoint` is the JSON-RPC URL of the remote agent. `streaming` defaults to
/// true (SSE); when false, `send_streaming` still works — the LF SDK yields a
/// single synthetic event for non-streaming `message/send`.
#[derive(Debug, Clone, Deserialize)]
pub struct A2aClientConfig {
    pub endpoint: String,
    #[serde(default = "default_streaming")]
    pub streaming: bool,
}

fn default_streaming() -> bool {
    true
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
    async fn get_task(
        &self,
        task_id: &str,
        timeout: f32,
    ) -> Result<serde_json::Value, BaseError>;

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
