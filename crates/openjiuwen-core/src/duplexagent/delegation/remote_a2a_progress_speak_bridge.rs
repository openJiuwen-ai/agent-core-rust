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
use crate::duplexagent::delegation::background_delegation_result_publisher::BackgroundDelegationResultPublisher;
use crate::duplexagent::delegation::delegation_tool_args_util;
use crate::duplexagent::delegation::pending_remote_delegation::PendingRemoteDelegation;
use crate::duplexagent::delegation::pending_remote_delegation_store::PendingRemoteDelegationStore;
use crate::duplexagent::delegation::remote_a2a_progress_event_parser::{
    parse_progress_payload, should_handle_in_flight_progress,
};
use crate::duplexagent::delegation::remote_delegation_mcp_task_lifecycle_registry as lifecycle;
use crate::duplexagent::delegation::remote_delegation_progress_event_publisher::{
    progress_task_ref, publish, publish_async_progress,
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
    // `ContextEngine::get_context` returns a stored value by reference and we
    // deliberately clone it before the async commit. Java mutates its shared
    // ModelContext object in place; Rust must write the committed clone back
    // explicitly or the U/A pair disappears when this function returns.
    engine.update_context(session.session_id(), shared);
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
    log::info!(
        "[REMOTE-A2A-PROGRESS] committed mcp stage={}, mcpTaskId={}, a2aTaskId={}, toolName={}",
        payload.stage,
        payload.mcp_task_id.as_deref().unwrap_or("null"),
        payload.a2a_task_id.as_deref().unwrap_or("null"),
        payload.tool_name.as_deref().unwrap_or("")
    );
}

/// Publish a synthetic speak progress U* — mirrors Java `handleSyntheticSpeak`
/// (delegates to `RemoteDelegationProgressEventPublisher.publish`).
fn handle_synthetic_speak(
    agent: Option<&dyn DuplexHostAgent>,
    session: Option<&AgentSessionApi>,
    payload: &RemoteDelegationProgressPayload,
) {
    publish(agent, session, payload);
    log::info!(
        "[REMOTE-A2A-PROGRESS] published speak stage={}, mcpTaskId={}, toolName={}",
        payload.stage,
        payload.mcp_task_id.as_deref().unwrap_or("null"),
        payload.tool_name.as_deref().unwrap_or("")
    );
}

/// Superseded MCP task closes its original deferred A2A with
/// `result_type=answer`. Mirror in-flight `delegation_progress` handling:
/// async UI + shared U/A commit + pending cleanup. Mirrors Java
/// `RemoteA2aProgressSpeakBridge.handleTerminalMcpCancelledFromToolResult`.
///
/// Java resolves the sink / context engine from `ctx`; rust takes the
/// already-collapsed `agent` (sink resolution via the host) and lets the
/// caller pass the context engine it holds (`None` skips the U/A commit —
/// matching the existing `forward` seam where the rust thin shell has no
/// engine to give).
pub async fn handle_terminal_mcp_cancelled_from_tool_result(
    agent: Option<&dyn DuplexHostAgent>,
    session: &AgentSessionApi,
    tool_result: &Value,
    tool_name: &str,
    call_id: &str,
    context_engine: Option<&Arc<Mutex<ContextEngine>>>,
) {
    if !BackgroundDelegationResultPublisher::is_mcp_cancelled_tool_result(tool_result) {
        return;
    }
    let Some(payload) =
        build_cancelled_payload_from_tool_result(session, tool_result, tool_name, call_id)
    else {
        return;
    };
    if let Some(mcp_task_id) = payload.mcp_task_id.as_deref() {
        lifecycle::mark_terminal(mcp_task_id, &payload.stage);
    }
    handle_mcp_task_commit(agent, Some(session), &payload, None, context_engine).await;
}

