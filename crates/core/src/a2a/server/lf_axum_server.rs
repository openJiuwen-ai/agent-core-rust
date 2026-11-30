//! LF SDK **axum** A2A HTTP server (`nativeServe` path).
//!
//! **Naming:** not a twin of Java gold `OpenJiuwenA2aServer` — gold’s default
//! path is Spring `A2aJsonRpcController` + `JsonRpcTransportWrapper`. This
//! module owns listen/bind itself via `a2a_server_lf` axum routers
//! (`jsonrpc_router` / `agent_card_router`) for rust-native serve and
//! round-trip tests (echo executor, SSE, `*_chunk` filtering).
//!
//! ## Wire compatibility
//! The LF server speaks A2A v1 spec method names (`message/send` /
//! `message/stream`), the same as the LF client. (The Python nav/pc servers
//! additionally accept legacy Google names via `enable_v0_3_compat`; the LF
//! server doesn't, which is fine since LF clients use v1 names.)
//!
//! ## Demo echo handler (stage 4 round-trip)
//! [`EchoExecutor`] streams back `echo_chunk` artifacts (one per character of
//! the reply) and a terminal `echo_result` artifact, then a `Task(Completed)`.
//! This mirrors nav/pc's `_chunk` / `_result` convention exactly, so the
//! stage-1 client's `collect_final_text` filter can be validated end-to-end
//! without depending on the (separately buggy) nav server.

use std::collections::HashSet;
use std::net::SocketAddr;
use std::sync::Arc;

use a2a_server::agent_card::agent_card_router;
use a2a_server::jsonrpc::jsonrpc_router;

use crate::a2a::{DEFAULT_INPUT_MODES, DEFAULT_OUTPUT_MODES};

// Re-export the LF SDK types the JNI server bridge (`openjiuwen-jni`) needs to
// impl `AgentExecutor` and build `StreamResponse`s, so the jni crate doesn't
// depend on a2a-lf / a2a-server-lf directly (mirrors the MCP bridge pattern of
// going through openjiuwen-core's public surface).
pub use a2a::{
    A2AError, AgentCapabilities, AgentCard, AgentInterface, AgentProvider, AgentSkill, Artifact,
    Message, Part, PartContent, Role, StreamResponse, Task, TaskArtifactUpdateEvent, TaskId,
    TaskState, TaskStatus, TaskStatusUpdateEvent, TRANSPORT_PROTOCOL_JSONRPC,
};
pub use a2a_server::{
    AgentExecutor, DefaultRequestHandler, ExecutorContext, InMemoryTaskStore, StaticAgentCard,
};
// Re-export from agent_card_builder so existing `server::build_card_from_json` /
// `server::serve_echo` callers (JNI, Py) keep working after the split.
pub use crate::a2a::agent_card_builder::{build_card_from_json, serve_echo};
use futures::stream::{BoxStream, StreamExt};
use tokio::net::TcpListener;

use crate::common::exception::{build_error, BaseError, StatusCode};

struct AppendAwareExecutor<E> {
    inner: E,
}

impl<E> AppendAwareExecutor<E> {
    fn new(inner: E) -> Self {
        Self { inner }
    }
}

/// 为 A2A 服务处理器包装执行器，使每个 artifact 的首次追加事件可被服务端接收。
///
/// `a2a_server` 0.5 要求 `append = true` 的事件必须更新已存在的 artifact。包装器会保留续跑任务
/// 已有的 artifact，并将新 artifact 的首个追加事件规范为创建事件。
pub fn append_aware_executor<E: AgentExecutor>(executor: E) -> impl AgentExecutor {
    AppendAwareExecutor::new(executor)
}

#[async_trait::async_trait]
impl<E: AgentExecutor> AgentExecutor for AppendAwareExecutor<E> {
    fn execute(
        &self,
        context: ExecutorContext,
    ) -> BoxStream<'static, Result<StreamResponse, A2AError>> {
        let known_artifacts = known_artifact_ids(&context);
        normalize_artifact_stream(self.inner.execute(context), known_artifacts)
    }

    fn cancel(
        &self,
        context: ExecutorContext,
    ) -> BoxStream<'static, Result<StreamResponse, A2AError>> {
        let known_artifacts = known_artifact_ids(&context);
        normalize_artifact_stream(self.inner.cancel(context), known_artifacts)
    }
}

