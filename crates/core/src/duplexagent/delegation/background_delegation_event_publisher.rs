//! Framework-internal publisher that resolves the host agent's
//! `DuplexControllerApi` and publishes a synthetic `InputEvent` for a completed
//! background delegation. Mirrors Java
//! `com.openjiuwen.core.duplexagent.delegation.BackgroundDelegationEventPublisher`.
//!
//! Intentionally avoids a compile-time dependency on `react.*`: formatter
//! resolution uses the `DuplexHostAgent` trait; controller resolution uses
//! `DuplexHostAgent::get_duplex_controller`. Framework-internal - application
//! code must use `DuplexDelegationSession::publish_background_completion`
//! (not yet sunk).
//!
//! Java's `publish` is a synchronous `void` (it only enqueues the synthetic
//! `InputEvent`; the handler runs later on the scheduler thread), so the rust
//! port is synchronous too.

use serde_json::{Map, Value};

use crate::duplexagent::base::duplex_controller_api::DuplexControllerApi;
use crate::duplexagent::base::duplex_controller_config::DuplexControllerConfig;
use crate::duplexagent::base::duplex_controller_config_support;
use crate::duplexagent::base::duplex_host_agent::DuplexHostAgent;
use crate::duplexagent::schema::background_completion_query_formatter::BackgroundCompletionQueryFormatter;
use crate::duplexagent::schema::background_delegation_completion_payload::BackgroundDelegationCompletionPayload;
use crate::duplexagent::schema::background_delegation_handoff::BackgroundDelegationHandoff;
use crate::session::agent_session::{AgentSessionApi, TaskScopedAgentSessionApi};
use std::sync::Arc;

/// Rust port of Java `BackgroundDelegationEventPublisher` (a final class of
/// static methods -> a unit struct of associated functions, for call-site
/// parity with `BackgroundDelegationEventPublisher::publish(...)`).
pub struct BackgroundDelegationEventPublisher;

impl BackgroundDelegationEventPublisher {
    /// Publish a synthetic `InputEvent` through the host agent's
    /// `DuplexControllerApi`. Mirrors java `publish(Object, AgentSessionApi, payload)`.
    ///
    /// `agent` is the already-downcast duplex host (java receives the raw
    /// `Object agent` and `instanceof`-checks it; rust downcasts via
    /// `AgentRef::as_duplex_host_agent` at the call site).
    ///
    /// Until a `DuplexControllerApi` impl exists, `resolve_duplex_controller`
    /// returns `None` and this logs the java-faithful "no controller" warning
    /// and returns - a strict improvement over the prior deferred no-op log.
    pub fn publish(
        agent: Option<&dyn DuplexHostAgent>,
        session: &Arc<TaskScopedAgentSessionApi>,
        payload: Option<&BackgroundDelegationCompletionPayload>,
    ) {
        let Some(payload) = payload else {
            return;
        };
        let Some(controller) = Self::resolve_duplex_controller(agent) else {
            log::warn!(
                "Background delegation completion not published: \
                 host agent has no DuplexControllerApi"
            );
            return;
        };
        let cfg = controller.config();
        if !Self::is_enabled(Some(&cfg)) {
            return;
        }
        let formatter = Self::resolve_query_formatter(agent);
        controller.publish_background_delegation_complete(session, payload, formatter);
    }

    /// Whether background-completion event publishing is enabled for a config.
    /// Mirrors java `isEnabled(ControllerConfig)` (which `asDuplex`-downcasts).
    pub fn is_enabled(config: Option<&DuplexControllerConfig>) -> bool {
        duplex_controller_config_support::is_background_completion_event_enabled(config)
    }

    /// Deprecated handoff force-finish result. Java's
    /// `BackgroundDelegationEventPublisher.handoffForceFinishResult()` was
    /// removed when the canonical result moved to
    /// `BackgroundDelegationHandoff.forceFinishResult()` — keep this alias for
    /// older rust call sites.
    #[deprecated(note = "use BackgroundDelegationHandoff::force_finish_result()")]
    pub fn handoff_force_finish_result() -> Map<String, Value> {
        BackgroundDelegationHandoff::force_finish_result()
    }

