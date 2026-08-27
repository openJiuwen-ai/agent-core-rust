//! Mid-flight remote-delegation progress speak / commit bridge.
//!
//! Mirrors Java `RemoteA2aProgressSpeakBridge` + `RemoteA2aProgressEventParser`
//! (extension): A2A stream events carrying `delegation_progress` metadata are
//! forwarded to the SA speak / context-commit path so mid-flight progress U*
//! reaches the user + shared history (Java `RemoteA2aToolExecutor.execute`'s
//! event callback calls this; the rust side exposes the same entry for the
//! A2A event seam).

use std::sync::Arc;

use serde_json::{Map, Value};
use tokio::sync::Mutex;

use crate::context_engine::engine::ContextEngine;
use crate::duplexagent::base::DuplexHostAgent;
use crate::duplexagent::delegation::delegation_tool_args_util;
use crate::duplexagent::delegation::pending_remote_delegation::PendingRemoteDelegation;
use crate::duplexagent::delegation::pending_remote_delegation_store::PendingRemoteDelegationStore;
use crate::duplexagent::delegation::remote_delegation_mcp_task_lifecycle_registry as lifecycle;
use crate::duplexagent::schema::progress_query_formatter_source::resolve_remote_formatter;
use crate::duplexagent::schema::remote_delegation_progress::RemoteDelegationProgressPayload;
use crate::duplexagent::stream::agent_stream_event_emitter::AgentStreamEventEmitter;
use crate::foundation::llm::message::BaseMessage;
use crate::session::agent_session::AgentSessionApi;

/// Whether an A2A event should be handled as in-flight progress — mirrors
/// Java `RemoteA2aProgressEventParser.shouldHandleInFlightProgress`
/// (working / cancelled only; completed/failed answer via tool return).
fn should_handle_in_flight_progress(stage: &str) -> bool {
    RemoteDelegationProgressPayload::STAGE_WORKING.eq_ignore_ascii_case(stage)
        || RemoteDelegationProgressPayload::STAGE_CANCELLED.eq_ignore_ascii_case(stage)
}

/// Collect progress metadata from event `metadata` / `_meta` / artifacts —
/// mirrors Java `RemoteA2aProgressEventParser.collectProgressMetadata`.
fn collect_progress_metadata(event: &Value) -> Map<String, Value> {
    let mut metadata = Map::new();
    if let Some(m) = event.get("metadata").and_then(|v| v.as_object()) {
        for (k, v) in m {
            metadata.entry(k.clone()).or_insert_with(|| v.clone());
        }
    }
    if let Some(meta) = event.get("_meta").and_then(|v| v.as_object()) {
        for (k, v) in meta {
            metadata.entry(k.clone()).or_insert_with(|| v.clone());
        }
    }
    if let Some(artifacts) = event.get("artifacts").and_then(|v| v.as_array()) {
        for artifact in artifacts {
            if let Some(meta) = artifact.get("metadata").and_then(|v| v.as_object()) {
                for (k, v) in meta {
                    metadata.entry(k.clone()).or_insert_with(|| v.clone());
                }
            }
        }
    }
    metadata
}

/// Extract concatenated artifact text — mirrors Java
/// `RemoteA2aProgressEventParser.extractArtifactText`.
fn extract_artifact_text(event: &Value) -> Option<String> {
    let artifacts = event.get("artifacts").and_then(|v| v.as_array())?;
    if artifacts.is_empty() {
        return None;
    }
    let mut text = String::new();
    for artifact in artifacts {
        let parts = artifact.get("parts").and_then(|v| v.as_array());
        if let Some(parts) = parts {
            for part in parts {
                if let Some(t) = part.get("text").and_then(|v| v.as_str()) {
                    if !t.trim().is_empty() {
                        text.push_str(t);
                    }
                }
            }
        }
    }
    if text.is_empty() {
        None
    } else {
        Some(text)
    }
}

fn string_or_none(v: Option<&Value>) -> Option<String> {
    v.and_then(|v| match v {
        Value::String(s) if !s.trim().is_empty() => Some(s.clone()),
        other => other.as_str().map(|s| s.to_string()),
    })
    .filter(|s| !s.trim().is_empty())
}

/// Whether the event is a delegation-progress event — mirrors Java
/// `RemoteA2aProgressEventParser.isDelegationProgress` (result_type in
/// metadata or event == `delegation_progress`).
fn is_delegation_progress(metadata: &Map<String, Value>, event: &Value) -> bool {
    let result_type = metadata
        .get("result_type")
        .or_else(|| event.get("result_type"));
    result_type
        .and_then(|v| v.as_str())
        .map(|s| s.eq_ignore_ascii_case("delegation_progress"))
        .unwrap_or(false)
}

