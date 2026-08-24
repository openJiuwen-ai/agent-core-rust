//! Parallel-safe event queue with per-topic subscription ref counting.
//!
//! Mirrors java `com.openjiuwen.core.duplexagent.scheduler.ParallelEventQueue`.
//!
//! Unlike the base [`EventQueue`](crate::controller::modules::event_queue::EventQueue)
//! (tokio broadcast channel + spawned handler task, fire-and-forget per topic),
//! this variant stores one ref-counted registration per topic and dispatches
//! **synchronously** to the controller's [`EventHandler`] on `publish_event`
//! (awaiting the handler, mirroring java's blocking `publishEvent`). Ref
//! counting lets multiple concurrent streams on the same session share handlers
//! without tearing a topic down until the *last* stream unsubscribes - the core
//! property the duplex controller relies on for parallel session queries and
//! late async MCP notifications (`ensure_subscribed`).
//!
//! Standalone struct (not a subtype of base `EventQueue`): rust has no
//! inheritance, and the duplex controller holds this concretely, so no shared
//! `EventQueueApi` trait is introduced here (no polymorphic consumer exists;
//! see the module doc for the modeling rationale).

use std::collections::HashMap;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::Arc;

use tokio::sync::{Mutex as TokioMutex, RwLock};

use crate::common::exception::BaseError;
use crate::controller::config::ControllerConfig;
use crate::controller::modules::event_handler::{EventHandler, EventHandlerInput};
use crate::controller::schema::event::{ControllerEvent, EventType};

/// Event types a duplex session subscribes to. Mirrors java
/// `ParallelEventQueue.subscribe` (4 types - `FollowUp` is a rust-only extension
/// of the base `EventQueue` and is not subscribed here, matching java).
const SUBSCRIBED_EVENT_TYPES: [EventType; 4] = [
    EventType::Input,
    EventType::TaskInteraction,
    EventType::TaskCompletion,
    EventType::TaskFailed,
];

/// Parallel-safe event queue with per-topic subscription ref counting.
pub struct ParallelEventQueue {
    config: Arc<RwLock<ControllerConfig>>,
    event_handler: Arc<TokioMutex<Option<Arc<dyn EventHandler>>>>,
    subscriptions: Arc<RwLock<HashMap<String, Arc<TopicRegistration>>>>,
    running: Arc<AtomicBool>,
}

/// A ref-counted subscription for one topic.
///
/// Mirrors java `ParallelEventQueue.TopicRegistration` + `TopicSubscription`
/// flattened into one struct: `refs` counts live subscribers sharing the topic,
/// `active` is cleared on `stop` so an in-flight dispatch on a cloned `Arc`
/// short-circuits if the topic was torn down concurrently (mirrors java
/// `TopicSubscription.active`).
struct TopicRegistration {
    refs: AtomicUsize,
    active: AtomicBool,
}

impl TopicRegistration {
    fn new() -> Arc<Self> {
        Arc::new(Self {
            refs: AtomicUsize::new(1),
            active: AtomicBool::new(true),
        })
    }

    fn stop(&self) {
        self.active.store(false, Ordering::SeqCst);
    }
}

impl ParallelEventQueue {
    /// Mirrors java `ParallelEventQueue(ControllerConfig)`.
    pub fn new(config: ControllerConfig) -> Self {
        Self {
            config: Arc::new(RwLock::new(config)),
            event_handler: Arc::new(TokioMutex::new(None)),
            subscriptions: Arc::new(RwLock::new(HashMap::new())),
            running: Arc::new(AtomicBool::new(false)),
        }
    }

    /// Mirrors java `getConfig`.
    pub async fn get_config(&self) -> ControllerConfig {
        self.config.read().await.clone()
    }

    /// Mirrors java `setConfig`.
    pub async fn set_config(&self, config: ControllerConfig) {
        *self.config.write().await = config;
    }

    /// Mirrors java `setEventHandler`.
    pub async fn set_event_handler(&self, handler: Arc<dyn EventHandler>) {
        *self.event_handler.lock().await = Some(handler);
    }

    /// Mirrors java `start`.
    pub fn start(&self) {
        self.running.store(true, Ordering::SeqCst);
    }

    /// Mirrors java `stop`: mark not running, stop every subscription, clear
    /// the topic map.
    pub async fn stop(&self) {
        self.running.store(false, Ordering::SeqCst);
        let mut subs = self.subscriptions.write().await;
        for reg in subs.values() {
            reg.stop();
        }
        subs.clear();
    }

