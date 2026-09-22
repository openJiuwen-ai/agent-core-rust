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
use crate::duplexagent::schema::progress_query_formatter_resolver::resolve_mcp_formatter;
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
    // Mirrors Java `shouldSkipWorkingProgress`: an intermediate `working`
    // progress round is dropped entirely (no capture / latch / publish) when
    // the host's policy sets `ignore_working_progress`.
    if crate::duplexagent::schema::remote_delegation_progress_payload::RemoteDelegationProgressPayload::STAGE_WORKING
        .eq_ignore_ascii_case(payload.stage())
    {
        let skip = controller
            .host_agent()
            .and_then(|h| h.background_completion_policy())
            .map(|policy| policy.ignores_working_progress())
            .unwrap_or(false);
        if skip {
            log::info!(
                "[MCP-TASK-PROGRESS-DA] skipped working progress (ignore_working_progress), mcpTaskId={}, delegateSessionId={}",
                payload.mcp_task_id().unwrap_or("null"),
                delegate_session.session_id()
            );
            return;
        }
    }
    McpAsyncTaskProgressHolder::capture(payload);
    if payload.is_input_required() {
        latch::register(payload.mcp_task_id(), payload.stage());
    }
    // Resolve the query formatter through the controller's owning host agent
    // (mirrors Java `resolveQueryFormatter(controller)`: card → agent →
    // `ProgressQueryFormatterResolver.resolveMcp`). Rust reaches the host via
    // the weak back-ref the agent binds on init (`DuplexControllerApi::host_agent`);
    // no host (embeddings / mocks) falls back to the Java DEFAULT-equivalent
    // `DefaultMcpAsyncTaskProgressQueryFormatter` inside the resolver.
    let host_arc = controller.host_agent();
    let source = host_arc
        .as_deref()
        .and_then(|host| host.get_progress_query_formatter_source());
    let query_formatter = resolve_mcp_formatter(source);
    controller.publish_mcp_async_task_progress(delegate_session, payload, Some(query_formatter));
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
    use crate::duplexagent::base::duplex_host_agent::DuplexHostAgent;
    use crate::duplexagent::schema::remote_delegation_progress_payload::RemoteDelegationProgressPayload;
    use crate::duplexagent::schema::remote_delegation_progress_query_formatter::RemoteDelegationProgressQueryFormatter;
    use crate::session::agent_session::AgentSessionApi;
    use std::sync::{Arc, Mutex};

    /// Recording `DuplexControllerApi` that captures the published payload.
    struct RecordingController {
        published: Arc<Mutex<Vec<(String, String)>>>, // (session_id, stage)
        /// Host bound by the mock (mirrors `DuplexReActAgent::init`).
        host: Option<Arc<dyn DuplexHostAgent>>,
        /// Recorded formatter query text when a formatter was injected.
        query_texts: Arc<Mutex<Vec<String>>>,
    }

    impl DuplexControllerApi for RecordingController {
        fn host_agent(&self) -> Option<Arc<dyn DuplexHostAgent>> {
            self.host.clone()
        }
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
            query_formatter: Option<&dyn McpAsyncTaskProgressQueryFormatter>,
        ) {
            self.published.lock().unwrap().push((
                session.session_id().to_string(),
                payload.stage().to_string(),
            ));
            let text = match query_formatter {
                Some(f) => f.format(payload),
                None => "(default)".to_string(),
            };
            self.query_texts.lock().unwrap().push(text);
        }
    }

    #[tokio::test]
    #[serial_test::serial(mcp_progress_holder)]
    async fn publish_dispatches_via_controller_and_captures_holder() {
        let published: Arc<Mutex<Vec<(String, String)>>> = Arc::new(Mutex::new(vec![]));
        let ctrl = RecordingController {
            published: published.clone(),
            host: None,
            query_texts: Arc::new(Mutex::new(vec![])),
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
    #[serial_test::serial(mcp_progress_holder)]
    async fn publish_registers_latch_when_input_required() {
        let published: Arc<Mutex<Vec<(String, String)>>> = Arc::new(Mutex::new(vec![]));
        let ctrl = RecordingController {
            published: published.clone(),
            host: None,
            query_texts: Arc::new(Mutex::new(vec![])),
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

    /// Custom MCP progress U* copy — proves the host-injected SPI reaches the
    /// controller instead of `DefaultMcpAsyncTaskProgressQueryFormatter`.
    struct CustomMcpFormatter;
    impl McpAsyncTaskProgressQueryFormatter for CustomMcpFormatter {
        fn format(&self, _payload: &McpAsyncTaskProgressPayload) -> String {
            "CUSTOM-MCP-PROGRESS".to_string()
        }
    }

    struct HostSource;
    impl crate::duplexagent::schema::progress_query_formatter_source::ProgressQueryFormatterSource
        for HostSource
    {
        fn remote_delegation_progress_query_formatter(
            &self,
        ) -> &dyn crate::duplexagent::schema::remote_delegation_progress_query_formatter::RemoteDelegationProgressQueryFormatter
        {
            &crate::duplexagent::schema::remote_delegation_progress_query_formatter::DefaultRemoteDelegationProgressQueryFormatter
        }
        fn mcp_async_task_progress_query_formatter(
            &self,
        ) -> &dyn McpAsyncTaskProgressQueryFormatter {
            &CustomMcpFormatter
        }
    }

    struct HostWithSource {
        ability: crate::single_agent::ability::BaseAbilityManager,
        card: crate::single_agent::agent_card::AgentCard,
        formatter: crate::duplexagent::schema::in_flight_synthetic_ta_formatter::DefaultInFlightPlaceholderFormatter,
        source: HostSource,
        policy: Option<
            crate::duplexagent::react::background_completion_policy::BackgroundCompletionPolicy,
        >,
    }

    impl crate::duplexagent::base::duplex_host_agent::DuplexHostAgent for HostWithSource {
        fn get_duplex_controller(&self) -> Option<&dyn DuplexControllerApi> {
            None
        }
        fn get_ability_manager(&self) -> &dyn crate::single_agent::ability::AbilityManager {
            &self.ability
        }
        fn get_card(&self) -> &crate::single_agent::agent_card::AgentCard {
            &self.card
        }
        fn get_in_flight_placeholder_formatter(
            &self,
        ) -> &dyn crate::duplexagent::schema::in_flight_synthetic_ta_formatter::InFlightPlaceholderFormatter
        {
            &self.formatter
        }
        fn publish_background_completion_as_async_summary(&self) -> bool {
            false
        }
        fn background_completion_policy(
            &self,
        ) -> Option<
            crate::duplexagent::react::background_completion_policy::BackgroundCompletionPolicy,
        > {
            self.policy.clone()
        }
        fn get_progress_query_formatter_source(
            &self,
        ) -> Option<
            &dyn crate::duplexagent::schema::progress_query_formatter_source::ProgressQueryFormatterSource,
        >{
            Some(&self.source)
        }
    }

    #[tokio::test]
    #[serial_test::serial(mcp_progress_holder)]
    async fn publish_resolves_custom_formatter_from_bound_host() {
        let published: Arc<Mutex<Vec<(String, String)>>> = Arc::new(Mutex::new(vec![]));
        let query_texts: Arc<Mutex<Vec<String>>> = Arc::new(Mutex::new(vec![]));
        let host: Arc<dyn DuplexHostAgent> = Arc::new(HostWithSource {
            ability: crate::single_agent::ability::BaseAbilityManager::new(),
            card: crate::single_agent::agent_card::AgentCard::new("host-1", "host", ""),
            formatter: crate::duplexagent::schema::in_flight_synthetic_ta_formatter::DefaultInFlightPlaceholderFormatter,
            source: HostSource,
            policy: None,
        });
        let ctrl = RecordingController {
            published: published.clone(),
            host: Some(host),
            query_texts: query_texts.clone(),
        };
        let session = Arc::new(TaskScopedAgentSessionApi::from_inner(Arc::new(
            AgentSessionApi::with_id(Some("delegate-sid-3")),
        )));
        let payload = McpAsyncTaskProgressPayload::builder()
            .stage("working")
            .mcp_task_id(Some("mcp-3".to_string()))
            .build()
            .unwrap();
        publish(&ctrl, &session, &payload);

        // The host-injected custom formatter drove the query text (not the
        // default MCP progress copy).
        let texts = query_texts.lock().unwrap();
        assert_eq!(texts.len(), 1);
        assert_eq!(texts[0], "CUSTOM-MCP-PROGRESS");
        drop(texts);
        McpAsyncTaskProgressHolder::clear("mcp-3");
    }

    /// `ignore_working_progress` policy on the bound host drops a `working`
    /// round before capture/latch/publish (mirrors Java shouldSkipWorkingProgress).
    #[tokio::test]
    #[serial_test::serial(mcp_progress_holder)]
    async fn publish_skips_working_when_host_policy_ignores_it() {
        let published: Arc<Mutex<Vec<(String, String)>>> = Arc::new(Mutex::new(vec![]));
        let query_texts: Arc<Mutex<Vec<String>>> = Arc::new(Mutex::new(vec![]));
        let ignore_policy = crate::duplexagent::react::background_completion_policy::BackgroundCompletionPolicy::builder()
            .ignore_working_progress(true)
            .build();
        let host: Arc<dyn DuplexHostAgent> = Arc::new(HostWithSource {
            ability: crate::single_agent::ability::BaseAbilityManager::new(),
            card: crate::single_agent::agent_card::AgentCard::new("host-2", "host", ""),
            formatter: crate::duplexagent::schema::in_flight_synthetic_ta_formatter::DefaultInFlightPlaceholderFormatter,
            source: HostSource,
            policy: Some(ignore_policy),
        });
        let ctrl = RecordingController {
            published: published.clone(),
            host: Some(host),
            query_texts: query_texts.clone(),
        };
        let session = Arc::new(TaskScopedAgentSessionApi::from_inner(Arc::new(
            AgentSessionApi::with_id(Some("delegate-sid-w")),
        )));
        let payload = McpAsyncTaskProgressPayload::builder()
            .stage(RemoteDelegationProgressPayload::STAGE_WORKING)
            .mcp_task_id(Some("mcp-w".to_string()))
            .build()
            .unwrap();
        publish(&ctrl, &session, &payload);
        assert!(published.lock().unwrap().is_empty());
        assert!(query_texts.lock().unwrap().is_empty());
        assert!(McpAsyncTaskProgressHolder::peek("mcp-w").is_none());
    }
}
