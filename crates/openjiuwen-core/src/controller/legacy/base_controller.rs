//! Legacy controller base class backed by the in-memory message queue. Mirrors
//! Java `com.openjiuwen.core.controller.legacy.BaseController`.
//!
//! Java models `BaseController` as an abstract class with an abstract
//! `handleEvent(Event, Session)`. Rust uses a concrete struct holding the
//! message-queue machinery plus a pluggable [`LegacyEventHandler`] (set by the
//! concrete controller - e.g. [`crate::controller::legacy::IntentDetectionController`]).
//!
//! # Message flow (mirrors java `invoke`)
//! 1. `ensure_started` lazily starts the [`MessageQueueInMemory`].
//! 2. `get_or_create_subscription` creates one subscription per
//!    `conversation_id` (topic `controller_messages_<conv>`), wiring a
//!    [`BaseControllerHandler`] that spawns `handle_event` and awaits its
//!    result (so the handle is abortable - see [`LegacyEventHandler`]).
//! 3. `invoke` builds an [`Event`] via [`BaseController::create_message`],
//!    stashes the `(Event, Session)` pair in a side-map keyed by a fresh
//!    message id, produces an [`InvokeQueueMessage`] (payload = the message
//!    id), and awaits the oneshot response.
//!
//! # Divergences from java (documented)
//! - **Reflection -> direct params / trait injection.** java `setupFromAgent`
//!   reflectively reads `agentConfig` / `contextEngine` off the agent; rust
//!   takes them as direct parameters ([`BaseController::setup_from_agent`]).
//!   java `sendToAgent` / `publish` reflectively invoke the group's controller;
//!   rust injects a [`GroupRouter`] trait.
//! - **Session routing.** The message-queue payload is JSON (`Value`), which
//!   cannot carry a `Session` trait object. The `(Event, Session)` pair travels
//!   through a side-map keyed by message id (java passes them inside the
//!   payload `Map`). Behavior is identical; only the transport differs.
//! - **`handle_event` runs in a spawned task** (so [`JoinHandle::abort`] can
//!   replace java's `Thread.interrupt` for real-time interruption). The
//!   [`BaseControllerHandler`] spawns the task, stores its `JoinHandle` in
//!   `processing_handlers`, and awaits it; on abort it returns a `cancelled`
//!   map (java's `InterruptedException` branch).
//! - **`invoke` is async** (rust awaits the oneshot; java blocks on
//!   `CompletableFuture.get()`).

use std::collections::HashMap;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex as StdMutex, Weak};

use async_trait::async_trait;
use serde_json::{Map, Value};
use tokio::sync::Mutex;
use tokio::task::JoinHandle;

use crate::common::exception::{build_error, BaseError, StatusCode};
use crate::context_engine::engine::ContextEngine;
use crate::controller::legacy::event::Event;
use crate::runner::mq::{
    AsyncMessageHandler, HandlerResponse, InvokeQueueMessage, MessageQueueBase,
    MessageQueueInMemory, SubscriptionBase, TypedMessage,
};
use crate::session::agent_session::AgentSessionApi;

/// Event handler contract (the abstract `handleEvent` port). Implemented by
/// concrete legacy controllers.
#[async_trait]
pub trait LegacyEventHandler: Send + Sync {
    /// Handle a legacy event for a session. Returns a result map (Java
    /// `Map<String, Object>`).
    async fn handle_event(&self, event: &Event, session: Arc<AgentSessionApi>) -> Value;
}

/// Group routing contract (replaces java reflection over the group's
/// controller for `sendToAgent` / `publish`).
#[async_trait]
pub trait GroupRouter: Send + Sync {
    /// Send an event to a specific agent (point-to-point). Mirrors java
    /// `BaseController.sendToAgent`.
    async fn send_to_agent(
        &self,
        event: Event,
        agent_id: String,
        session: Arc<AgentSessionApi>,
    ) -> Result<Value, BaseError>;

    /// Publish an event to subscribers (broadcast). Mirrors java
    /// `BaseController.publish`.
    async fn publish(
        &self,
        event: Event,
        session: Arc<AgentSessionApi>,
    ) -> Result<Vec<Value>, BaseError>;
}

