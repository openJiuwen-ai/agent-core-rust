//! Message routing: P2P (request/response) and Pub-Sub (fan-out).
//!
//! Mirrors Python `openjiuwen.core.multi_agent.team_runtime.message_router`.
//! A P2P envelope goes to its `recipient` and yields that agent's response; a
//! Pub-Sub envelope is fanned out to every subscriber of its topic, where one
//! failing subscriber never stops the others.
//!
//! # Divergences from Python
//!
//! - **`Runner` is reached through the B-class port.** Python does a
//!   function-local `from openjiuwen.core.runner import Runner` to break an
//!   import cycle; Rust cannot name `crate::runner` from this layer at all
//!   (方案 §3.3 断言 1), so both `Runner.run_agent` and the callback framework
//!   come in through [`crate::multi_agent_bridge`] ([`TeamAgentExecutor`] /
//!   [`TeamEvents`]). Ports are resolved at construction, which also gives the
//!   tests a seam Python gets from patching `sys.modules`.
//! - **`_build_agent_session` drops the card lookup.** Python reads
//!   `runtime.get_agent_card(agent_id)` and passes the card on; the only things
//!   it is used for are `card.id` (equal to the id it was looked up by, and the
//!   default fallback is the id anyway) and `set_team_cache_scope`, which the
//!   Rust `TeamSession` does not carry. The agent id is passed straight through
//!   instead.
//! - **The bare-session-id fallback builds a session.** Python's
//!   `session if session is not None else envelope.session_id` can hand the
//!   runner a plain id string; the Rust port takes `Option<Session>`, so the
//!   router constructs the session carrying that id (`Session::with_agent`) -
//!   the same construction `Runner::run_agent`'s own `None` branch performs.
//! - **Errors pass through.** Python re-wraps every `run_agent` failure as
//!   `RUNNER_RUN_AGENT_ERROR`; the port already carries that code for the
//!   failures this call site sees (M03 拍板: 直接透传 runner 的码), so the
//!   error is propagated as-is with Python's message logged.
//! - **No-installed-runner is a typed error, not an exception.** Python's
//!   `AttributeError` branch (`Runner.run_agent not available`) maps onto
//!   "the executor port is empty" and yields the same
//!   `RunnerRunAgentError`.

use std::sync::{Arc, RwLock};

use serde_json::Value;

use crate::common::exception::{build_error_with_kv, BaseError, StatusCode};
use crate::multi_agent_bridge::{
    self, team_metadata, TeamAgentExecutor, TeamEvent, TeamEventPayload, TeamEvents,
};
use crate::session::agent_team::TeamSession;
use crate::session::session::Session;
use crate::session::SessionApi;

use super::envelope::MessageEnvelope;
use super::subscription_manager::SubscriptionManager;

/// Resolve a session id to the team session that owns it - Python
/// `MessageRouter._build_agent_session`'s `self._runtime.get_team_session`.
///
/// Implemented by `TeamRuntime` (M12); kept a trait so the router does not
/// depend on the runtime's storage, and so tests can stub the lookup the way
/// the Python tests stub `Runner`.
// —— 2026-10-11（C06 门面收窄）：本 trait 与 `with_ports` 的注入缝属 crate 内旁路
//    （调用点只在 multi_agent 与 runner 的 `#[cfg(test)]`），故下沉 `pub(crate)`。 ——
pub(crate) trait TeamSessionLookup: Send + Sync {
    /// Python `TeamRuntime.get_team_session`: `None` for an unknown id and for
    /// `session_id == None`.
    fn get_team_session(&self, session_id: Option<&str>) -> Option<Arc<TeamSession>>;
}

/// Routes envelopes to agents (Python `MessageRouter`).
pub struct MessageRouter {
    /// The bus's registry - shared, because subscriptions are added through the
    /// bus and read here (`Arc` + `RwLock`: reads only, guard never held across
    /// an await).
    subscription_manager: Arc<RwLock<SubscriptionManager>>,
    /// Lookup for the team session a message belongs to.
    runtime: Arc<dyn TeamSessionLookup>,
    /// `Runner.run_agent` (see [`multi_agent_bridge::executor`]).
    executor: Option<Arc<dyn TeamAgentExecutor>>,
    /// Callback framework sink (see [`multi_agent_bridge::events`]).
    events: Option<Arc<dyn TeamEvents>>,
}

