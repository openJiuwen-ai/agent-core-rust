//! A2A server backed by the official `a2a_server_lf` SDK.
//!
//! For future agents that expose themselves as A2A endpoints (like
//! jiuwen_nav / jiuwen_pc). This module provides a thin server wrapper around
//! the LF SDK's axum routers + a demo echo executor that validates the full
//! round-trip with the stage-1 client (SSE streaming, `*_chunk` artifact
//! filtering, terminal text).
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

use std::net::SocketAddr;
use std::sync::Arc;

use a2a_server::agent_card::agent_card_router;
use a2a_server::jsonrpc::jsonrpc_router;

use crate::extension::a2a::{DEFAULT_INPUT_MODES, DEFAULT_OUTPUT_MODES};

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
use futures::stream::{BoxStream, StreamExt};
use tokio::net::TcpListener;

use crate::common::exception::{build_error, BaseError, StatusCode};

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
        executor,
        InMemoryTaskStore::default(),
    ));
    // jsonrpc_router mounts its route at "/"; nest it under /a2a/jsonrpc so the
    // POST endpoint is /a2a/jsonrpc/ (trailing slash, matching the nav/pc
    // convention and the client's endpoint URL). axum's nest matches both
    // /a2a/jsonrpc and /a2a/jsonrpc/ when the inner router has route "/".
    let jsonrpc = axum::Router::new().nest("/a2a/jsonrpc/", jsonrpc_router(handler));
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