/// Legacy controller base backed by the in-memory message queue. Mirrors java
/// `BaseController`.
pub struct BaseController {
    config: StdMutex<Value>,
    context_engine: StdMutex<Option<Arc<Mutex<ContextEngine>>>>,
    msg_queue: MessageQueueInMemory,
    subscriptions: Mutex<HashMap<String, Arc<dyn SubscriptionBase>>>,
    /// Side-map carrying `(Event, Session)` per message id (the mq payload is
    /// JSON-typed and cannot carry a `Session`). Shared with the handler.
    pending: Arc<StdMutex<HashMap<String, (Event, Arc<AgentSessionApi>)>>>,
    /// Tracked `handle_event` task handles per conversation (for abort-based
    /// interruption). Shared with the handler.
    processing_handlers: Arc<StdMutex<HashMap<String, JoinHandle<()>>>>,
    started: AtomicBool,
    group: StdMutex<Option<Arc<dyn GroupRouter>>>,
    handler: Arc<StdMutex<Option<Weak<dyn LegacyEventHandler>>>>,
}

impl BaseController {
    /// Construct with config + context engine (mirrors java
    /// `BaseController(config, contextEngine)`).
    pub fn new(config: Value, context_engine: Option<Arc<Mutex<ContextEngine>>>) -> Self {
        Self {
            config: StdMutex::new(config),
            context_engine: StdMutex::new(context_engine),
            msg_queue: MessageQueueInMemory::with_defaults(),
            subscriptions: Mutex::new(HashMap::new()),
            pending: Arc::new(StdMutex::new(HashMap::new())),
            processing_handlers: Arc::new(StdMutex::new(HashMap::new())),
            started: AtomicBool::new(false),
            group: StdMutex::new(None),
            handler: Arc::new(StdMutex::new(None)),
        }
    }

    /// No-arg constructor (mirrors java `BaseController()`).
    pub fn empty() -> Self {
        Self::new(Value::Null, None)
    }

    /// Wire the event handler (replaces java's abstract `handleEvent` being
    /// implemented by a subclass). The handler is held as a [`Weak`] so the
    /// concrete controller can own the [`BaseController`] without an `Arc`
    /// cycle leak.
    pub fn set_handler(&self, handler: Weak<dyn LegacyEventHandler>) {
        *self.handler.lock().unwrap() = Some(handler);
    }

    /// Read `agentConfig` / `contextEngine` off the agent (mirrors java
    /// `setupFromAgent`). Java uses reflection; rust takes direct params.
    pub fn setup_from_agent(
        &self,
        config: Value,
        context_engine: Option<Arc<Mutex<ContextEngine>>>,
    ) {
        *self.config.lock().unwrap() = config;
        *self.context_engine.lock().unwrap() = context_engine;
    }

    /// Config accessor.
    pub fn config(&self) -> Value {
        self.config.lock().unwrap().clone()
    }

    /// Context engine accessor.
    pub fn context_engine(&self) -> Option<Arc<Mutex<ContextEngine>>> {
        self.context_engine.lock().unwrap().clone()
    }

    /// Invoke the controller. Mirrors java `BaseController.invoke`.
    pub async fn invoke(&self, inputs: &Value, session: Arc<AgentSessionApi>) -> Value {
        self.ensure_started().await;
        let conversation_id = conversation_id_from_inputs(inputs);
        self.get_or_create_subscription(&conversation_id).await;

        let event = self.create_message(inputs);
        let msg_id = uuid::Uuid::new_v4().to_string();
        self.pending
            .lock()
            .unwrap()
            .insert(msg_id.clone(), (event, session));

        let (message, rx) =
            InvokeQueueMessage::with_payload(msg_id.clone(), Value::String(msg_id.clone()));
        let topic = topic_for(&conversation_id);
        self.msg_queue
            .produce_message(&topic, TypedMessage::Invoke(Box::new(message)))
            .await;

        match rx.await {
            Ok(v) => {
                if v.is_object() {
                    v
                } else {
                    serde_json::json!({ "output": v })
                }
            }
            Err(_) => serde_json::json!({ "error": "Legacy controller invoke failed" }),
        }
    }

    /// Build a user-input [`Event`] from the invoke inputs. Mirrors java
    /// `createMessage`.
    pub fn create_message(&self, inputs: &Value) -> Event {
        let query = inputs.get("query").cloned();
        let conversation_id = conversation_id_from_inputs(inputs);
        let user_id = inputs
            .get("user_id")
            .filter(|v| !v.is_null())
            .map(value_to_string);
        let mut extensions: Map<String, Value> =
            inputs.as_object().map(|m| m.clone()).unwrap_or_default();
        extensions.remove("query");
        extensions.remove("conversation_id");
        extensions.remove("user_id");
        Event::create_user_event(query, &conversation_id, user_id.as_deref(), extensions)
    }

