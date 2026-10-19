//! A2A client — mirrors Java `com.openjiuwen.extensions.a2a.client`.

pub mod a2a_client_spec_mapper;
pub mod a2a_client_task_support;
// —— 2026-10-14（P7b）：以下三块是本模块内**唯一**命名 `a2a_client`（LF SDK crate）的
//    落点，连同其 `a2a-client-lf` / `reqwest-sdk` 两个依赖随 `a2a_client` 刀出图
//    （P7b；闭包见 `Cargo.toml`）。其余子模块（spec_mapper / client_stream / merge /
//    discovery）**零 SDK 依赖**、恒在——它们是协议面（值类型 + 事件合并），L0 也在。
//    消费方：`duplexagent` 的三个 Java 镜像文件（其闭包硬带 `a2a_client`）、
//    `remote_agent_access/remoteclient` 的 A2A 半边（随 `duplex_agent`）、
//    `a2a/server/**`（随 `a2a_server`）、FFI 四桥（钉 `full`）。 ——
#[cfg(feature = "a2a_client")]
pub mod a2a_remote_client;
pub mod discovery;
#[cfg(feature = "a2a_client")]
pub mod http;
#[cfg(feature = "a2a_client")]
pub mod jiuwen_a2a_remote_client_factory;
pub mod merge;

#[cfg(feature = "a2a_client")]
pub use a2a_remote_client::LfA2aClient;

// ===========================================================================
//  client 面对外收拢（2026-10-11，C09 门面收窄）
// ===========================================================================
//
// 以下五项原定义在 `a2a/mod.rs` 根上，2026-10-11（C09）迁到本命名空间——
// `a2a` 自此拆成 `a2a::client` + `a2a::server` 两个对外命名空间（清单文档 Q6）。
// 根上只留 `pub(crate) use` 薄壳供 crate 内旧路径（`crate::a2a::A2aClient` 等）使用。
//
// 短别名（原为 `a2a/mod.rs` 根的 `pub use … as …`）就地改为本模块的 `pub use`，
// 因此外部路径由 `a2a::spec_mapper` 变成 `a2a::client::spec_mapper`，以此类推。

pub use a2a_client_spec_mapper as spec_mapper;
pub use a2a_client_task_support as client_stream;
pub use discovery::card::agent_card_resolver;
pub use merge::a2a_event_result_merger as event_merger;
pub use merge::a2a_event_result_merger::{client_event_to_map, merge_events, merge_raw_events};
// 2026-10-11（C09）：两个超时常量经实测**有外部消费者**（`openjiuwen-py/src/a2a.rs`
// 用 `DEFAULT_TIMEOUT`×3 + `NO_TIMEOUT`×1），清单文档 §3.2 ⑪ 表"无外部消费者"一行据此更正；
// 归类为 client 面 ⇒ 经本命名空间对外（原为 `a2a::common::a2a_constants` 经根转出）。
pub use crate::a2a::common::a2a_constants::{DEFAULT_TIMEOUT, NO_TIMEOUT};

use std::pin::Pin;
use std::sync::Arc;

use async_trait::async_trait;
use futures::Stream;
use serde::{Deserialize, Serialize};

use crate::common::exception::BaseError;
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
/// re-read per request). Applied here by `http::build_http_client` and
/// `http::AuthHeaderInterceptor`（写 plain code span：该模块随 `a2a_client` 刀门控，
/// 关刀时裸 intra-doc link 会报 unresolved）。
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

/// Boxed stream of [`A2aEvent`]s — what [`A2aClient::send_streaming`] returns.
///
/// 2026-10-11（C09 门面收窄）：原定义在 `a2a/mod.rs` 根上，随 `A2aEvent` 一族
/// 一并迁入本命名空间；对外走 `a2a::client::A2aEventStream`。
pub type A2aEventStream = Pin<Box<dyn Stream<Item = Result<A2aEvent, BaseError>> + Send>>;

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
/// [`LfA2aClient`]; kept as a function (not `LfA2aClient::new` direct)
/// to mirror `tools::mcp::create_client` and leave room for future
/// transport dispatch.
///
/// 随 `a2a_client` 刀（P7b）：返回的 `LfA2aClient` 是 SDK 落点，故本函数同刀门控。
#[cfg(feature = "a2a_client")]
pub fn build_client(config: A2aClientConfig) -> Arc<dyn A2aClient> {
    Arc::new(LfA2aClient::new(config))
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