    /// Resolve the host's duplex controller. Mirrors java
    /// `resolveDuplexController(Object)`.
    ///
    /// **Deferred branch**: java also handles `agent instanceof ControllerAgent`
    /// (a non-duplex `ControllerAgent` whose wrapped `Controller` might still be
    /// a `DuplexControllerApi`). No rust caller passes a `ControllerAgent` as
    /// the ReactLoop agent (`ControllerAgent` does not implement `AgentRef`),
    /// so that branch is sunk when a caller exists - per the project's
    /// "sink only existing capabilities with a consumer" rule.
    fn resolve_duplex_controller(
        agent: Option<&dyn DuplexHostAgent>,
    ) -> Option<&dyn DuplexControllerApi> {
        agent.and_then(|host| host.get_duplex_controller())
    }

    /// Resolve the query formatter for the synthetic event. Mirrors java
    /// `resolveQueryFormatter(Object)` / `resolveFormatterSource(Object)`.
    ///
    /// Java checks `agent instanceof BackgroundCompletionQueryFormatterSource`
    /// then reflectively `agent.getRuntimeConfig()`. Rust collapses the
    /// reflection into `DuplexHostAgent::background_completion_query_formatter`
    /// (default `None` -> the controller uses
    /// `DefaultBackgroundCompletionQueryFormatter`).
    fn resolve_query_formatter(
        agent: Option<&dyn DuplexHostAgent>,
    ) -> Option<&dyn BackgroundCompletionQueryFormatter> {
        agent.and_then(|host| host.background_completion_query_formatter())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::duplexagent::async_tasks::api::mcp_async_task_progress_payload::McpAsyncTaskProgressPayload;
    use crate::duplexagent::async_tasks::api::mcp_async_task_progress_query_formatter::McpAsyncTaskProgressQueryFormatter;
    use crate::duplexagent::schema::background_completion_query_formatter::DefaultBackgroundCompletionQueryFormatter;
    use crate::duplexagent::schema::remote_delegation_progress_payload::RemoteDelegationProgressPayload;
    use crate::duplexagent::schema::remote_delegation_progress_query_formatter::RemoteDelegationProgressQueryFormatter;
    use crate::duplexagent::schema::synthetic_ta_content::{
        DefaultInFlightPlaceholderFormatter, InFlightPlaceholderFormatter,
    };
    use crate::single_agent::ability::{AbilityManager, BaseAbilityManager};
    use crate::single_agent::agent_card::AgentCard;
    use std::sync::{Arc, Mutex};

    /// Recording mock controller. Flip `enable_background_completion_event` on
    /// its config to capture a publish.
    struct MockController {
        config: DuplexControllerConfig,
        published: Mutex<Vec<String>>,
    }

    impl DuplexControllerApi for MockController {
        fn config(&self) -> DuplexControllerConfig {
            self.config.clone()
        }
        fn publish_background_delegation_complete(
            &self,
            _session: &Arc<TaskScopedAgentSessionApi>,
            payload: &BackgroundDelegationCompletionPayload,
            _formatter: Option<&dyn BackgroundCompletionQueryFormatter>,
        ) {
            self.published.lock().unwrap().push(payload.call_id.clone());
        }
        fn publish_remote_delegation_progress(
            &self,
            _session: &Arc<TaskScopedAgentSessionApi>,
            _payload: &RemoteDelegationProgressPayload,
            _query_formatter: Option<&dyn RemoteDelegationProgressQueryFormatter>,
        ) {
        }
        fn publish_mcp_async_task_progress(
            &self,
            _session: &Arc<TaskScopedAgentSessionApi>,
            _payload: &McpAsyncTaskProgressPayload,
            _query_formatter: Option<&dyn McpAsyncTaskProgressQueryFormatter>,
        ) {
        }
    }

    /// Mock host wrapping an optional controller.
    struct MockHost<'c> {
        controller: Option<&'c MockController>,
        ability: BaseAbilityManager,
        card: AgentCard,
        placeholder: DefaultInFlightPlaceholderFormatter,
        formatter: DefaultBackgroundCompletionQueryFormatter,
    }