    /// Tear down the subscription for a conversation. Mirrors java
    /// `cleanupConversation`.
    pub async fn cleanup_conversation(&self, conversation_id: &str) {
        let subscription = self.subscriptions.lock().await.remove(conversation_id);
        if let Some(subscription) = subscription {
            subscription.deactivate().await;
            self.msg_queue
                .unsubscribe(&topic_for(conversation_id))
                .await;
            log::info!(
                "Cleaned up subscription for conversation_id={}",
                conversation_id
            );
        }
    }

    /// Stop the controller. Mirrors java `stop`.
    pub async fn stop(&self) {
        let mut subs = self.subscriptions.lock().await;
        let keys: Vec<String> = subs.keys().cloned().collect();
        for key in &keys {
            if let Some(sub) = subs.get(key) {
                sub.deactivate().await;
                self.msg_queue.unsubscribe(&topic_for(key)).await;
            }
        }
        subs.clear();
        drop(subs);
        self.msg_queue.stop().await;
        self.started.store(false, Ordering::SeqCst);
    }

    /// Inject the group router (mirrors java `setGroup`).
    pub fn set_group(&self, group: Arc<dyn GroupRouter>) {
        *self.group.lock().unwrap() = Some(group);
        log::debug!("BaseController: Group reference injected");
    }

    /// Send an event to a specific agent (point-to-point). Mirrors java
    /// `sendToAgent`. Returns `Err` when no group is wired (java throws).
    pub async fn send_to_agent(
        &self,
        agent_id: &str,
        event: Event,
        session: Arc<AgentSessionApi>,
    ) -> Result<Value, BaseError> {
        let group = self.group.lock().unwrap().clone();
        let Some(group) = group else {
            return Err(build_error(
                StatusCode::AgentControllerRuntimeError,
                format!(
                    "Cannot sendToAgent('{}'). Agent is not part of a group with a controller.",
                    agent_id
                ),
            ));
        };
        group
            .send_to_agent(event, agent_id.to_string(), session)
            .await
    }

    /// Publish an event to subscribers (broadcast). Mirrors java `publish`.
    /// Returns `Err` when no group is wired (java throws).
    pub async fn publish(
        &self,
        event: Event,
        session: Arc<AgentSessionApi>,
    ) -> Result<Vec<Value>, BaseError> {
        let group = self.group.lock().unwrap().clone();
        let Some(group) = group else {
            return Err(build_error(
                StatusCode::AgentControllerRuntimeError,
                "Cannot publish(). Agent is not part of a group with a controller.",
            ));
        };
        group.publish(event, session).await
    }

    /// Abort the in-flight `handle_event` task for a conversation (used by
    /// [`crate::controller::legacy::IntentDetectionController`] for real-time
    /// interruption). Returns `true` when a live handle was aborted.
    pub fn abort_processing_handler(&self, conversation_id: &str) -> bool {
        let handle = self
            .processing_handlers
            .lock()
            .unwrap()
            .remove(conversation_id);
        if let Some(handle) = handle {
            handle.abort();
            true
        } else {
            false
        }
    }

    // -- internals --

    async fn ensure_started(&self) {
        if !self.started.swap(true, Ordering::SeqCst) {
            self.msg_queue.start().await;
        }
    }

    async fn get_or_create_subscription(&self, conversation_id: &str) -> Arc<dyn SubscriptionBase> {
        let mut subs = self.subscriptions.lock().await;
        if let Some(sub) = subs.get(conversation_id) {
            return sub.clone();
        }
        let topic = topic_for(conversation_id);
        let sub = self
            .msg_queue
            .subscribe(&topic)
            .await
            .expect("legacy controller subscribe failed");
        let handler = Arc::new(BaseControllerHandler {
            pending: self.pending.clone(),
            processing_handlers: self.processing_handlers.clone(),
            handler: self.handler.clone(),
        });
        sub.set_message_handler(handler).await;
        sub.activate().await;
        log::info!(
            "Created legacy controller subscription for conversation_id={}",
            conversation_id
        );
        subs.insert(conversation_id.to_string(), sub.clone());
        sub
    }
}

impl Default for BaseController {
    fn default() -> Self {
        Self::empty()
    }
}