/// Parse a progress payload from an A2A event — mirrors Java
/// `RemoteA2aProgressEventParser.parseProgressPayload`.
fn parse_progress_payload(
    event: &Value,
    tool_name: &str,
    sa_session_id: Option<&str>,
) -> Option<RemoteDelegationProgressPayload> {
    let metadata = collect_progress_metadata(event);
    if !is_delegation_progress(&metadata, event) {
        return None;
    }
    let stage = string_or_none(metadata.get("stage"))?;
    let mcp_task_id = string_or_none(metadata.get("mcp_task_id"));
    let a2a_task_id = string_or_none(metadata.get("a2a_task_id"));
    // Progress body: event output, then artifact parts, then metadata.message.
    let message = string_or_none(event.get("output"))
        .or_else(|| extract_artifact_text(event))
        .or_else(|| string_or_none(metadata.get("message")))
        .unwrap_or_else(|| "（无正文）".to_string());
    Some(RemoteDelegationProgressPayload {
        sa_session_id: sa_session_id.unwrap_or("").to_string(),
        stage,
        message: Some(message),
        tool_name: Some(tool_name.to_string()),
        mcp_task_id,
        correlation_id: string_or_none(metadata.get("correlation_id")),
        a2a_task_id,
        call_id: string_or_none(metadata.get("call_id")),
    })
}

/// Resolve the MCP async-task result sink from the host — mirrors Java
/// `RemoteA2aProgressSpeakBridge.resolveAsyncTaskSink`.
fn resolve_async_task_sink(
    agent: Option<&dyn DuplexHostAgent>,
) -> Option<Arc<dyn crate::duplexagent::async_tasks::api::mcp_async_task_result_sink::McpAsyncTaskResultSink>>
{
    agent.and_then(|host| host.get_mcp_async_task_result_sink())
}

/// Publish progress to the async sink — mirrors Java `publishAsyncProgress`.
fn publish_async_progress(
    agent: Option<&dyn DuplexHostAgent>,
    payload: &RemoteDelegationProgressPayload,
) {
    let Some(sink) = resolve_async_task_sink(agent) else {
        return;
    };
    if payload.sa_session_id.trim().is_empty() {
        return;
    }
    sink.publish(
        &payload.sa_session_id,
        Value::Object(payload.to_progress_map()),
    );
}

fn progress_task_ref(payload: &RemoteDelegationProgressPayload) -> String {
    match payload
        .mcp_task_id
        .as_deref()
        .filter(|s| !s.trim().is_empty())
    {
        Some(id) => format!("progress-{}", id),
        None => format!("progress-{}", payload.stage),
    }
}

/// Commit the progress U*A* pair into the shared context — mirrors Java
/// `commitProgressContext` (resolve shared buffer → formatted synthetic user →
/// UA pair commit).
async fn commit_progress_context(
    agent: Option<&dyn DuplexHostAgent>,
    session: Option<&AgentSessionApi>,
    payload: &RemoteDelegationProgressPayload,
    answer_text: Option<&str>,
    context_engine: Option<&Arc<Mutex<ContextEngine>>>,
) {
    let (Some(engine), Some(session)) = (context_engine, session) else {
        return;
    };
    let mut engine = engine.lock().await;
    let Some(shared) = engine.get_context(session.session_id()).cloned() else {
        return;
    };
    let source = agent.and_then(|host| host.get_progress_query_formatter_source());
    let formatter = resolve_remote_formatter(source);
    let synthetic_user = formatter.format(payload);
    let task_ref = payload
        .a2a_task_id
        .as_deref()
        .filter(|s| !s.trim().is_empty())
        .map(|s| s.to_string())
        .unwrap_or_else(|| progress_task_ref(payload));
    let assistant = BaseMessage {
        role: "assistant".to_string(),
        content: Value::String(answer_text.unwrap_or("").to_string()),
        name: None,
        tool_call_id: None,
        tool_calls: None,
        reasoning_content: None,
        metadata: None,
    };
    let mut shared = shared;
    crate::duplexagent::ua::commit_background_completion_ua_pair(
        &mut shared,
        &synthetic_user,
        &assistant,
        &task_ref,
        session.session_id(),
    )
    .await;
}