    impl<'c> DuplexHostAgent for MockHost<'c> {
        fn get_duplex_controller(&self) -> Option<&dyn DuplexControllerApi> {
            self.controller.map(|c| c as &dyn DuplexControllerApi)
        }
        fn get_ability_manager(&self) -> &dyn AbilityManager {
            &self.ability
        }
        fn get_card(&self) -> &AgentCard {
            &self.card
        }
        fn get_in_flight_placeholder_formatter(&self) -> &dyn InFlightPlaceholderFormatter {
            &self.placeholder
        }
        fn publish_background_completion_as_async_summary(&self) -> bool {
            false
        }
        fn background_completion_query_formatter(
            &self,
        ) -> Option<&dyn BackgroundCompletionQueryFormatter> {
            Some(&self.formatter)
        }
    }

    fn host<'c>(controller: Option<&'c MockController>) -> MockHost<'c> {
        MockHost {
            controller,
            ability: BaseAbilityManager::new(),
            card: AgentCard::new("h1", "host", "test"),
            placeholder: DefaultInFlightPlaceholderFormatter,
            formatter: DefaultBackgroundCompletionQueryFormatter,
        }
    }

    fn session() -> Arc<TaskScopedAgentSessionApi> {
        Arc::new(TaskScopedAgentSessionApi::from_inner(Arc::new(
            AgentSessionApi::with_id(Some("pub-sid")),
        )))
    }

    fn payload() -> BackgroundDelegationCompletionPayload {
        BackgroundDelegationCompletionPayload::new("call-1", "search")
            .with_tool_result(serde_json::json!({"output": "done"}))
    }

    #[test]
    fn publish_noops_when_agent_none() {
        // No host -> resolve returns None -> warning, no panic.
        BackgroundDelegationEventPublisher::publish(None, &session(), Some(&payload()));
    }

    #[test]
    fn publish_noops_when_controller_none() {
        let h = host(None);
        BackgroundDelegationEventPublisher::publish(Some(&h), &session(), Some(&payload()));
    }

    #[test]
    fn publish_noops_when_payload_none() {
        let ctl = MockController {
            config: DuplexControllerConfig::default(),
            published: Mutex::new(Vec::new()),
        };
        let h = host(Some(&ctl));
        BackgroundDelegationEventPublisher::publish(Some(&h), &session(), None);
        assert!(ctl.published.lock().unwrap().is_empty());
    }

    #[test]
    fn publish_noops_when_disabled() {
        let ctl = MockController {
            config: DuplexControllerConfig::default(),
            published: Mutex::new(Vec::new()),
        };
        let h = host(Some(&ctl));
        BackgroundDelegationEventPublisher::publish(Some(&h), &session(), Some(&payload()));
        assert!(ctl.published.lock().unwrap().is_empty());
    }

    #[test]
    fn publish_dispatches_when_enabled() {
        let mut cfg = DuplexControllerConfig::default();
        cfg.set_enable_background_completion_event(true);
        let ctl = MockController {
            config: cfg,
            published: Mutex::new(Vec::new()),
        };
        let h = host(Some(&ctl));
        BackgroundDelegationEventPublisher::publish(Some(&h), &session(), Some(&payload()));
        assert_eq!(
            ctl.published.lock().unwrap().as_slice(),
            &["call-1".to_string()]
        );
    }

    #[test]
    fn is_enabled_reads_config_flag() {
        let mut cfg = DuplexControllerConfig::default();
        assert!(!BackgroundDelegationEventPublisher::is_enabled(Some(&cfg)));
        cfg.set_enable_background_completion_event(true);
        assert!(BackgroundDelegationEventPublisher::is_enabled(Some(&cfg)));
        assert!(!BackgroundDelegationEventPublisher::is_enabled(None));
    }

    #[allow(deprecated)]
    #[test]
    fn handoff_force_finish_result_shape() {
        let m = BackgroundDelegationEventPublisher::handoff_force_finish_result();
        assert_eq!(m["result_type"], "background_delegation_handoff");
    }
}