impl MessageRouter {
    /// Build a router whose ports come from the process-global
    /// [`multi_agent_bridge`]. With no runner started both slots are empty: P2P
    /// routing fails with `RunnerRunAgentError` (Python's `AttributeError`
    /// branch) and Pub-Sub deliveries are logged and skipped.
    pub fn new(
        subscription_manager: Arc<RwLock<SubscriptionManager>>,
        runtime: Arc<dyn TeamSessionLookup>,
    ) -> Self {
        Self {
            subscription_manager,
            runtime,
            executor: multi_agent_bridge::executor(),
            events: multi_agent_bridge::events(),
        }
    }

    /// Override both ports explicitly. The slots are process-global `OnceLock`s
    /// that a test cannot rewrite, so tests (and embedders running their own
    /// runtime) inject stubs here instead.
    pub(crate) fn with_ports(
        mut self,
        executor: Option<Arc<dyn TeamAgentExecutor>>,
        events: Option<Arc<dyn TeamEvents>>,
    ) -> Self {
        self.executor = executor;
        self.events = events;
        self
    }

    /// Route a P2P message to its recipient and return that agent's response
    /// (Python `route_p2p_message`).
    pub async fn route_p2p_message(&self, envelope: &MessageEnvelope) -> Result<Value, BaseError> {
        log::debug!(
            "[MessageRouter] Routing P2P message {} to {:?} with session_id={:?}",
            envelope.message_id,
            envelope.recipient,
            envelope.session_id
        );

        let mut payload = TeamEventPayload::new();
        payload.insert("sender".to_string(), Value::from(envelope.sender.clone()));
        payload.insert(
            "recipient".to_string(),
            Value::from(envelope.recipient.clone()),
        );
        payload.insert(
            "message_id".to_string(),
            Value::from(envelope.message_id.clone()),
        );
        payload.insert(
            "session_id".to_string(),
            Value::from(envelope.session_id.clone()),
        );
        // P3.4: surface task-correlation metadata to event listeners.
        for (key, value) in &envelope.metadata {
            payload.insert(key.clone(), value.clone());
        }
        self.emit(TeamEvent::P2pReceived, payload).await;

        let Some(recipient) = envelope.recipient.as_deref() else {
            // Python hands `agent=None` to the runner, which reports "agent not
            // exist" as RUNNER_RUN_AGENT_ERROR; same code, clearer message.
            return Err(build_error_with_kv(
                StatusCode::RunnerRunAgentError,
                "",
                &[
                    ("agent", Value::from("")),
                    (
                        "reason",
                        Value::from(format!(
                            "recipient is not set (message_id={})",
                            envelope.message_id
                        )),
                    ),
                ],
            ));
        };
        let executor = self.executor_for(recipient)?;

        // Worker P2P dispatches carry `team.agentSessionId` purely so the
        // worker can park its completed result under the supervisor's stable
        // base session. They must keep the per-turn team session for execution;
        // overriding it would put every worker on the supervisor's session and
        // serialize parallel dispatches.
        let is_worker_dispatch = envelope
            .metadata
            .contains_key(team_metadata::WORKER_TASK_ID)
            || envelope
                .metadata
                .contains_key(team_metadata::PARENT_TOOL_CALL_ID);
        let agent_session_override = if is_worker_dispatch {
            None
        } else {
            envelope
                .metadata
                .get(team_metadata::AGENT_SESSION_ID)
                .and_then(Value::as_str)
                .filter(|value| !value.trim().is_empty())
        };
        let session = self.build_agent_session(
            envelope.session_id.as_deref(),
            agent_session_override,
            recipient,
        );
        let session = self.attach_metadata(session, envelope);
        match executor
            .run_agent(recipient, envelope.message.clone(), session)
            .await
        {
            Ok(response) => {
                log::debug!(
                    "[MessageRouter] P2P message {} completed",
                    envelope.message_id
                );
                Ok(response)
            }
            Err(e) => {
                log::error!(
                    "[MessageRouter] Error routing P2P message {}: {}",
                    envelope.message_id,
                    e.message()
                );
                Err(e)
            }
        }
    }

