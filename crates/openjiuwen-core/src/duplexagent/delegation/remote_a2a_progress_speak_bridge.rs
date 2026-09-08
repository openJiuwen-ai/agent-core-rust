//! Mid-flight remote-delegation progress speak / commit bridge.
//!
//! Mirrors Java `RemoteA2aProgressSpeakBridge` (extension): A2A stream events
//! carrying `delegation_progress` metadata are forwarded to the SA speak /
//! context-commit path so mid-flight progress U* reaches the user + shared
//! history (Java `RemoteA2aToolExecutor.execute`'s event callback calls this;
//! the rust side exposes the same entry for the A2A event seam).
//!
//! The event parser / sink publisher are kept as their own modules mirroring
//! the Java split — [`remote_a2a_progress_event_parser`] and
//! [`remote_delegation_progress_event_publisher`] — so the file tree stays
//! one rust file per Java class.

use std::sync::Arc;

use serde_json::Value;
use tokio::sync::Mutex;

use crate::context_engine::engine::ContextEngine;
use crate::duplexagent::base::DuplexHostAgent;
use crate::duplexagent::delegation::delegation_tool_args_util;
use crate::duplexagent::delegation::pending_remote_delegation::PendingRemoteDelegation;
use crate::duplexagent::delegation::pending_remote_delegation_store::PendingRemoteDelegationStore;
use crate::duplexagent::delegation::remote_a2a_progress_event_parser::{
    parse_progress_payload, should_handle_in_flight_progress,
};
use crate::duplexagent::delegation::remote_delegation_mcp_task_lifecycle_registry as lifecycle;
use crate::duplexagent::delegation::remote_delegation_progress_event_publisher::{
    progress_task_ref, publish_async_progress,
};
use crate::duplexagent::schema::progress_query_formatter_resolver::resolve_remote_formatter;
use crate::duplexagent::schema::remote_delegation_progress_payload::RemoteDelegationProgressPayload;
use crate::duplexagent::stream::agent_stream_event_emitter::AgentStreamEventEmitter;
use crate::foundation::llm::message::BaseMessage;
use crate::session::agent_session::AgentSessionApi;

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
    // Resolve the custom query formatter from the host (if any) and thread it
    // through the publish — mirrors Java `RemoteDelegationProgressEventPublisher`
    // calling `ProgressQueryFormatterResolver.resolveRemote(agent)`.
    let source = host.get_progress_query_formatter_source();
    let formatter =
        crate::duplexagent::schema::progress_query_formatter_resolver::resolve_remote_formatter(
            source,
        );
    controller.publish_remote_delegation_progress(&task_scoped, payload, Some(formatter));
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
        // Mirrors Java `forward` lines 104-113: a `working` MCP-task round is
        // dropped when the policy sets `ignore_working_progress` (java resolves
        // the policy by the remote agent id via the resource manager; rust
        // resolves the host's policy — the demo config source in both modes).
        if crate::duplexagent::schema::remote_delegation_progress_payload::RemoteDelegationProgressPayload::STAGE_WORKING
            .eq_ignore_ascii_case(&payload.stage)
            && agent
                .and_then(|h| h.background_completion_policy())
                .map(|policy| policy.ignores_working_progress())
                .unwrap_or(false)
        {
            log::info!(
                "[REMOTE-A2A-PROGRESS] skip working (ignore_working_progress), sessionId={}, mcpTaskId={}, toolName={}",
                payload.sa_session_id,
                payload.mcp_task_id.as_deref().unwrap_or("null"),
                payload.tool_name.as_deref().unwrap_or("")
            );
            return;
        }
        handle_mcp_task_commit(agent, session, &payload, emitter, context_engine).await;
    } else {
        handle_synthetic_speak(agent, &payload).await;
    }
}