    /// Mirrors java `unsubscribeAll` (delegates to `stop`).
    pub async fn unsubscribe_all(&self) {
        self.stop().await;
    }

    /// Whether the queue is currently running.
    pub fn is_running(&self) -> bool {
        self.running.load(Ordering::SeqCst)
    }

    /// Subscribe to all duplex event types for a given agent + session.
    /// Mirrors java `subscribe` (idempotent per topic: a second subscribe for
    /// the same topic increments the ref count rather than replacing it).
    pub async fn subscribe(&self, agent_id: &str, session_id: &str) -> Result<(), BaseError> {
        for et in &SUBSCRIBED_EVENT_TYPES {
            let topic = Self::topic_key(agent_id, session_id, *et);
            self.subscribe_event(&topic).await;
        }
        Ok(())
    }

    /// Ensures topics exist after a chat stream has unsubscribed (late async
    /// MCP notify). Mirrors java `ensureSubscribed`: if the input topic is gone,
    /// re-subscribe.
    pub async fn ensure_subscribed(&self, agent_id: &str, session_id: &str) {
        let input_topic = Self::topic_key(agent_id, session_id, EventType::Input);
        let exists = self.subscriptions.read().await.contains_key(&input_topic);
        if !exists {
            let _ = self.subscribe(agent_id, session_id).await;
        }
    }

    /// Unsubscribe from all duplex event types for a given agent + session.
    /// Mirrors java `unsubscribe`: decrements each topic's ref count, tearing
    /// the topic down only when the last subscriber leaves.
    pub async fn unsubscribe(&self, agent_id: &str, session_id: &str) {
        for et in &SUBSCRIBED_EVENT_TYPES {
            let topic = Self::topic_key(agent_id, session_id, *et);
            self.unsubscribe_event(&topic).await;
        }
    }

    /// Synchronous publish - dispatches the event to the topic's handler and
    /// awaits it. Mirrors java `publishEvent` (which blocks until the handler
    /// returns). A missing topic logs a warning and drops the event (java
    /// behavior), returning `Ok`.
    pub async fn publish_event(
        &self,
        agent_id: &str,
        session_id: &str,
        event: ControllerEvent,
    ) -> Result<(), BaseError> {
        let event_type = event.event_type();
        let topic = Self::topic_key(agent_id, session_id, event_type);

        // Clone the registration Arc out and drop the read guard before
        // awaiting the handler (never hold the subscriptions lock across the
        // handler await).
        let reg = self.subscriptions.read().await.get(&topic).cloned();
        let reg = match reg {
            Some(r) => r,
            None => {
                log::warn!(
                    "ParallelEventQueue: no subscription for topic {}, event dropped",
                    topic
                );
                return Ok(());
            }
        };

        let input = EventHandlerInput {
            event,
            session_id: session_id.to_string(),
        };
        self.dispatch(event_type, input, &reg).await;
        Ok(())
    }

    /// Ref count for a topic (0 if absent). Mirrors java `getTopicRefCount`
    /// (package-private; exposed for tests + diagnostics).
    pub async fn get_topic_ref_count(&self, topic: &str) -> usize {
        self.subscriptions
            .read()
            .await
            .get(topic)
            .map(|r| r.refs.load(Ordering::SeqCst))
            .unwrap_or(0)
    }

    /// Dispatch `input` to the controller's current handler for `event_type`,
    /// unless the topic registration was torn down (`active == false`).
    /// Mirrors java `TopicSubscription.dispatch` reading the live
    /// `eventHandler` field at invocation time (a handler set after `subscribe`
    /// is honored).
    async fn dispatch(
        &self,
        event_type: EventType,
        input: EventHandlerInput,
        reg: &Arc<TopicRegistration>,
    ) {
        if !reg.active.load(Ordering::SeqCst) {
            return;
        }

        // Clone the handler Arc out and drop the mutex guard before awaiting.
        let handler = self.event_handler.lock().await.clone();
        let handler = match handler {
            Some(h) => h,
            None => {
                log::warn!(
                    "ParallelEventQueue: no event handler set; dropping {} event",
                    event_type.as_str()
                );
                return;
            }
        };

        match event_type {
            EventType::Input => {
                let _ = handler.handle_input(input).await;
            }
            EventType::TaskInteraction => {
                let _ = handler.handle_task_interaction(input).await;
            }
            EventType::TaskCompletion => {
                let _ = handler.handle_task_completion(input).await;
            }
            EventType::TaskFailed => {
                let _ = handler.handle_task_failed(input).await;
            }
            EventType::FollowUp => {
                let _ = handler.handle_follow_up(input).await;
            }
        }
    }

