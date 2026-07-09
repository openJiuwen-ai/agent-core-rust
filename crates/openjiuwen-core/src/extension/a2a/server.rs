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

// Re-export the LF SDK types the JNI server bridge (`openjiuwen-jni`) needs to
// impl `AgentExecutor` and build `StreamResponse`s, so the jni crate doesn't
// depend on a2a-lf / a2a-server-lf directly (mirrors the MCP bridge pattern of
// going through openjiuwen-core's public surface).
pub use a2a::{
    A2AError, AgentCapabilities, AgentCard, AgentInterface, AgentSkill, Artifact, Part,
    StreamResponse, Task, TaskArtifactUpdateEvent, TaskId, TaskState, TaskStatus,
    TaskStatusUpdateEvent, TRANSPORT_PROTOCOL_JSONRPC,
};
pub use a2a_server::{
    AgentExecutor, DefaultRequestHandler, ExecutorContext, InMemoryTaskStore, StaticAgentCard,
};
use futures::stream::{BoxStream, StreamExt};
use tokio::net::TcpListener;

use crate::common::exception::{BaseError, StatusCode, build_error};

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
    // use [`serve_with_shutdown`] instead.
    serve_with_shutdown(card, executor, addr, std::future::pending()).await
}

/// Like [`serve`], but stops accepting new connections and drains when
/// `shutdown` completes (axum `with_graceful_shutdown`). Used by the JNI
/// server surface: `nativeServe` spawns this on the tokio runtime with a
/// oneshot receiver as `shutdown`; `nativeShutdown` sends on it.
pub async fn serve_with_shutdown<E, F>(
    card: AgentCard,
    executor: E,
    addr: SocketAddr,
    shutdown: F,
) -> Result<(), BaseError>
where
    E: AgentExecutor,
    F: std::future::Future<Output = ()> + Send + 'static,
{
    let handler = Arc::new(DefaultRequestHandler::new(executor, InMemoryTaskStore::default()));
    // jsonrpc_router mounts its route at "/"; nest it under /a2a/jsonrpc so the
    // POST endpoint is /a2a/jsonrpc/ (trailing slash, matching the nav/pc
    // convention and the client's endpoint URL). axum's nest matches both
    // /a2a/jsonrpc and /a2a/jsonrpc/ when the inner router has route "/".
    let jsonrpc = axum::Router::new().nest("/a2a/jsonrpc/", jsonrpc_router(handler));
    let card_router = agent_card_router(Arc::new(StaticAgentCard::new(card)));
    let app = jsonrpc.merge(card_router);

    let listener = TcpListener::bind(addr)
        .await
        .map_err(|e| build_error(StatusCode::SysOperationError, format!("bind {addr}: {e}")))?;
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
    let endpoint = json
        .get("endpoint")
        .and_then(|v| v.as_str())
        .ok_or_else(|| build_error(StatusCode::ParamError, "agent card json missing 'endpoint'"))?
        .to_string();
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
                        examples: None,
                        input_modes: None,
                        output_modes: None,
                        security_requirements: None,
                    })
                })
                .collect()
        })
        .unwrap_or_default();

    Ok(AgentCard {
        name,
        description,
        version,
        supported_interfaces: vec![AgentInterface::new(endpoint, TRANSPORT_PROTOCOL_JSONRPC)],
        capabilities: AgentCapabilities {
            streaming: Some(true),
            push_notifications: Some(false),
            extensions: None,
            extended_agent_card: None,
        },
        default_input_modes: vec!["text".to_string()],
        default_output_modes: vec!["text".to_string()],
        skills,
        provider: None,
        documentation_url: None,
        icon_url: None,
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
        description: "Rust A2A echo server (demo) — echoes the query back as "
            .to_string()
            + "echo_chunk artifacts + a terminal echo_result",
        version: a2a::VERSION.to_string(),
        supported_interfaces: vec![AgentInterface::new(endpoint_url, TRANSPORT_PROTOCOL_JSONRPC)],
        capabilities: AgentCapabilities {
            streaming: Some(true),
            push_notifications: Some(false),
            extensions: None,
            extended_agent_card: None,
        },
        default_input_modes: vec!["text".to_string()],
        default_output_modes: vec!["text".to_string()],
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
            .and_then(|m| m.parts.iter().find_map(|p| p.as_text().map(|s| s.to_string())))
            .unwrap_or_else(|| "<empty>".to_string());

        let reply = format!("echo: {query}");
        let total = reply.chars().count();

        // Build the full event list upfront: N chunk events + 1 result event +
        // 1 terminal Task(Completed). Simpler than flat_map closures (which
        // fight the borrow checker over task_id/context_id) and fine for a demo
        // — real agents stream from an async source.
        let mut events: Vec<Result<StreamResponse, A2AError>> = Vec::with_capacity(total + 2);
        for (i, ch) in reply.chars().enumerate() {
            events.push(Ok(StreamResponse::ArtifactUpdate(TaskArtifactUpdateEvent {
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
            })));
        }
        // Terminal echo_result artifact (full text) — what collect_final_text keeps.
        events.push(Ok(StreamResponse::ArtifactUpdate(TaskArtifactUpdateEvent {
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
        })));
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

    fn cancel(
        &self,
        ctx: ExecutorContext,
    ) -> BoxStream<'static, Result<StreamResponse, A2AError>> {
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
        Box::pin(futures::stream::once(async move { Ok(StreamResponse::Task(task)) }))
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
}