fn known_artifact_ids(context: &ExecutorContext) -> HashSet<String> {
    context
        .stored_task
        .as_ref()
        .and_then(|task| task.artifacts.as_ref())
        .map(|artifacts| {
            artifacts
                .iter()
                .map(|artifact| artifact.artifact_id.clone())
                .collect()
        })
        .unwrap_or_default()
}

fn normalize_artifact_stream(
    stream: BoxStream<'static, Result<StreamResponse, A2AError>>,
    mut known_artifacts: HashSet<String>,
) -> BoxStream<'static, Result<StreamResponse, A2AError>> {
    stream
        .map(move |result| {
            result.map(|mut response| {
                if let StreamResponse::ArtifactUpdate(update) = &mut response {
                    let artifact_id = &update.artifact.artifact_id;
                    if update.append.unwrap_or(false) && !known_artifacts.contains(artifact_id) {
                        update.append = Some(false);
                    }
                    known_artifacts.insert(artifact_id.clone());
                }
                response
            })
        })
        .boxed()
}

/// Serve an A2A agent on `addr`. Generic over the executor so the concrete
/// `impl AgentExecutor` is threaded all the way to `DefaultRequestHandler::new`
/// (which takes an owned `impl AgentExecutor`, not a trait object).
///
/// Mounts:
/// - `POST /a2a/jsonrpc/` — JSON-RPC (`message/send`, `message/stream`, ...)
/// - `GET /.well-known/agent-card.json` — the agent card
///
/// The JSON-RPC path matches the nav/pc convention (and what the client's
/// `endpoint` URL points at). The agent card's `supported_interfaces[0].url`
/// should be `http://<host>:<port>/a2a/jsonrpc/`.
///
/// Returns when the server stops (listener/bind error or graceful shutdown).
pub async fn serve<E: AgentExecutor>(
    card: AgentCard,
    executor: E,
    addr: SocketAddr,
) -> Result<(), BaseError> {
    // No graceful shutdown - runs until the process exits or the listener
    // errors. Callers that need a shutdown handle (e.g. JNI `nativeShutdown`)
    // use [`serve_with_shutdown`] instead. No /health route (use
    // `serve_with_shutdown` directly to mount one).
    serve_with_shutdown(card, executor, addr, std::future::pending(), None).await
}

/// Like [`serve`], but stops accepting new connections and drains when
/// `shutdown` completes (axum `with_graceful_shutdown`). Used by the JNI
/// server surface: `nativeServe` spawns this on the tokio runtime with a
/// oneshot receiver as `shutdown`; `nativeShutdown` sends on it.
///
/// `health_json`: when `Some`, additionally mounts `GET /health` returning that
/// JSON (see [`serve_with_listener`]); `None` mounts no health route.
pub async fn serve_with_shutdown<E, F>(
    card: AgentCard,
    executor: E,
    addr: SocketAddr,
    shutdown: F,
    health_json: Option<serde_json::Value>,
) -> Result<(), BaseError>
where
    E: AgentExecutor,
    F: std::future::Future<Output = ()> + Send + 'static,
{
    let listener = TcpListener::bind(addr)
        .await
        .map_err(|e| build_error(StatusCode::SysOperationError, format!("bind {addr}: {e}")))?;
    serve_with_listener(card, executor, listener, shutdown, health_json).await
}