/// Per-subscription handler that spawns `handle_event` in a tracked task and
/// awaits it. Shared state is cloned from [`BaseController`] (the handler does
/// not hold an `Arc<BaseController>`, avoiding a cycle).
struct BaseControllerHandler {
    pending: Arc<StdMutex<HashMap<String, (Event, Arc<AgentSessionApi>)>>>,
    processing_handlers: Arc<StdMutex<HashMap<String, JoinHandle<()>>>>,
    handler: Arc<StdMutex<Option<Weak<dyn LegacyEventHandler>>>>,
}

#[async_trait]
impl AsyncMessageHandler for BaseControllerHandler {
    async fn handle(&self, payload: Value) -> Result<HandlerResponse, BaseError> {
        let msg_id = payload
            .as_str()
            .ok_or_else(|| {
                build_error(
                    StatusCode::AgentControllerRuntimeError,
                    "error_msg: legacy controller payload is not a string",
                )
            })?
            .to_string();
        let (event, session) = self
            .pending
            .lock()
            .unwrap()
            .remove(&msg_id)
            .ok_or_else(|| {
                build_error(
                    StatusCode::AgentControllerRuntimeError,
                    "error_msg: no pending payload for legacy controller message",
                )
            })?;
        let conversation_id = event.source.conversation_id.clone();

        let handler = self
            .handler
            .lock()
            .unwrap()
            .clone()
            .and_then(|weak| weak.upgrade())
            .ok_or_else(|| {
                build_error(
                    StatusCode::AgentControllerRuntimeError,
                    "error_msg: no event handler wired to legacy controller",
                )
            })?;

        // Spawn `handle_event` so it is abortable (real-time interruption).
        // The result travels through a oneshot; the `JoinHandle` is stored for
        // abort and never awaited (awaiting would move it out of the tracker).
        // On abort the spawned task is killed, `tx` drops, and `rx.await`
        // returns `Err` -> the cancelled map below (java's
        // `InterruptedException` branch).
        let (tx, rx) = tokio::sync::oneshot::channel::<Value>();
        let join_handle = tokio::spawn(async move {
            let v = handler.handle_event(&event, session).await;
            let _ = tx.send(v);
        });
        self.processing_handlers
            .lock()
            .unwrap()
            .insert(conversation_id.clone(), join_handle);

        let result = rx.await;
        // finally-block parity: always drop the tracked handle.
        self.processing_handlers
            .lock()
            .unwrap()
            .remove(&conversation_id);

        match result {
            Ok(value) => Ok(HandlerResponse::Value(value)),
            Err(_) => {
                // Task aborted (real-time interruption) -> cancelled map.
                let mut cancelled = Map::new();
                cancelled.insert("status".into(), Value::String("cancelled".into()));
                cancelled.insert("conversation_id".into(), Value::String(conversation_id));
                Ok(HandlerResponse::Value(Value::Object(cancelled)))
            }
        }
    }
}

/// Topic name for a conversation (mirrors java `topicFor`).
fn topic_for(conversation_id: &str) -> String {
    format!("controller_messages_{}", conversation_id)
}

/// Extract the conversation id from invoke inputs (mirrors java
/// `String.valueOf(inputs.getOrDefault("conversation_id", "default_session"))`).
pub(crate) fn conversation_id_from_inputs(inputs: &Value) -> String {
    match inputs.get("conversation_id") {
        Some(Value::String(s)) => s.clone(),
        Some(other) => other.to_string(),
        None => "default_session".to_string(),
    }
}

