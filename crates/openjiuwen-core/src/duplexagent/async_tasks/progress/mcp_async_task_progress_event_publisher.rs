//! Publishes a synthetic `InputEvent` for delegated MCP async task progress on
//! the DA delegate session. Mirrors Java `McpAsyncTaskProgressEventPublisher`
//! (final class with static methods -> unit struct with associated functions,
//! matching `McpAsyncTaskProgressHolder`).
//!
//! Java takes a `Controller` and downcasts to `DuplexControllerApi` (warning +
//! no-op if not a duplex controller); the rust [`DuplexController`] is a
//! standalone struct (not a `Controller` subtype), so the `instanceof`
//! downcast collapses - this takes `&dyn DuplexControllerApi` directly (already
//! resolved by the caller), matching the `BackgroundDelegationEventPublisher`
//! pattern. Java null-guards `controller`/`delegateSession`/`payload`; rust refs
//! are non-null by construction, so the guard collapses.

use crate::duplexagent::async_tasks::api::mcp_async_task_progress_payload::McpAsyncTaskProgressPayload;
use crate::duplexagent::async_tasks::progress::mcp_async_task_progress_delivery_latch as latch;
use crate::duplexagent::async_tasks::progress::mcp_async_task_progress_holder::McpAsyncTaskProgressHolder;
use crate::duplexagent::base::duplex_controller_api::DuplexControllerApi;
use crate::session::agent_session::TaskScopedAgentSessionApi;
use std::sync::Arc;

/// Mirrors Java `publish(Controller, AgentSessionApi, McpAsyncTaskProgressPayload)`:
/// capture the payload in the holder, register a delivery latch when the stage
/// requires user input, then publish a synthetic progress `InputEvent` via the
/// duplex controller API.
pub fn publish(
    controller: &dyn DuplexControllerApi,
    delegate_session: &Arc<TaskScopedAgentSessionApi>,
    payload: &McpAsyncTaskProgressPayload,
) {
    McpAsyncTaskProgressHolder::capture(payload);
    if payload.is_input_required() {
        latch::register(payload.mcp_task_id(), payload.stage());
    }
    // Java resolves the query formatter via the controller's card → agent →
// `resolveMcp` and passes it in; the rust `publish` surface has no agent/card
// reference (only the `&dyn DuplexControllerApi`), so it passes `None` — the
// controller falls back to `DefaultMcpAsyncTaskProgressQueryFormatter`
// (equivalent to Java's DEFAULT when the agent lookup fails).
    controller.publish_mcp_async_task_progress(delegate_session, payload, None);
    log::info!(
        "[MCP-TASK-PROGRESS-DA] published stage={}, mcpTaskId={}, delegateSessionId={}",
        payload.stage(),
        payload.mcp_task_id().unwrap_or("?"),
        delegate_session.session_id()
    );
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::controller::config::ControllerConfig;
    use crate::duplexagent::async_tasks::api::mcp_async_task_progress_query_formatter::McpAsyncTaskProgressQueryFormatter;
    use crate::duplexagent::base::duplex_controller_config::DuplexControllerConfig;
    use crate::duplexagent::schema::remote_delegation_progress_payload::RemoteDelegationProgressPayload;
use crate::duplexagent::schema::remote_delegation_progress_query_formatter::RemoteDelegationProgressQueryFormatter;
    use crate::session::agent_session::AgentSessionApi;
    use std::sync::{Arc, Mutex};

    /// Recording `DuplexControllerApi` that captures the published payload.
    struct RecordingController {
        published: Arc<Mutex<Vec<(String, String)>>>, // (session_id, stage)
    }

    impl DuplexControllerApi for RecordingController {
        fn config(&self) -> DuplexControllerConfig {
            static C: std::sync::OnceLock<DuplexControllerConfig> = std::sync::OnceLock::new();
            C.get_or_init(|| DuplexControllerConfig::new(ControllerConfig::default()))
                .clone()
        }
        fn publish_background_delegation_complete(
            &self,
            _session: &Arc<TaskScopedAgentSessionApi>,
            _payload: &crate::duplexagent::schema::background_delegation_completion_payload::BackgroundDelegationCompletionPayload,
            _query_formatter: Option<
                &dyn crate::duplexagent::schema::background_completion_query_formatter::BackgroundCompletionQueryFormatter,
            >,
        ) {
        }
        fn publish_remote_delegation_progress(
            &self,
            _session: &Arc<TaskScopedAgentSessionApi>,
            _payload: &RemoteDelegationProgressPayload,
            _query_formatter: Option<
                &dyn crate::duplexagent::schema::remote_delegation_progress_query_formatter::RemoteDelegationProgressQueryFormatter,
            >,
        ) {
        }
        fn publish_mcp_async_task_progress(
            &self,
            session: &Arc<TaskScopedAgentSessionApi>,
            payload: &McpAsyncTaskProgressPayload,
            _query_formatter: Option<&dyn McpAsyncTaskProgressQueryFormatter>,
        ) {
            self.published.lock().unwrap().push((
                session.session_id().to_string(),
                payload.stage().to_string(),
            ));
        }
    }

    #[tokio::test]
    async fn publish_dispatches_via_controller_and_captures_holder() {
        let published: Arc<Mutex<Vec<(String, String)>>> = Arc::new(Mutex::new(vec![]));
        let ctrl = RecordingController {
            published: published.clone(),
        };
        let session = Arc::new(TaskScopedAgentSessionApi::from_inner(Arc::new(
            AgentSessionApi::with_id(Some("delegate-sid")),
        )));
        let payload = McpAsyncTaskProgressPayload::builder()
            .stage("working")
            .mcp_task_id(Some("mcp-1".to_string()))
            .build()
            .unwrap();
        publish(&ctrl, &session, &payload);

        // The controller's publish_mcp_async_task_progress was called.
        let p = published.lock().unwrap();
        assert_eq!(p.len(), 1);
        assert_eq!(p[0], ("delegate-sid".to_string(), "working".to_string()));
        drop(p);
        // Holder captured the payload (peek by mcp_task_id).
        assert!(McpAsyncTaskProgressHolder::peek("mcp-1").is_some());
        McpAsyncTaskProgressHolder::clear("mcp-1");
    }

    #[tokio::test]
    async fn publish_registers_latch_when_input_required() {
        let published: Arc<Mutex<Vec<(String, String)>>> = Arc::new(Mutex::new(vec![]));
        let ctrl = RecordingController {
            published: published.clone(),
        };
        let session = Arc::new(TaskScopedAgentSessionApi::from_inner(Arc::new(
            AgentSessionApi::with_id(Some("delegate-sid-2")),
        )));
        let payload = McpAsyncTaskProgressPayload::builder()
            .stage(RemoteDelegationProgressPayload::STAGE_INPUT_REQUIRED)
            .mcp_task_id(Some("mcp-2".to_string()))
            .build()
            .unwrap();
        publish(&ctrl, &session, &payload);
        // publish registered a latch for (mcp-2, input_required); a concurrent
        // complete releases it and await_latch observes the release (proves the
        // latch exists - a missing latch would return false immediately).
        tokio::spawn(async move {
            tokio::time::sleep(std::time::Duration::from_millis(20)).await;
            latch::complete(
                Some("mcp-2"),
                RemoteDelegationProgressPayload::STAGE_INPUT_REQUIRED,
            );
        });
        let released = latch::await_latch(
            Some("mcp-2"),
            RemoteDelegationProgressPayload::STAGE_INPUT_REQUIRED,
            1000,
        )
        .await;
        assert!(released);
        McpAsyncTaskProgressHolder::clear("mcp-2");
    }
}