/// Build an [`AgentCard`] from a JSON value passed across JNI (from the Java
/// `OpenJiuwenA2aServer`). Recognized fields:
/// - `name`, `description` (strings; name defaults to "agent")
/// - `version` (optional, defaults to the LF SDK version)
/// - `endpoint` (required: the JSON-RPC URL, e.g. `http://host:port/a2a/jsonrpc/`)
/// - `skills` (optional array of `{id,name,description,tags}`)
///
/// Capabilities advertise `streaming=true`. Constructing the card here (rather
/// than parsing a full protojson card) avoids the protojson `Part`/`Role` enum
/// pitfalls and lets Java pass a small plain-JSON object.
pub fn build_card_from_json(json: &serde_json::Value) -> Result<AgentCard, BaseError> {
    let name = json
        .get("name")
        .and_then(|v| v.as_str())
        .unwrap_or("agent")
        .to_string();
    let description = json
        .get("description")
        .and_then(|v| v.as_str())
        .unwrap_or("")
        .to_string();
    let version = json
        .get("version")
        .and_then(|v| v.as_str())
        .unwrap_or(a2a::VERSION)
        .to_string();

    // supportedInterfaces (camelCase, local spec POJO) preferred; fall back to a
    // single `endpoint` string (echo/demo convenience) so existing callers keep
    // working. Stage B-1 ignores protocolVersion/tenant (AgentInterface::new
    // leaves them at defaults).
    let supported_interfaces =
        if let Some(arr) = json.get("supportedInterfaces").and_then(|v| v.as_array()) {
            arr.iter()
                .filter_map(|iface| {
                    let url = iface.get("url")?.as_str()?.to_string();
                    let protocol = iface
                        .get("protocolBinding")
                        .and_then(|v| v.as_str())
                        .unwrap_or(TRANSPORT_PROTOCOL_JSONRPC)
                        .to_string();
                    Some(AgentInterface::new(url, protocol))
                })
                .collect::<Vec<_>>()
        } else {
            let endpoint = json
                .get("endpoint")
                .and_then(|v| v.as_str())
                .ok_or_else(|| {
                    build_error(
                        StatusCode::ParamError,
                        "agent card json missing 'endpoint' or 'supportedInterfaces'",
                    )
                })?
                .to_string();
            vec![AgentInterface::new(endpoint, TRANSPORT_PROTOCOL_JSONRPC)]
        };

    // capabilities: streaming / pushNotifications / extendedAgentCard. Stage B-1
    // ignores extensions (no AgentExtension wire parsing yet).
    let capabilities = if let Some(c) = json.get("capabilities") {
        AgentCapabilities {
            streaming: c.get("streaming").and_then(|v| v.as_bool()).or(Some(true)),
            push_notifications: c
                .get("pushNotifications")
                .and_then(|v| v.as_bool())
                .or(Some(false)),
            extensions: None,
            extended_agent_card: c.get("extendedAgentCard").and_then(|v| v.as_bool()),
        }
    } else {
        AgentCapabilities {
            streaming: Some(true),
            push_notifications: Some(false),
            extensions: None,
            extended_agent_card: None,
        }
    };

    let default_input_modes = json
        .get("defaultInputModes")
        .and_then(|v| v.as_array())
        .map(|a| {
            a.iter()
                .filter_map(|v| v.as_str().map(String::from))
                .collect()
        })
        .unwrap_or_else(|| DEFAULT_INPUT_MODES.iter().map(|s| s.to_string()).collect());
    let default_output_modes = json
        .get("defaultOutputModes")
        .and_then(|v| v.as_array())
        .map(|a| {
            a.iter()
                .filter_map(|v| v.as_str().map(String::from))
                .collect()
        })
        .unwrap_or_else(|| DEFAULT_OUTPUT_MODES.iter().map(|s| s.to_string()).collect());

    let skills = json
        .get("skills")
        .and_then(|v| v.as_array())
        .map(|arr| {
            arr.iter()
                .filter_map(|s| {
                    Some(AgentSkill {
                        id: s.get("id")?.as_str()?.to_string(),
                        name: s
                            .get("name")
                            .and_then(|v| v.as_str())
                            .unwrap_or("")
                            .to_string(),
                        description: s
                            .get("description")
                            .and_then(|v| v.as_str())
                            .unwrap_or("")
                            .to_string(),
                        tags: s
                            .get("tags")
                            .and_then(|v| v.as_array())
                            .map(|a| {
                                a.iter()
                                    .filter_map(|t| t.as_str().map(String::from))
                                    .collect()
                            })
                            .unwrap_or_default(),
                        examples: s.get("examples").and_then(|v| v.as_array()).map(|a| {
                            a.iter()
                                .filter_map(|t| t.as_str().map(String::from))
                                .collect()
                        }),
                        input_modes: s.get("inputModes").and_then(|v| v.as_array()).map(|a| {
                            a.iter()
                                .filter_map(|t| t.as_str().map(String::from))
                                .collect()
                        }),
                        output_modes: s.get("outputModes").and_then(|v| v.as_array()).map(|a| {
                            a.iter()
                                .filter_map(|t| t.as_str().map(String::from))
                                .collect()
                        }),
                        security_requirements: None,
                    })
                })
                .collect()
        })
        .unwrap_or_default();

    let provider = json.get("provider").and_then(|p| {
        let organization = p
            .get("organization")
            .and_then(|v| v.as_str())
            .unwrap_or("")
            .to_string();
        let url = p
            .get("url")
            .and_then(|v| v.as_str())
            .unwrap_or("")
            .to_string();
        if organization.is_empty() && url.is_empty() {
            None
        } else {
            Some(AgentProvider { organization, url })
        }
    });
    let documentation_url = json
        .get("documentationUrl")
        .and_then(|v| v.as_str())
        .map(String::from);
    let icon_url = json
        .get("iconUrl")
        .and_then(|v| v.as_str())
        .map(String::from);

    // securitySchemes / securityRequirements / signatures: Stage B-1 leaves them
    // unset (Rust server doesn't enforce auth on the JSON-RPC path yet).
    Ok(AgentCard {
        name,
        description,
        version,
        supported_interfaces,
        capabilities,
        default_input_modes,
        default_output_modes,
        skills,
        provider,
        documentation_url,
        icon_url,
        security_schemes: None,
        security_requirements: None,
        signatures: None,
    })
}

/// Convenience: serve the demo [`EchoExecutor`] on `addr`, with its agent card
/// pointing at `endpoint_url` (the JSON-RPC URL clients should use).
pub async fn serve_echo(endpoint_url: &str, addr: SocketAddr) -> Result<(), BaseError> {
    serve(echo_agent_card(endpoint_url), EchoExecutor, addr).await
}

