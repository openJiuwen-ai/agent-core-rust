//! Remote-delegation progress event publisher — mirrors Java
//! `RemoteDelegationProgressEventPublisher`.
//!
//! Static helpers: resolve the host's MCP async-task result sink and publish a
//! [`RemoteDelegationProgressPayload`] to it (the SA-side async SSE channel),
//! plus a `progress_task_ref` helper for the commit task ref. Consumed by
//! [`remote_a2a_progress_speak_bridge`].

use std::sync::Arc;

use serde_json::Value;

use crate::duplexagent::base::DuplexHostAgent;
use crate::duplexagent::schema::remote_delegation_progress_payload::RemoteDelegationProgressPayload;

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