    /// Increment the ref count for `topic`, creating the registration on first
    /// subscribe. Mirrors java `subscribeEvent`.
    async fn subscribe_event(&self, topic: &str) {
        let mut subs = self.subscriptions.write().await;
        if let Some(reg) = subs.get(topic) {
            reg.refs.fetch_add(1, Ordering::SeqCst);
        } else {
            subs.insert(topic.to_string(), TopicRegistration::new());
        }
    }

    /// Decrement the ref count for `topic`, tearing it down (stop + remove)
    /// when the last subscriber leaves. Mirrors java `unsubscribeEvent`.
    async fn unsubscribe_event(&self, topic: &str) {
        let mut subs = self.subscriptions.write().await;
        if let Some(reg) = subs.get(topic) {
            // `fetch_sub` returns the value before subtraction. If that was 1,
            // this is the last subscriber.
            let prev = reg.refs.fetch_sub(1, Ordering::SeqCst);
            if prev <= 1 {
                reg.stop();
                subs.remove(topic);
            }
        }
    }

    /// Same topic format as the base `EventQueue::build_topic`
    /// (`{agent_id}_{session_id}_{event_type}`). Named to mirror java
    /// `topicKey`.
    pub(crate) fn topic_key(agent_id: &str, session_id: &str, event_type: EventType) -> String {
        format!("{}_{}_{}", agent_id, session_id, event_type.as_str())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::controller::schema::event::InputEvent;
    use async_trait::async_trait;

    /// EventHandler that counts `handle_input` invocations.
    struct CountingHandler {
        input_calls: Arc<AtomicUsize>,
    }

    #[async_trait]
    impl EventHandler for CountingHandler {
        async fn handle_input(&self, _input: EventHandlerInput) -> Option<serde_json::Value> {
            self.input_calls.fetch_add(1, Ordering::SeqCst);
            Some(serde_json::json!({"status": "handled"}))
        }
        async fn handle_task_interaction(
            &self,
            _input: EventHandlerInput,
        ) -> Option<serde_json::Value> {
            None
        }
        async fn handle_task_completion(
            &self,
            _input: EventHandlerInput,
        ) -> Option<serde_json::Value> {
            None
        }
        async fn handle_task_failed(&self, _input: EventHandlerInput) -> Option<serde_json::Value> {
            None
        }
        async fn handle_follow_up(&self, _input: EventHandlerInput) -> Option<serde_json::Value> {
            None
        }
    }

    fn make_queue() -> ParallelEventQueue {
        ParallelEventQueue::new(ControllerConfig::default())
    }

    fn input_event(text: &str) -> ControllerEvent {
        ControllerEvent::Input(InputEvent::from_text(text))
    }

    #[tokio::test]
    async fn subscribe_and_publish() {
        let q = make_queue();
        let calls = Arc::new(AtomicUsize::new(0));
        q.set_event_handler(Arc::new(CountingHandler {
            input_calls: calls.clone(),
        }))
        .await;

        q.subscribe("a", "s").await.unwrap();
        q.publish_event("a", "s", input_event("hi")).await.unwrap();
        assert_eq!(calls.load(Ordering::SeqCst), 1);
    }

    #[tokio::test]
    async fn publish_without_subscriber_is_ok() {
        let q = make_queue();
        // No subscribe - publish must not error (java warns + drops).
        let r = q.publish_event("a", "s", input_event("hi")).await;
        assert!(r.is_ok());
    }

    #[tokio::test]
    async fn ref_counting_shared_handlers() {
        let q = make_queue();
        let calls = Arc::new(AtomicUsize::new(0));
        q.set_event_handler(Arc::new(CountingHandler {
            input_calls: calls.clone(),
        }))
        .await;
        let input_topic = ParallelEventQueue::topic_key("a", "s", EventType::Input);

        // First stream subscribes.
        q.subscribe("a", "s").await.unwrap();
        assert_eq!(q.get_topic_ref_count(&input_topic).await, 1);

        // A second concurrent stream subscribes - ref count goes to 2, topic
        // is shared (not replaced).
        q.subscribe("a", "s").await.unwrap();
        assert_eq!(q.get_topic_ref_count(&input_topic).await, 2);

        // Publish dispatches exactly once (shared handler).
        q.publish_event("a", "s", input_event("hi")).await.unwrap();
        assert_eq!(calls.load(Ordering::SeqCst), 1);

        // One stream leaves - topic stays alive, publish still dispatches.
        q.unsubscribe("a", "s").await;
        assert_eq!(q.get_topic_ref_count(&input_topic).await, 1);
        q.publish_event("a", "s", input_event("hi2")).await.unwrap();
        assert_eq!(calls.load(Ordering::SeqCst), 2);

        // Last stream leaves - topic torn down, publish drops the event.
        q.unsubscribe("a", "s").await;
        assert_eq!(q.get_topic_ref_count(&input_topic).await, 0);
        q.publish_event("a", "s", input_event("hi3")).await.unwrap();
        assert_eq!(calls.load(Ordering::SeqCst), 2);
    }

    #[tokio::test]
    async fn ensure_subscribed_recreates_and_is_idempotent() {
        let q = make_queue();
        q.set_event_handler(Arc::new(CountingHandler {
            input_calls: Arc::new(AtomicUsize::new(0)),
        }))
        .await;
        let input_topic = ParallelEventQueue::topic_key("a", "s", EventType::Input);

        q.subscribe("a", "s").await.unwrap();
        q.unsubscribe("a", "s").await;
        assert_eq!(q.get_topic_ref_count(&input_topic).await, 0);

        // After teardown, ensure_subscribed recreates the topic.
        q.ensure_subscribed("a", "s").await;
        assert_eq!(q.get_topic_ref_count(&input_topic).await, 1);

        // Already subscribed - ensure_subscribed must NOT bump the ref count.
        q.ensure_subscribed("a", "s").await;
        assert_eq!(q.get_topic_ref_count(&input_topic).await, 1);
    }

    #[tokio::test]
    async fn start_stop_lifecycle() {
        let q = make_queue();
        assert!(!q.is_running());

        q.start();
        assert!(q.is_running());

        q.subscribe("a", "s").await.unwrap();
        let input_topic = ParallelEventQueue::topic_key("a", "s", EventType::Input);
        assert_eq!(q.get_topic_ref_count(&input_topic).await, 1);

        q.stop().await;
        assert!(!q.is_running());
        // stop tears down all topics.
        assert_eq!(q.get_topic_ref_count(&input_topic).await, 0);
    }

    #[tokio::test]
    async fn unsubscribe_all_clears_topics() {
        let q = make_queue();
        q.subscribe("a", "s").await.unwrap();
        let input_topic = ParallelEventQueue::topic_key("a", "s", EventType::Input);
        assert_eq!(q.get_topic_ref_count(&input_topic).await, 1);

        q.unsubscribe_all().await;
        assert_eq!(q.get_topic_ref_count(&input_topic).await, 0);
    }

    #[tokio::test]
    async fn config_get_set() {
        let q = make_queue();
        let mut cfg = q.get_config().await;
        let original = cfg.event_queue_size;
        cfg.event_queue_size = original + 10;
        q.set_config(cfg).await;
        assert_eq!(q.get_config().await.event_queue_size, original + 10);
    }

    #[tokio::test]
    async fn handler_set_after_subscribe_is_honored() {
        // Mirrors java: subscribe captures the live field, so a handler set
        // after subscribe still receives dispatches.
        let q = make_queue();
        q.subscribe("a", "s").await.unwrap();
        let calls = Arc::new(AtomicUsize::new(0));
        q.set_event_handler(Arc::new(CountingHandler {
            input_calls: calls.clone(),
        }))
        .await;
        q.publish_event("a", "s", input_event("hi")).await.unwrap();
        assert_eq!(calls.load(Ordering::SeqCst), 1);
    }

    #[tokio::test]
    async fn dispatch_without_handler_drops_silently() {
        let q = make_queue();
        q.subscribe("a", "s").await.unwrap();
        // No handler set - publish must not error and must not panic.
        let r = q.publish_event("a", "s", input_event("hi")).await;
        assert!(r.is_ok());
    }
}
