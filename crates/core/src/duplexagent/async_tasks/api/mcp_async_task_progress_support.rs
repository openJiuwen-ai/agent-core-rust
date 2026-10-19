//! Layer B helpers for resolving and settling MCP async task progress payloads.
//! Mirrors Java `McpAsyncTaskProgressSupport`.

use crate::duplexagent::async_tasks::api::mcp_async_task_progress_payload::McpAsyncTaskProgressPayload;
use crate::duplexagent::async_tasks::progress::{
    mcp_async_task_progress_delivery_latch, McpAsyncTaskProgressHolder,
};
use crate::duplexagent::schema::react_round_context;
use crate::duplexagent::schema::remote_delegation_progress_payload::RemoteDelegationProgressPayload;

/// Resolves the progress payload for a background completion round.
/// Prefers the task-bound payload on [`react_round_context`]; falls back to the
/// holder cache via destructive `poll`, then non-destructive `peek` (BBP parity).
pub fn resolve_progress_payload(mcp_task_id: Option<&str>) -> Option<McpAsyncTaskProgressPayload> {
    if let Some(payload) = react_round_context::get_mcp_async_task_progress_payload() {
        return Some(payload);
    }
    let Some(id) = mcp_task_id.filter(|id| !id.trim().is_empty()) else {
        return None;
    };
    McpAsyncTaskProgressHolder::poll(id).or_else(|| McpAsyncTaskProgressHolder::peek(id))
}

/// Cleans up holder state and releases delivery latches after A2A settle.
pub fn after_progress_settled(mcp_task_id: Option<&str>, stage: &str) {
    if let Some(id) = mcp_task_id.filter(|s| !s.trim().is_empty()) {
        McpAsyncTaskProgressHolder::clear(id);
    }
    if stage.eq_ignore_ascii_case(RemoteDelegationProgressPayload::STAGE_INPUT_REQUIRED) {
        if let Some(id) = mcp_task_id.filter(|s| !s.trim().is_empty()) {
            mcp_async_task_progress_delivery_latch::complete(Some(id), stage);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn unique_id(label: &str) -> String {
        static COUNTER: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);
        format!(
            "{label}-{}",
            COUNTER.fetch_add(1, std::sync::atomic::Ordering::SeqCst)
        )
    }

    #[tokio::test]
    #[serial_test::serial(mcp_progress_holder)]
    async fn resolve_prefers_round_tls_over_holder() {
        let id = unique_id("tls");
        let tls_payload = McpAsyncTaskProgressPayload::builder()
            .stage("working")
            .mcp_task_id(Some(id.clone()))
            .message(Some("from-tls".to_string()))
            .build()
            .unwrap();
        react_round_context::bind_task_scope(Some(id.clone()), async {
            react_round_context::bind_mcp_async_task_progress_payload(Some(tls_payload.clone()));
            McpAsyncTaskProgressHolder::capture(
                &McpAsyncTaskProgressPayload::builder()
                    .stage("working")
                    .mcp_task_id(Some(id.clone()))
                    .message(Some("from-holder".to_string()))
                    .build()
                    .unwrap(),
            );
            let resolved = resolve_progress_payload(Some(&id)).unwrap();
            assert_eq!(resolved.message().as_deref(), Some("from-tls"));
        })
        .await;
        McpAsyncTaskProgressHolder::clear(&id);
    }

    #[tokio::test]
    #[serial_test::serial(mcp_progress_holder)]
    async fn resolve_polls_holder_when_tls_empty() {
        let id = unique_id("poll");
        react_round_context::bind_task_scope(Some(id.clone()), async {
            react_round_context::bind_mcp_async_task_progress_payload(None);
            McpAsyncTaskProgressHolder::capture(
                &McpAsyncTaskProgressPayload::builder()
                    .stage("input_required")
                    .mcp_task_id(Some(id.clone()))
                    .build()
                    .unwrap(),
            );
            let resolved = resolve_progress_payload(Some(&id)).unwrap();
            assert_eq!(resolved.stage(), "input_required");
            assert!(McpAsyncTaskProgressHolder::peek(&id).is_none());
        })
        .await;
    }

    #[tokio::test]
    #[serial_test::serial(mcp_progress_holder)]
    async fn after_settled_clears_holder_and_releases_input_required_latch() {
        let id = unique_id("latch");
        McpAsyncTaskProgressHolder::capture(
            &McpAsyncTaskProgressPayload::builder()
                .stage("input_required")
                .mcp_task_id(Some(id.clone()))
                .build()
                .unwrap(),
        );
        mcp_async_task_progress_delivery_latch::register(Some(&id), "input_required");
        after_progress_settled(Some(&id), "input_required");
        assert!(McpAsyncTaskProgressHolder::peek(&id).is_none());
        let released =
            mcp_async_task_progress_delivery_latch::await_latch(Some(&id), "input_required", 50)
                .await;
        assert!(!released);
    }
}