/// Build the demo echo agent card — one JSON-RPC interface at `endpoint_url`.
fn echo_agent_card(endpoint_url: &str) -> AgentCard {
    AgentCard {
        name: "rust-echo".to_string(),
        description: "Rust A2A echo server (demo) — echoes the query back as ".to_string()
            + "echo_chunk artifacts + a terminal echo_result",
        version: a2a::VERSION.to_string(),
        supported_interfaces: vec![AgentInterface::new(
            endpoint_url,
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

/// Demo executor that echoes the query back, streaming one `echo_chunk`
/// artifact per character then a terminal `echo_result` artifact, then a
/// `Task(Completed)`. Mirrors nav/pc's `_chunk`/`_result` convention so the
/// stage-1 client's `collect_final_text` filter is exercised end-to-end.
pub struct EchoExecutor;

impl AgentExecutor for EchoExecutor {
    fn execute(
        &self,
        ctx: ExecutorContext,
    ) -> BoxStream<'static, Result<StreamResponse, A2AError>> {
        let task_id: TaskId = ctx.task_id.clone();
        let context_id: String = ctx.context_id.clone();
        // The query text: take the first text part of the user message, or a
        // default. Echo it back char-by-char as chunks, then a result artifact.
        let query: String = ctx
            .message
            .as_ref()
            .and_then(|m| {
                m.parts
                    .iter()
                    .find_map(|p| p.as_text().map(|s| s.to_string()))
            })
            .unwrap_or_else(|| "<empty>".to_string());

        let reply = format!("echo: {query}");
        let total = reply.chars().count();

        // Build the full event list upfront: N chunk events + 1 result event +
        // 1 terminal Task(Completed). Simpler than flat_map closures (which
        // fight the borrow checker over task_id/context_id) and fine for a demo
        // — real agents stream from an async source.
        let mut events: Vec<Result<StreamResponse, A2AError>> = Vec::with_capacity(total + 2);
        for (i, ch) in reply.chars().enumerate() {
            events.push(Ok(StreamResponse::ArtifactUpdate(
                TaskArtifactUpdateEvent {
                    task_id: task_id.clone(),
                    context_id: context_id.clone(),
                    artifact: Artifact {
                        artifact_id: "echo_chunk".into(),
                        name: None,
                        description: None,
                        parts: vec![Part::text(ch.to_string())],
                        metadata: None,
                        extensions: None,
                    },
                    append: Some(true),
                    last_chunk: Some(i + 1 == total),
                    metadata: None,
                },
            )));
        }
        // Terminal echo_result artifact (full text) — what collect_final_text keeps.
        events.push(Ok(StreamResponse::ArtifactUpdate(
            TaskArtifactUpdateEvent {
                task_id: task_id.clone(),
                context_id: context_id.clone(),
                artifact: Artifact {
                    artifact_id: "echo_result".into(),
                    name: None,
                    description: None,
                    parts: vec![Part::text(reply)],
                    metadata: None,
                    extensions: None,
                },
                append: Some(false),
                last_chunk: Some(true),
                metadata: None,
            },
        )));
        // Terminal Task(Completed) — collect_final_text re-scans its artifacts.
        events.push(Ok(StreamResponse::Task(Task {
            id: task_id,
            context_id,
            status: TaskStatus {
                state: TaskState::Completed,
                message: None,
                timestamp: None,
            },
            artifacts: None,
            history: None,
            metadata: None,
        })));

        Box::pin(futures::stream::iter(events))
    }

    fn cancel(&self, ctx: ExecutorContext) -> BoxStream<'static, Result<StreamResponse, A2AError>> {
        let task = Task {
            id: ctx.task_id,
            context_id: ctx.context_id,
            status: TaskStatus {
                state: TaskState::Canceled,
                message: None,
                timestamp: None,
            },
            artifacts: None,
            history: None,
            metadata: None,
        };
        Box::pin(futures::stream::once(async move {
            Ok(StreamResponse::Task(task))
        }))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn echo_agent_card_has_jsonrpc_interface() {
        let card = echo_agent_card("http://127.0.0.1:9999/a2a/jsonrpc/");
        assert_eq!(card.name, "rust-echo");
        assert_eq!(card.supported_interfaces.len(), 1);
        assert_eq!(card.supported_interfaces[0].protocol_binding, "JSONRPC");
        assert_eq!(card.capabilities.streaming, Some(true));
    }

    /// End-to-end round-trip: bind a server on an OS-assigned port, send a
    /// `message/send` via the real LF client, and assert the echo reply. This
    /// exercises the whole server transport stack (axum router → jsonrpc_router
    /// → DefaultRequestHandler → EchoExecutor → SSE stream back to the client)
    /// that `nativeServe` will hand Java in B-2.
    #[tokio::test]
    async fn serve_with_listener_echo_round_trip() {
        use crate::extension::a2a::client::LfA2aClient;
        use crate::extension::a2a::{A2aClient, A2aClientConfig};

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