/// Update the pending delegation registry — mirrors Java
/// `updatePendingDelegation` (cancelled → clear; working → save).
fn update_pending_delegation(session: &AgentSessionApi, payload: &RemoteDelegationProgressPayload) {
    if RemoteDelegationProgressPayload::STAGE_CANCELLED.eq_ignore_ascii_case(&payload.stage) {
        let pending = PendingRemoteDelegationStore::get(session);
        if let Some(pending) = pending {
            if let (Some(mcp), Some(pending_mcp)) =
                (payload.mcp_task_id.as_deref(), pending.mcp_task_id())
            {
                if mcp == pending_mcp {
                    PendingRemoteDelegationStore::clear(session);
                }
            }
        }
        return;
    }
    if !RemoteDelegationProgressPayload::STAGE_WORKING.eq_ignore_ascii_case(&payload.stage) {
        return;
    }
    let Some(remote_agent_id) = payload
        .tool_name
        .as_deref()
        .filter(|s| !s.trim().is_empty())
    else {
        return;
    };
    let existing = PendingRemoteDelegationStore::get(session);
    let a2a_task_id = payload.a2a_task_id.clone().or_else(|| {
        existing
            .as_ref()
            .and_then(|e| e.a2a_task_id().map(|s| s.to_string()))
    });
    let mcp_task_id = payload.mcp_task_id.clone().or_else(|| {
        existing
            .as_ref()
            .and_then(|e| e.mcp_task_id().map(|s| s.to_string()))
    });
    let child_conversation_id = existing
        .as_ref()
        .and_then(|e| e.child_conversation_id().map(|s| s.to_string()))
        .unwrap_or_else(|| {
            PendingRemoteDelegation::build_child_conversation_id(
                session.session_id(),
                remote_agent_id,
            )
        });
    let remote_base_url = existing
        .as_ref()
        .and_then(|e| e.remote_base_url().map(|s| s.to_string()));
    let pending_prompt = payload.message.clone();
    let mut builder = PendingRemoteDelegation::builder()
        .remote_agent_id(remote_agent_id.to_string())
        .a2a_task_id(a2a_task_id)
        .mcp_task_id(mcp_task_id)
        .child_conversation_id(Some(child_conversation_id))
        .pending_prompt(pending_prompt)
        .remote_base_url(remote_base_url)
        .async_mcp_in_flight(true);
    if let Ok(delegation) = builder.build() {
        PendingRemoteDelegationStore::save(session, &delegation);
    }
}

/// Handle an MCP-task progress event — mirrors Java `handleMcpTaskCommit`:
/// emitter text delta + async publish + context commit + pending update.
async fn handle_mcp_task_commit(
    agent: Option<&dyn DuplexHostAgent>,
    session: Option<&AgentSessionApi>,
    payload: &RemoteDelegationProgressPayload,
    emitter: Option<&AgentStreamEventEmitter>,
    context_engine: Option<&Arc<Mutex<ContextEngine>>>,
) {
    let answer_text = payload.message.clone();
    if let Some(emitter) = emitter {
        if let Some(text) = answer_text.as_deref() {
            if !text.trim().is_empty() {
                emitter.text_delta(text);
            }
        }
    }
    publish_async_progress(agent, payload);
    commit_progress_context(
        agent,
        session,
        payload,
        answer_text.as_deref(),
        context_engine,
    )
    .await;
    if let Some(session) = session {
        update_pending_delegation(session, payload);
    }
}

/// Publish a synthetic speak progress U* — mirrors Java `handleSyntheticSpeak`
/// (delegates to `RemoteDelegationProgressEventPublisher.publish`).
async fn handle_synthetic_speak(
    agent: Option<&dyn DuplexHostAgent>,
    payload: &RemoteDelegationProgressPayload,
) {
    let Some(host) = agent else {
        return;
    };
    let Some(controller) = host.get_duplex_controller() else {
        return;
    };
    // The publish surface needs the task-scoped session (mirroring Java
    // passing the AgentSessionApi); fall back to the round-scoped
    // TaskScopedAgentSessionApi when available — synthetic progress events
    // normally arrive inside an executing task scope.
    let Some(task_scoped) =
        crate::duplexagent::schema::react_round_context::current_task_scoped_session()
    else {
        return;
    };
    controller.publish_remote_delegation_progress(&task_scoped, payload);
}

/// Mirror Java `RemoteA2aProgressSpeakBridge.forward`: parse the A2A event,
/// skip stale / terminal / out-of-scope stages, then commit MCP progress or
/// publish a synthetic speak.
///
/// `context_engine` mirrors Java `ReactRoundContext.resolveContextEngine(ctx)`
/// (rust extra is JSON-only, so the caller passes the engine it holds).
pub async fn forward(
    event: &Value,
    agent: Option<&dyn DuplexHostAgent>,
    session: Option<&AgentSessionApi>,
    emitter: Option<&AgentStreamEventEmitter>,
    tool_name: &str,
    context_engine: Option<&Arc<Mutex<ContextEngine>>>,
) {
    if !delegation_tool_args_util::is_remote_agent_tool(tool_name) {
        return;
    }
    let sa_session_id = session.map(|s| s.session_id().to_string());
    let Some(payload) = parse_progress_payload(event, tool_name, sa_session_id.as_deref()) else {
        return;
    };
    // Skip stale working after a terminal was already recorded.
    if RemoteDelegationProgressPayload::STAGE_WORKING.eq_ignore_ascii_case(&payload.stage) {
        if let Some(mcp_task_id) = payload.mcp_task_id.as_deref() {
            if lifecycle::is_terminal(mcp_task_id) {
                return;
            }
        }
    }
    if payload.is_terminal() {
        if let Some(mcp_task_id) = payload.mcp_task_id.as_deref() {
            lifecycle::mark_terminal(mcp_task_id, &payload.stage);
        }
    }
    if !should_handle_in_flight_progress(&payload.stage) {
        return;
    }
    if payload.is_mcp_task_progress() {
        handle_mcp_task_commit(agent, session, &payload, emitter, context_engine).await;
    } else {
        handle_synthetic_speak(agent, &payload).await;
    }
}