/// Like [`serve_with_shutdown`] but accepts a pre-bound [`TcpListener`].
/// Tests bind on `127.0.0.1:0` (OS-assigned port) so they don't collide;
/// callers that already hold a listener (e.g. sharing a port with a Java
/// sidecar) can also use this directly. The handler/router wiring is identical
/// to [`serve_with_shutdown`].
///
/// `health_json`: when `Some(body)`, additionally mounts
/// `GET /health` returning `body` as JSON (used by the PyO3 nav/pc A2A server
/// so the WebUI can probe which core — python/rust — the server runs on, mirroring
/// the jiuwen_sa `/health` probe). `None` mounts no health route.
pub async fn serve_with_listener<E, F>(
    card: AgentCard,
    executor: E,
    listener: TcpListener,
    shutdown: F,
    health_json: Option<serde_json::Value>,
) -> Result<(), BaseError>
where
    E: AgentExecutor,
    F: std::future::Future<Output = ()> + Send + 'static,
{
    let handler = Arc::new(DefaultRequestHandler::new(
        append_aware_executor(executor),
        InMemoryTaskStore::default(),
    ));
    // jsonrpc_router mounts its route at "/"; nest it under /a2a/jsonrpc so the
    // POST endpoint is /a2a/jsonrpc/ (trailing slash, matching the nav/pc
    // convention and the client's endpoint URL). axum's nest matches both
    // /a2a/jsonrpc and /a2a/jsonrpc/ when the inner router has route "/".
    let jsonrpc =
        jsonrpc_router(handler).route_layer(axum::middleware::map_request(require_complete_json));
    let jsonrpc = axum::Router::new().nest("/a2a/jsonrpc/", jsonrpc);
    let card_router = agent_card_router(Arc::new(StaticAgentCard::new(card)));
    let mut app = jsonrpc.merge(card_router);
    if let Some(body) = health_json {
        // GET /health — mirrors jiuwen_sa's /health (returns core_backend + model).
        // Wrapped in `axum::Json` so the response Content-Type is application/json.
        app = app.route(
            "/health",
            axum::routing::get(move || async move { axum::Json(body) }),
        );
    }

    let addr = listener
        .local_addr()
        .map(|a| a.to_string())
        .unwrap_or_else(|_| "unknown".to_string());
    log::info!("a2a server listening on {addr}");
    axum::serve(listener, app.into_make_service())
        .with_graceful_shutdown(shutdown)
        .await
        .map_err(|e| build_error(StatusCode::SysOperationError, format!("axum serve: {e}")))?;
    Ok(())
}