/// Render a `Value` as a plain string (java `String.valueOf(Object)`).
fn value_to_string(v: &Value) -> String {
    match v {
        Value::String(s) => s.clone(),
        other => other.to_string(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn topic_for_format() {
        assert_eq!(topic_for("conv-1"), "controller_messages_conv-1");
    }

    #[test]
    fn conversation_id_from_inputs_defaults() {
        assert_eq!(conversation_id_from_inputs(&json!({})), "default_session");
        assert_eq!(
            conversation_id_from_inputs(&json!({"conversation_id": "c1"})),
            "c1"
        );
        assert_eq!(
            conversation_id_from_inputs(&json!({"conversation_id": 42})),
            "42"
        );
    }

    #[test]
    fn create_message_strips_known_keys() {
        let base = BaseController::empty();
        let event = base.create_message(&json!({
            "query": "hello",
            "conversation_id": "conv-1",
            "user_id": "u1",
            "extra": "kept"
        }));
        assert_eq!(event.source.conversation_id, "conv-1");
        assert_eq!(event.source.user_id.as_deref(), Some("u1"));
        assert_eq!(event.content.query.as_deref(), Some("hello"));
        assert_eq!(
            event.content.extensions.get("extra"),
            Some(&Value::String("kept".into()))
        );
        assert!(!event.content.extensions.contains_key("query"));
        assert!(!event.content.extensions.contains_key("conversation_id"));
        assert!(!event.content.extensions.contains_key("user_id"));
    }

    #[tokio::test]
    async fn invoke_routes_to_handler_and_returns_map() {
        struct EchoHandler;
        #[async_trait]
        impl LegacyEventHandler for EchoHandler {
            async fn handle_event(&self, event: &Event, _session: Arc<AgentSessionApi>) -> Value {
                json!({ "echo": event.content.query })
            }
        }
        let base = Arc::new(BaseController::empty());
        // Keep the handler `Arc` alive for the invoke's duration - a `Weak` to
        // a temporary `Arc` would dangle immediately and fail `upgrade()`.
        let handler: Arc<dyn LegacyEventHandler> = Arc::new(EchoHandler);
        base.set_handler(Arc::downgrade(&handler));

        let session = Arc::new(AgentSessionApi::with_id(Some("s1")));
        let result = base
            .invoke(
                &json!({"query": "hi", "conversation_id": "conv-1"}),
                session,
            )
            .await;
        assert_eq!(result.get("echo"), Some(&Value::String("hi".into())));
    }

    #[tokio::test]
    async fn invoke_wraps_non_object_result_in_output() {
        struct ScalarHandler;
        #[async_trait]
        impl LegacyEventHandler for ScalarHandler {
            async fn handle_event(&self, _event: &Event, _session: Arc<AgentSessionApi>) -> Value {
                Value::String("plain".into())
            }
        }
        let base = Arc::new(BaseController::empty());
        let handler: Arc<dyn LegacyEventHandler> = Arc::new(ScalarHandler);
        base.set_handler(Arc::downgrade(&handler));
        let session = Arc::new(AgentSessionApi::with_id(Some("s2")));
        let result = base
            .invoke(&json!({"query": "q", "conversation_id": "conv-2"}), session)
            .await;
        assert_eq!(result.get("output"), Some(&Value::String("plain".into())));
    }

    #[tokio::test]
    async fn send_to_agent_without_group_errors() {
        let base = BaseController::empty();
        let session = Arc::new(AgentSessionApi::with_id(Some("s1")));
        let event =
            Event::create_user_event(Some(Value::String("hi".into())), "c", None, Map::new());
        let err = base
            .send_to_agent("agent-2", event, session)
            .await
            .unwrap_err();
        assert_eq!(err.status(), StatusCode::AgentControllerRuntimeError);
    }

    #[tokio::test]
    async fn send_to_agent_via_group_router() {
        struct EchoRouter;
        #[async_trait]
        impl GroupRouter for EchoRouter {
            async fn send_to_agent(
                &self,
                event: Event,
                agent_id: String,
                _session: Arc<AgentSessionApi>,
            ) -> Result<Value, BaseError> {
                Ok(json!({ "routed_to": agent_id, "query": event.content.query }))
            }
            async fn publish(
                &self,
                _event: Event,
                _session: Arc<AgentSessionApi>,
            ) -> Result<Vec<Value>, BaseError> {
                Ok(vec![json!({"published": true})])
            }
        }
        let base = BaseController::empty();
        base.set_group(Arc::new(EchoRouter));
        let session = Arc::new(AgentSessionApi::with_id(Some("s1")));
        let event =
            Event::create_user_event(Some(Value::String("hi".into())), "c", None, Map::new());
        let result = base.send_to_agent("agent-2", event, session).await.unwrap();
        assert_eq!(
            result.get("routed_to"),
            Some(&Value::String("agent-2".into()))
        );

        let event2 =
            Event::create_user_event(Some(Value::String("hi".into())), "c", None, Map::new());
        let session2 = Arc::new(AgentSessionApi::with_id(Some("s1")));
        let published = base.publish(event2, session2).await.unwrap();
        assert_eq!(published.len(), 1);
        assert_eq!(published[0].get("published"), Some(&Value::Bool(true)));
    }

    #[tokio::test]
    async fn abort_processing_handler_returns_false_when_idle() {
        let base = BaseController::empty();
        assert!(!base.abort_processing_handler("conv-none"));
    }
}