    /// Fan a Pub-Sub message out to every matching subscriber (Python
    /// `route_pubsub_message`).
    ///
    /// Fire-and-forget: with no subscribers the message is dropped with a
    /// warning - the caller has already been told "delivered" by the bus.
    pub async fn route_pubsub_message(&self, envelope: &MessageEnvelope) {
        // Python indexes the pattern map with `None` when a topic is missing
        // (which would raise); the Rust matcher just sees an empty topic id.
        let topic_id = envelope.topic_id.as_deref().unwrap_or_default();
        log::debug!(
            "[MessageRouter] Routing Pub-Sub message {} to topic {topic_id}",
            envelope.message_id
        );

        let subscribers = self.subscribers(topic_id);
        if subscribers.is_empty() {
            log::warn!(
                "[MessageRouter] No subscribers for topic '{topic_id}', message '{}' dropped (fire-and-forget).",
                envelope.message_id
            );
            return;
        }

        // Python `asyncio.gather(..., return_exceptions=True)`; each
        // `invoke_subscriber` already absorbs its own errors.
        let deliveries = subscribers
            .iter()
            .map(|subscriber| self.invoke_subscriber(subscriber, envelope));
        futures::future::join_all(deliveries).await;

        log::debug!(
            "[MessageRouter] Pub-Sub message {} delivered to {} subscribers",
            envelope.message_id,
            subscribers.len()
        );
    }

    /// Deliver one Pub-Sub message to one subscriber. Errors are logged and
    /// swallowed so a failing subscriber cannot stop the others (Python
    /// `_invoke_subscriber`).
    async fn invoke_subscriber(&self, subscriber: &str, envelope: &MessageEnvelope) {
        let mut payload = TeamEventPayload::new();
        payload.insert("sender".to_string(), Value::from(envelope.sender.clone()));
        payload.insert("subscriber".to_string(), Value::from(subscriber));
        payload.insert(
            "topic_id".to_string(),
            Value::from(envelope.topic_id.clone()),
        );
        payload.insert(
            "message_id".to_string(),
            Value::from(envelope.message_id.clone()),
        );
        payload.insert(
            "session_id".to_string(),
            Value::from(envelope.session_id.clone()),
        );
        self.emit(TeamEvent::PubSubReceived, payload).await;

        let Some(executor) = self.executor.clone() else {
            log::error!(
                "[MessageRouter] Runner.run_agent not available for subscriber {subscriber}: multi_agent_bridge executor is not installed"
            );
            return;
        };

        let session = self.build_agent_session(envelope.session_id.as_deref(), None, subscriber);
        let session = self.attach_metadata(session, envelope);
        if let Err(e) = executor
            .run_agent(subscriber, envelope.message.clone(), session)
            .await
        {
            log::error!(
                "[MessageRouter] Error invoking subscriber {subscriber}: {}",
                e.message()
            );
        }
    }

    /// The executor to route P2P with, or Python's `Runner.run_agent not
    /// available` error.
    fn executor_for(&self, agent_id: &str) -> Result<Arc<dyn TeamAgentExecutor>, BaseError> {
        self.executor.clone().ok_or_else(|| {
            build_error_with_kv(
                StatusCode::RunnerRunAgentError,
                "",
                &[
                    ("agent", Value::from(agent_id)),
                    (
                        "reason",
                        Value::from("Runner.run_agent not available: multi_agent_bridge executor is not installed"),
                    ),
                ],
            )
        })
    }

    /// Build the child session the agent runs under (Python
    /// `_build_agent_session`).
    ///
    /// `agent_session_override` comes from the `team.agentSessionId` envelope
    /// metadata: the supervisor uses the stable base session while the team
    /// session stays per-turn. Worker dispatches carry the key for result
    /// parking but keep the turn session id, so they never take the override.
    fn build_agent_session(
        &self,
        session_id: Option<&str>,
        agent_session_override: Option<&str>,
        agent_id: &str,
    ) -> Option<Session> {
        if let Some(agent_session_id) = agent_session_override {
            return Some(Session::with_agent(Some(agent_session_id), agent_id));
        }
        if let Some(team_session) = self.runtime.get_team_session(session_id) {
            // Shares the team's stream and carries the `source_*` tags.
            return Some(team_session.create_agent_session(Some(agent_id)));
        }
        // Fallback: Python passes the bare id through and the runner builds an
        // agent session under it - the Rust port builds that session here.
        session_id.map(|id| Session::with_agent(Some(id), agent_id))
    }