/// axum 0.8.4's Json extractor accepts a valid JSON prefix followed by garbage.
/// Validate the entire body before the SDK can dispatch a request with side effects.
async fn require_complete_json(
    request: axum::extract::Request,
) -> Result<axum::extract::Request, axum::response::Response> {
    use axum::extract::FromRequest;
    use axum::response::IntoResponse;

    let (parts, body) = request.into_parts();
    let is_json_content_type = parts
        .headers
        .get(axum::http::header::CONTENT_TYPE)
        .and_then(|value| value.to_str().ok())
        .and_then(|value| value.split(';').next())
        .map(str::trim)
        .is_some_and(|media_type| {
            media_type.eq_ignore_ascii_case("application/json")
                || (media_type
                    .get(..12)
                    .is_some_and(|prefix| prefix.eq_ignore_ascii_case("application/"))
                    && media_type.to_ascii_lowercase().ends_with("+json"))
        });
    if !is_json_content_type {
        return Err((
            axum::http::StatusCode::UNSUPPORTED_MEDIA_TYPE,
            "Expected request with Content-Type: application/json",
        )
            .into_response());
    }

    // Use the extractor to retain axum's configured/default request body limit.
    let bytes = axum::body::Bytes::from_request(
        axum::extract::Request::from_parts(parts.clone(), body),
        &(),
    )
    .await
    .map_err(IntoResponse::into_response)?;
    serde_json::from_slice::<serde::de::IgnoredAny>(&bytes).map_err(|error| {
        (
            axum::http::StatusCode::BAD_REQUEST,
            format!("Failed to parse the request body as JSON: {error}"),
        )
            .into_response()
    })?;
    Ok(axum::extract::Request::from_parts(
        parts,
        axum::body::Body::from(bytes),
    ))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::a2a::agent_card_builder::{echo_agent_card, EchoExecutor};

    #[test]
    fn echo_agent_card_has_jsonrpc_interface() {
        let card = echo_agent_card("http://127.0.0.1:9999/a2a/jsonrpc/");
        assert_eq!(card.name, "rust-echo");
        assert_eq!(card.supported_interfaces.len(), 1);
        assert_eq!(card.supported_interfaces[0].protocol_binding, "JSONRPC");
        assert_eq!(card.capabilities.streaming, Some(true));
    }

    #[tokio::test]
    async fn jsonrpc_validates_complete_body() {
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let endpoint = format!("http://{}/a2a/jsonrpc/", listener.local_addr().unwrap());
        let card = echo_agent_card(&endpoint);
        let (shutdown_tx, shutdown_rx) = tokio::sync::oneshot::channel::<()>();
        let server = tokio::spawn(serve_with_listener(
            card,
            EchoExecutor,
            listener,
            async move {
                let _ = shutdown_rx.await;
            },
            None,
        ));
        let client = reqwest::Client::builder().no_proxy().build().unwrap();
        let envelope = r#"{"jsonrpc":"2.0","id":1,"method":"unknown"}"#;
        for suffix in ["{}", " true", " trailing"] {
            let response = client
                .post(&endpoint)
                .header("content-type", "application/json")
                .header("a2a-version", "1.0")
                .body(format!("{envelope}{suffix}"))
                .send()
                .await
                .unwrap();
            assert_eq!(response.status(), 400, "accepted suffix: {suffix}");
        }
        // Whitespace after a complete value remains valid and reaches SDK dispatch.
        let response = client
            .post(&endpoint)
            .header("content-type", "application/json")
            .header("a2a-version", "1.0")
            .body(format!("{envelope} \r\n\t"))
            .send()
            .await
            .unwrap();
        assert_eq!(response.status(), 200);
        let body: serde_json::Value = response.json().await.unwrap();
        assert_eq!(body["error"]["code"], -32601);
        assert_eq!(body["id"], 1);

        // 请求体校验仍应保留 SDK 的大小限制和信封校验。
        for (body, content_type, expected) in [
            ("{".to_string(), "application/json", 400),
            ("{}".to_string(), "application/json", 200),
            (envelope.to_string(), "text/plain", 415),
            (
                format!("\"{}\"", "x".repeat(2 * 1024 * 1024)),
                "application/json",
                413,
            ),
        ] {
            let invalid_envelope = body == "{}";
            let response = client
                .post(&endpoint)
                .header("content-type", content_type)
                .header("a2a-version", "1.0")
                .body(body)
                .send()
                .await
                .unwrap();
            assert_eq!(response.status(), expected);
            if invalid_envelope {
                let response_body: serde_json::Value = response.json().await.unwrap();
                assert_eq!(response_body["error"]["code"], -32600);
            }
        }
        let _ = shutdown_tx.send(());
        server.await.unwrap().unwrap();
    }

    /// End-to-end round-trip: bind a server on an OS-assigned port, send a
    /// `message/send` via the real LF client, and assert the echo reply. This
    /// exercises the whole server transport stack (axum router → jsonrpc_router
    /// → DefaultRequestHandler → EchoExecutor → SSE stream back to the client)
    /// that `nativeServe` will hand Java in B-2.
    #[tokio::test]
    async fn serve_with_listener_echo_round_trip() {
        use crate::a2a::client::LfA2aClient;
        use crate::a2a::{A2aClient, A2aClientConfig};

        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = listener.local_addr().unwrap();
        let endpoint = format!("http://{addr}/a2a/jsonrpc/");
        let card = echo_agent_card(&endpoint);

        let (shutdown_tx, shutdown_rx) = tokio::sync::oneshot::channel::<()>();
        let server = tokio::spawn(async move {
            serve_with_listener(
                card,
                EchoExecutor,
                listener,
                async move {
                    let _ = shutdown_rx.await;
                },
                None,
            )
            .await
        });

        // Let the server start accepting connections before we send.
        tokio::time::sleep(std::time::Duration::from_millis(150)).await;

        let client = LfA2aClient::new(A2aClientConfig::new(endpoint.clone()));
        let reply = client
            .send_message(&serde_json::json!({"query": "hello"}), 30.0)
            .await
            .expect("send_message should succeed");

        assert!(
            reply.contains("echo: hello"),
            "expected echo reply containing 'echo: hello', got: {reply}"
        );

        let _ = shutdown_tx.send(());
        let _ = server.await;
    }
}
