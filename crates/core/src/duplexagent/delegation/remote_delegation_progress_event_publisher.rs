//! Remote-delegation progress event publisher — mirrors Java
//! `RemoteDelegationProgressEventPublisher`.
//!
//! Static helpers: publish a synthetic `remote_delegation_progress` speak via
//! the host's duplex controller (mirrors Java `publish`), resolve the host's
//! MCP async-task result sink and publish a [`RemoteDelegationProgressPayload`]
//! to it (the SA-side async SSE channel, mirrors Java `publishAsyncProgress`),
//! plus a `progress_task_ref` helper for the commit task ref. Consumed by
//! [`remote_a2a_progress_speak_bridge`].

use std::sync::Arc;

use serde_json::Value;

use crate::duplexagent::base::DuplexHostAgent;
use crate::duplexagent::schema::remote_delegation_progress_payload::RemoteDelegationProgressPayload;
use crate::session::agent_session::AgentSessionApi;

/// Publish a synthetic progress speak through the host's duplex controller —
/// mirrors Java `RemoteDelegationProgressEventPublisher.publish`.
///
/// Java passes the ctx `AgentSessionApi` into
/// `controller.publishRemoteDelegationProgress`; the rust controller surface
/// is narrowed to the task-scoped façade, so the publish resolves the
/// current task-scoped session (rust adaptation, the ctx session is not
/// crossable at the JNI / direct-executor seams).
pub(crate) fn publish(
    agent: Option<&dyn DuplexHostAgent>,
    session: Option<&AgentSessionApi>,
    payload: &RemoteDelegationProgressPayload,
) {
    // Java `publish`: session == null || payload == null -> return.
    if session.is_none() {
        return;
    }
    // Java `resolveDuplexController(agent)` -> null -> warn + return.
    let Some(host) = agent else {
        log::warn!(
            "Remote delegation progress not published: host agent has no DuplexControllerApi"
        );
        return;
    };
    let Some(controller) = host.get_duplex_controller() else {
        log::warn!(
            "Remote delegation progress not published: host agent has no DuplexControllerApi"
        );
        return;
    };
    let Some(task_scoped) =
        crate::duplexagent::schema::react_round_context::current_task_scoped_session()
    else {
        return;
    };
    let source = host.get_progress_query_formatter_source();
    let formatter =
        crate::duplexagent::schema::progress_query_formatter_resolver::resolve_remote_formatter(
            source,
        );
    controller.publish_remote_delegation_progress(&task_scoped, payload, Some(formatter));
    log::info!(
        "[REMOTE-A2A-PROGRESS] routed synthetic progress speak sessionId={}, stage={}, mcpTaskId={}, toolName={}",
        payload.sa_session_id,
        payload.stage,
        payload.mcp_task_id.as_deref().unwrap_or("null"),
        payload.tool_name.as_deref().unwrap_or("")
    );
}

/// Resolve the MCP async-task result sink from the host — mirrors Java
/// `RemoteA2aProgressSpeakBridge.resolveAsyncTaskSink`
/// (the Java publisher's `resolveDuplexController` resolves the controller, then
/// the sink; rust resolves the sink directly via the host surface).
pub(crate) fn resolve_async_task_sink(
    agent: Option<&dyn DuplexHostAgent>,
) -> Option<Arc<dyn crate::duplexagent::async_tasks::api::mcp_async_task_result_sink::McpAsyncTaskResultSink>>
{
    agent.and_then(|host| host.get_mcp_async_task_result_sink())
}

/// Publish progress to the async sink — mirrors Java `publishAsyncProgress`.
pub(crate) fn publish_async_progress(
    agent: Option<&dyn DuplexHostAgent>,
    payload: &RemoteDelegationProgressPayload,
) {
    let Some(sink) = resolve_async_task_sink(agent) else {
        return;
    };
    if payload.sa_session_id.trim().is_empty() {
        return;
    }
    sink.publish(&payload.sa_session_id, Value::Object(payload.to_progress_map()));
}

pub(crate) fn progress_task_ref(payload: &RemoteDelegationProgressPayload) -> String {
    match payload.mcp_task_id.as_deref().filter(|s| !s.trim().is_empty()) {
        Some(id) => format!("progress-{}", id),
        None => format!("progress-{}", payload.stage),
    }
}