/// Build the cancelled `RemoteDelegationProgressPayload` from a merged tool
/// result. Mirrors Java `buildCancelledPayloadFromToolResult` (`output`
/// message + `_meta.mcp_task_id` required; `a2a_task_id` from
/// `_meta.a2a_task_id` or top-level `task_id`).
fn build_cancelled_payload_from_tool_result(
    session: &AgentSessionApi,
    tool_result: &Value,
    tool_name: &str,
    call_id: &str,
) -> Option<RemoteDelegationProgressPayload> {
    let message = BackgroundDelegationResultPublisher::extract_tool_result_message(tool_result);
    if message.trim().is_empty() {
        return None;
    }
    let mcp_task_id =
        BackgroundDelegationResultPublisher::read_meta_string(tool_result, "mcp_task_id")?;
    let a2a_task_id = first_non_blank(
        BackgroundDelegationResultPublisher::read_meta_string(tool_result, "a2a_task_id"),
        string_or_null(tool_result.get("task_id")),
    );
    Some(RemoteDelegationProgressPayload {
        sa_session_id: session.session_id().to_string(),
        stage: RemoteDelegationProgressPayload::STAGE_CANCELLED.to_string(),
        message: Some(message),
        tool_name: Some(tool_name.to_string()),
        mcp_task_id: Some(mcp_task_id),
        correlation_id: None,
        a2a_task_id,
        call_id: Some(call_id.to_string()),
    })
}

/// Mirrors Java `firstNonBlank` (varargs collapsed to the two call-site args).
fn first_non_blank(a: Option<String>, b: Option<String>) -> Option<String> {
    a.into_iter()
        .chain(b)
        .map(|v| v.trim().to_string())
        .find(|v| !v.is_empty())
}

/// Mirrors Java `stringOrNull`: `String.valueOf(value).trim()`, blank -> null.
fn string_or_null(value: Option<&Value>) -> Option<String> {
    let s = match value? {
        Value::Null => return None,
        Value::String(s) => s.clone(),
        other => other.to_string(),
    };
    let trimmed = s.trim();
    if trimmed.is_empty() {
        None
    } else {
        Some(trimmed.to_string())
    }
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
                log::info!(
                    "[REMOTE-A2A-PROGRESS] skip stale working sessionId={}, mcpTaskId={}",
                    payload.sa_session_id,
                    payload.mcp_task_id.as_deref().unwrap_or("null")
                );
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
        if RemoteDelegationProgressPayload::STAGE_COMPLETED.eq_ignore_ascii_case(&payload.stage)
            || RemoteDelegationProgressPayload::STAGE_FAILED.eq_ignore_ascii_case(&payload.stage)
        {
            log::info!(
                "[REMOTE-A2A-PROGRESS] skip terminal in-flight; answer via tool return, stage={}, mcpTaskId={}",
                payload.stage,
                payload.mcp_task_id.as_deref().unwrap_or("null")
            );
        }
        return;
    }
    // Java `forward`: the SA session must be present before any commit
    // (lifecycle marking above still ran).
    let Some(session) = session else {
        return;
    };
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
        handle_mcp_task_commit(agent, Some(session), &payload, emitter, context_engine).await;
    } else {
        handle_synthetic_speak(agent, Some(session), &payload);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::context_engine::context_engine_config::ContextEngineConfig;
    use serde_json::json;

    #[tokio::test]
    async fn cancelled_tool_result_persists_synthetic_ua_pair() {
        let session_id = format!("cancel-progress-{}", std::process::id());
        let session = AgentSessionApi::with_id(Some(&session_id));
        let mut engine = ContextEngine::new(ContextEngineConfig::default());
        engine.create_context(&session_id);
        let engine = Arc::new(Mutex::new(engine));

        handle_terminal_mcp_cancelled_from_tool_result(
            None,
            &session,
            &json!({
                "_meta": {
                    "stage": "cancelled",
                    "mcp_task_id": format!("mcp-cancel-{}", std::process::id()),
                    "a2a_task_id": "a2a-cancel-1"
                },
                "output": "旧媒体任务已被新请求取代"
            }),
            "media-agent",
            "call-1",
            Some(&engine),
        )
        .await;

        let engine = engine.lock().await;
        let messages = engine
            .get_context(&session_id)
            .expect("shared context exists")
            .get_messages();
        assert_eq!(messages.len(), 2);
        assert_eq!(messages[0].role, "user");
        assert!(messages[0]
            .content_str()
            .contains("远程委派进度通知：media-agent"));
        assert_eq!(messages[1].role, "assistant");
        assert_eq!(messages[1].content_str(), "旧媒体任务已被新请求取代");
    }
}