    /// Copy envelope metadata onto the agent session state (P3.4). The duplex
    /// worker adapter reads `team.turnId` / `team.workerTaskId` /
    /// `team.parentToolCallId` back from `Session::get_state`.
    fn attach_metadata(
        &self,
        session: Option<Session>,
        envelope: &MessageEnvelope,
    ) -> Option<Session> {
        let session = session?;
        if envelope.metadata.is_empty() {
            return Some(session);
        }
        if let Err(error) = session.update_state(&envelope.metadata) {
            log::warn!(
                "[MessageRouter] failed to attach P2P metadata to session {}: {}",
                session.get_session_id(),
                error.message()
            );
        }
        Some(session)
    }

    /// Read the matching subscribers without holding the lock across an await.
    fn subscribers(&self, topic_id: &str) -> Vec<String> {
        // Poison-safe: the registry is plain data, and a panicking writer
        // cannot leave it in a state worth refusing to read.
        let manager = self
            .subscription_manager
            .read()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        manager.get_subscribers(topic_id)
    }

    /// Best-effort event emission (Python `trigger(...)`): no sink installed
    /// means "no observers", and handlers' failures never reach the caller.
    async fn emit(&self, event: TeamEvent, payload: TeamEventPayload) {
        let Some(events) = self.events.clone() else {
            return;
        };
        events.emit(event, payload).await;
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::HashMap;
    use std::sync::Mutex;

    use async_trait::async_trait;

    use crate::common::exception::build_error;
    use crate::session::create_agent_team_session;

    /// One recorded `run_agent` call, flattened for assertions.
    #[derive(Debug, Clone)]
    struct Call {
        agent_id: String,
        inputs: Value,
        session_id: Option<String>,
    }

    /// Stub executor: records calls, fails for the agent ids in `failing`.
    struct StubExecutor {
        calls: Mutex<Vec<Call>>,
        failing: Vec<&'static str>,
    }

    impl StubExecutor {
        fn new(failing: &[&'static str]) -> Arc<Self> {
            Arc::new(Self {
                calls: Mutex::new(Vec::new()),
                failing: failing.to_vec(),
            })
        }

        fn recorded(&self) -> Vec<Call> {
            self.calls.lock().expect("lock").clone()
        }
    }

    #[async_trait]
    impl TeamAgentExecutor for StubExecutor {
        async fn run_agent(
            &self,
            agent_id: &str,
            inputs: Value,
            session: Option<Session>,
        ) -> Result<Value, BaseError> {
            self.calls.lock().expect("lock").push(Call {
                agent_id: agent_id.to_string(),
                inputs: inputs.clone(),
                session_id: session.as_ref().map(|s| s.get_session_id().to_string()),
            });
            if self.failing.contains(&agent_id) {
                return Err(build_error(
                    StatusCode::RunnerError,
                    format!("subscriber {agent_id} failed"),
                ));
            }
            Ok(inputs)
        }
    }

    /// Stub event sink: records what the router emits.
    #[derive(Default)]
    struct StubEvents {
        seen: Mutex<Vec<(TeamEvent, TeamEventPayload)>>,
    }

    #[async_trait]
    impl TeamEvents for StubEvents {
        async fn emit(&self, event: TeamEvent, payload: TeamEventPayload) {
            self.seen.lock().expect("lock").push((event, payload));
        }
    }

    /// Stub session lookup: a fixed map, like Python's `_active_team_sessions`.
    #[derive(Default)]
    struct StubLookup {
        sessions: HashMap<String, Arc<TeamSession>>,
    }

    impl TeamSessionLookup for StubLookup {
        fn get_team_session(&self, session_id: Option<&str>) -> Option<Arc<TeamSession>> {
            self.sessions.get(session_id?).cloned()
        }
    }

    fn manager() -> Arc<RwLock<SubscriptionManager>> {
        Arc::new(RwLock::new(SubscriptionManager::new()))
    }

    fn no_sessions() -> Arc<dyn TeamSessionLookup> {
        Arc::new(StubLookup::default())
    }

    fn p2p_envelope(session_id: Option<&str>) -> MessageEnvelope {
        let mut envelope = MessageEnvelope::new("test-p2p", Value::from("ping"))
            .with_sender("agent_a")
            .with_recipient("agent_b");
        if let Some(session_id) = session_id {
            envelope = envelope.with_session_id(session_id);
        }
        envelope
    }

    fn pubsub_envelope(topic_id: &str, session_id: Option<&str>) -> MessageEnvelope {
        let mut envelope = MessageEnvelope::new("test-pubsub", Value::from("event_data"))
            .with_sender("agent_a")
            .with_topic_id(topic_id);
        if let Some(session_id) = session_id {
            envelope = envelope.with_session_id(session_id);
        }
        envelope
    }

    // ------------------------------------------------------------------
    // P2P routing (Python `TestMessageRouterP2P`)
    // ------------------------------------------------------------------

    /// Python `test_route_p2p_calls_runner_run_agent`: the recipient, the
    /// payload and a `None` session reach the executor, and its response is
    /// returned.
    #[tokio::test]
    async fn route_p2p_calls_the_executor_with_the_recipient() {
        let executor = StubExecutor::new(&[]);
        let router =
            MessageRouter::new(manager(), no_sessions()).with_ports(Some(executor.clone()), None);

        let response = router
            .route_p2p_message(&p2p_envelope(None))
            .await
            .expect("stub executor succeeds");

        assert_eq!(response, Value::from("ping"));
        let calls = executor.recorded();
        assert_eq!(calls.len(), 1);
        assert_eq!(calls[0].agent_id, "agent_b");
        assert_eq!(calls[0].inputs, Value::from("ping"));
        assert_eq!(calls[0].session_id, None);
    }

    /// Python `test_route_p2p_passes_session_id`: with no active team session
    /// the envelope's id still reaches the executor.
    #[tokio::test]
    async fn route_p2p_passes_the_session_id() {
        let executor = StubExecutor::new(&[]);
        let router =
            MessageRouter::new(manager(), no_sessions()).with_ports(Some(executor.clone()), None);

        router
            .route_p2p_message(&p2p_envelope(Some("session-123")))
            .await
            .expect("stub executor succeeds");

        assert_eq!(
            executor.recorded()[0].session_id.as_deref(),
            Some("session-123")
        );
    }

    /// An active team session wins: the agent runs on a **child** session that
    /// shares the team's id and stream (Python `_build_agent_session`).
    #[tokio::test]
    async fn route_p2p_prefers_the_active_team_session() {
        let executor = StubExecutor::new(&[]);
        let team_session = Arc::new(create_agent_team_session(
            Some("sess-team"),
            None,
            Some("team-1"),
            false,
        ));
        let mut runtime = StubLookup::default();
        runtime
            .sessions
            .insert("sess-team".to_string(), team_session);
        let router = MessageRouter::new(manager(), Arc::new(runtime))
            .with_ports(Some(executor.clone()), None);

        router
            .route_p2p_message(&p2p_envelope(Some("sess-team")))
            .await
            .expect("stub executor succeeds");

        let calls = executor.recorded();
        assert_eq!(calls[0].session_id.as_deref(), Some("sess-team"));
        assert_eq!(calls[0].agent_id, "agent_b");
    }

    /// Worker dispatches carry `team.agentSessionId` only for result parking.
    /// Execution stays on the per-turn team session instead of the
    /// supervisor's stable base session.
    #[tokio::test]
    async fn route_p2p_ignores_the_agent_session_override_for_workers() {
        let executor = StubExecutor::new(&[]);
        let team_session = Arc::new(create_agent_team_session(
            Some("sess-team"),
            None,
            Some("team-1"),
            false,
        ));
        let mut runtime = StubLookup::default();
        runtime
            .sessions
            .insert("sess-team".to_string(), team_session);
        let router = MessageRouter::new(manager(), Arc::new(runtime))
            .with_ports(Some(executor.clone()), None);

        let mut envelope = p2p_envelope(Some("sess-team"));
        envelope.metadata.insert(
            crate::multi_agent_bridge::team_metadata::AGENT_SESSION_ID.to_string(),
            Value::from("base-session"),
        );
        envelope.metadata.insert(
            crate::multi_agent_bridge::team_metadata::WORKER_TASK_ID.to_string(),
            Value::from("wt-1"),
        );
        envelope.metadata.insert(
            crate::multi_agent_bridge::team_metadata::PARENT_TOOL_CALL_ID.to_string(),
            Value::from("call-1"),
        );

        router
            .route_p2p_message(&envelope)
            .await
            .expect("stub executor succeeds");

        let calls = executor.recorded();
        assert_eq!(calls[0].session_id.as_deref(), Some("sess-team"));
        assert_eq!(calls[0].agent_id, "agent_b");
    }

    /// Python `test_route_p2p_raises_on_runner_error`: a failing executor
    /// propagates as an error to the router's caller.
    #[tokio::test]
    async fn route_p2p_raises_on_executor_error() {
        let executor = StubExecutor::new(&["agent_b"]);
        let router =
            MessageRouter::new(manager(), no_sessions()).with_ports(Some(executor.clone()), None);

        let err = router
            .route_p2p_message(&p2p_envelope(None))
            .await
            .expect_err("failing executor must surface");
        assert_eq!(err.status(), StatusCode::RunnerError);
    }

    /// Python `test_route_p2p_raises_on_attribute_error`: with no executor
    /// installed the router reports `RUNNER_RUN_AGENT_ERROR` itself.
    #[tokio::test]
    async fn route_p2p_raises_when_no_executor_is_installed() {
        let router = MessageRouter::new(manager(), no_sessions()).with_ports(None, None);

        let err = router
            .route_p2p_message(&p2p_envelope(None))
            .await
            .expect_err("missing executor must surface");
        assert_eq!(err.status(), StatusCode::RunnerRunAgentError);
        assert!(err.message().contains("agent_b"), "{}", err.message());
    }

    /// A non-P2P envelope (no recipient) is an error rather than a silent
    /// no-op - Python hands `agent=None` to the runner, which fails it the same
    /// way.
    #[tokio::test]
    async fn route_p2p_without_a_recipient_fails() {
        let executor = StubExecutor::new(&[]);
        let router =
            MessageRouter::new(manager(), no_sessions()).with_ports(Some(executor.clone()), None);
        let topic_only =
            MessageEnvelope::new("test-p2p", Value::from("ping")).with_topic_id("code_events");

        let err = router
            .route_p2p_message(&topic_only)
            .await
            .expect_err("a recipientless envelope cannot be routed P2P");
        assert_eq!(err.status(), StatusCode::RunnerRunAgentError);
        assert!(executor.recorded().is_empty());
    }

    /// The P2P event fires before the agent runs, carrying Python's kwargs.
    #[tokio::test]
    async fn route_p2p_emits_the_p2p_received_event() {
        let executor = StubExecutor::new(&[]);
        let events = Arc::new(StubEvents::default());
        let router = MessageRouter::new(manager(), no_sessions())
            .with_ports(Some(executor), Some(events.clone()));

        router
            .route_p2p_message(&p2p_envelope(Some("sess-1")))
            .await
            .expect("stub executor succeeds");

        let seen = events.seen.lock().expect("lock");
        assert_eq!(seen.len(), 1);
        assert_eq!(seen[0].0, TeamEvent::P2pReceived);
        assert_eq!(seen[0].1["sender"], Value::from("agent_a"));
        assert_eq!(seen[0].1["recipient"], Value::from("agent_b"));
        assert_eq!(seen[0].1["message_id"], Value::from("test-p2p"));
        assert_eq!(seen[0].1["session_id"], Value::from("sess-1"));
    }

    // ------------------------------------------------------------------
    // Pub-Sub routing (Python `TestMessageRouterPubSub`)
    // ------------------------------------------------------------------

    /// Python `test_route_pubsub_no_subscribers_does_not_raise`.
    #[tokio::test]
    async fn route_pubsub_no_subscribers_does_not_raise() {
        let executor = StubExecutor::new(&[]);
        let router =
            MessageRouter::new(manager(), no_sessions()).with_ports(Some(executor.clone()), None);

        router
            .route_pubsub_message(&pubsub_envelope("empty_topic", None))
            .await;

        assert!(executor.recorded().is_empty());
    }

    /// Python `test_route_pubsub_invokes_all_subscribers`.
    #[tokio::test]
    async fn route_pubsub_invokes_all_subscribers() {
        let subscription_manager = manager();
        subscription_manager
            .write()
            .expect("lock")
            .subscribe("agent_a", "code_events");
        subscription_manager
            .write()
            .expect("lock")
            .subscribe("agent_b", "code_events");
        let executor = StubExecutor::new(&[]);
        let router = MessageRouter::new(subscription_manager, no_sessions())
            .with_ports(Some(executor.clone()), None);

        router
            .route_pubsub_message(&pubsub_envelope("code_events", None))
            .await;

        let mut invoked: Vec<String> = executor
            .recorded()
            .into_iter()
            .map(|call| call.agent_id)
            .collect();
        invoked.sort();
        assert_eq!(invoked, vec!["agent_a".to_string(), "agent_b".to_string()]);
    }

    /// Python `test_route_pubsub_wildcard_subscriber`.
    #[tokio::test]
    async fn route_pubsub_wildcard_subscriber() {
        let subscription_manager = manager();
        subscription_manager
            .write()
            .expect("lock")
            .subscribe("listener", "code_*");
        let executor = StubExecutor::new(&[]);
        let router = MessageRouter::new(subscription_manager, no_sessions())
            .with_ports(Some(executor.clone()), None);

        router
            .route_pubsub_message(&pubsub_envelope("code_review", None))
            .await;

        assert_eq!(executor.recorded()[0].agent_id, "listener");
    }

    /// Python `test_route_pubsub_one_failing_subscriber_does_not_abort_others`.
    #[tokio::test]
    async fn route_pubsub_one_failing_subscriber_does_not_abort_others() {
        let subscription_manager = manager();
        for agent_id in ["good_agent", "bad_agent"] {
            subscription_manager
                .write()
                .expect("lock")
                .subscribe(agent_id, "events");
        }
        let executor = StubExecutor::new(&["bad_agent"]);
        let router = MessageRouter::new(subscription_manager, no_sessions())
            .with_ports(Some(executor.clone()), None);

        // Must not panic and must not return early on the failing delivery.
        router
            .route_pubsub_message(&pubsub_envelope("events", None))
            .await;

        let invoked: Vec<String> = executor
            .recorded()
            .into_iter()
            .map(|call| call.agent_id)
            .collect();
        assert!(invoked.contains(&"good_agent".to_string()));
        assert!(invoked.contains(&"bad_agent".to_string()));
    }

    /// Python `test_route_pubsub_passes_session_id_to_subscribers`.
    #[tokio::test]
    async fn route_pubsub_passes_session_id_to_subscribers() {
        let subscription_manager = manager();
        subscription_manager
            .write()
            .expect("lock")
            .subscribe("agent_c", "task_events");
        let executor = StubExecutor::new(&[]);
        let router = MessageRouter::new(subscription_manager, no_sessions())
            .with_ports(Some(executor.clone()), None);

        router
            .route_pubsub_message(&pubsub_envelope("task_events", Some("sess-99")))
            .await;

        assert_eq!(
            executor.recorded()[0].session_id.as_deref(),
            Some("sess-99")
        );
    }

    /// The Pub-Sub event fires once per subscriber, with `subscriber` in the
    /// payload instead of `recipient` (Python `_invoke_subscriber`).
    #[tokio::test]
    async fn route_pubsub_emits_one_event_per_subscriber() {
        let subscription_manager = manager();
        subscription_manager
            .write()
            .expect("lock")
            .subscribe("agent_c", "task_events");
        let events = Arc::new(StubEvents::default());
        let router = MessageRouter::new(subscription_manager, no_sessions())
            .with_ports(Some(StubExecutor::new(&[])), Some(events.clone()));

        router
            .route_pubsub_message(&pubsub_envelope("task_events", Some("sess-99")))
            .await;

        let seen = events.seen.lock().expect("lock");
        assert_eq!(seen.len(), 1);
        assert_eq!(seen[0].0, TeamEvent::PubSubReceived);
        assert_eq!(seen[0].1["subscriber"], Value::from("agent_c"));
        assert_eq!(seen[0].1["topic_id"], Value::from("task_events"));
        assert!(seen[0].1.get("recipient").is_none());
    }
}
