use std::collections::HashMap;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;
use tokio::sync::{broadcast, Mutex as TokioMutex, RwLock};

use crate::common::exception::{build_error, BaseError, StatusCode};
use crate::controller::config::ControllerConfig;
use crate::controller::modules::event_handler::{EventHandler, EventHandlerInput};
use crate::controller::schema::event::{ControllerEvent, Event, EventType, InputEvent};

/// Message published through the event queue.
#[derive(Debug, Clone)]
pub struct QueueMessage {
    pub event: ControllerEvent,
    pub session_id: String,
}

/// EventQueue - pub/sub system using tokio broadcast channels.
///
/// Topic format: `{agent_id}_{session_id}_{event_type}`. Each topic has its
/// own broadcast channel. When subscribing, a handler task is spawned that
/// reads from the broadcast channel and calls the appropriate EventHandler
/// method.
///
/// Mirrors java `com.openjiuwen.core.controller.modules.EventQueue`. Unlike
/// java's synchronous `publishEvent` (which invokes the handler inline), the
/// rust implementation dispatches via a broadcast channel + spawned handler
/// task; `publish_event` waits briefly (50ms) to allow processing, while
/// `publish_event_async` is fire-and-forget.
///
/// `config` is held in an `Arc<RwLock<ControllerConfig>>` so `set_config` can
/// mutate it through an `Arc<EventQueue>` (mirrors java `setConfig`).
pub struct EventQueue {
    config: Arc<RwLock<ControllerConfig>>,
    channels: Arc<RwLock<HashMap<String, broadcast::Sender<QueueMessage>>>>,
    handler: Arc<TokioMutex<Option<Arc<dyn EventHandler>>>>,
    running: Arc<AtomicBool>,
}

impl EventQueue {
    pub fn new(config: ControllerConfig) -> Self {
        Self {
            config: Arc::new(RwLock::new(config)),
            channels: Arc::new(RwLock::new(HashMap::new())),
            handler: Arc::new(TokioMutex::new(None)),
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

    pub async fn set_event_handler(&self, handler: Arc<dyn EventHandler>) {
        let mut h = self.handler.lock().await;
        *h = Some(handler);
    }

    /// Mirrors java `start`: mark the queue as running.
    pub fn start(&self) {
        self.running.store(true, Ordering::SeqCst);
    }

    /// Mirrors java `stop`: mark as not running and clear all subscriptions
    /// (dropping the broadcast senders ends the spawned handler tasks).
    pub async fn stop(&self) {
        self.running.store(false, Ordering::SeqCst);
        let mut channels = self.channels.write().await;
        channels.clear();
    }

    /// Mirrors java `unsubscribeAll` (which delegates to `stop`).
    pub async fn unsubscribe_all(&self) {
        self.stop().await;
    }

    /// Whether the queue is currently running.
    pub fn is_running(&self) -> bool {
        self.running.load(Ordering::SeqCst)
    }

    fn build_topic(agent_id: &str, session_id: &str, event_type: EventType) -> String {
        format!("{}_{}_{}", agent_id, session_id, event_type.as_str())
    }

    /// Subscribe to all event types for a given agent + session.
    ///
    /// Rust subscribes to 5 event types (java subscribes 4 - the rust
    /// `FollowUp` variant is a rust-only extension; see
    /// [`EventType::FollowUp`]).
    pub async fn subscribe(&self, agent_id: &str, session_id: &str) -> Result<(), BaseError> {
        let event_types = [
            EventType::Input,
            EventType::TaskInteraction,
            EventType::TaskCompletion,
            EventType::TaskFailed,
            EventType::FollowUp,
        ];

        for et in &event_types {
            let topic = Self::build_topic(agent_id, session_id, *et);
            self.subscribe_topic(&topic).await?;
        }

        Ok(())
    }

    async fn subscribe_topic(&self, topic: &str) -> Result<(), BaseError> {
        let queue_size = self.config.read().await.event_queue_size as usize;
        let mut channels = self.channels.write().await;
        if !channels.contains_key(topic) {
            let (tx, _) = broadcast::channel(queue_size);
            channels.insert(topic.to_string(), tx);
        }

        // Spawn handler task for this topic.
        let rx = channels.get(topic).unwrap().subscribe();
        let handler = self.handler.clone();

        tokio::spawn(async move {
            let mut rx = rx;
            while let Ok(msg) = rx.recv().await {
                let h = handler.lock().await;
                if let Some(handler) = h.as_ref() {
                    let input = EventHandlerInput {
                        event: msg.event.clone(),
                        session_id: msg.session_id.clone(),
                    };
                    let _result = match msg.event.event_type() {
                        EventType::Input => handler.handle_input(input).await,
                        EventType::TaskInteraction => handler.handle_task_interaction(input).await,
                        EventType::TaskCompletion => handler.handle_task_completion(input).await,
                        EventType::TaskFailed => handler.handle_task_failed(input).await,
                        EventType::FollowUp => handler.handle_follow_up(input).await,
                    };
                    log::debug!(
                        "Event {} handled for session {}",
                        msg.event.event_type().as_str(),
                        msg.session_id
                    );
                }
            }
        });

        Ok(())
    }

    /// Unsubscribe from all event types for a given agent + session.
    pub async fn unsubscribe(&self, agent_id: &str, session_id: &str) {
        let event_types = [
            EventType::Input,
            EventType::TaskInteraction,
            EventType::TaskCompletion,
            EventType::TaskFailed,
            EventType::FollowUp,
        ];

        let mut channels = self.channels.write().await;
        for et in &event_types {
            let topic = Self::build_topic(agent_id, session_id, *et);
            channels.remove(&topic);
        }
    }

    /// Synchronous publish - sends event and waits briefly for handler
    /// processing. Mirrors java `publishEvent` (which blocks until the handler
    /// finishes); here we dispatch via broadcast and wait a small delay.
    pub async fn publish_event(
        &self,
        agent_id: &str,
        session_id: &str,
        event: ControllerEvent,
    ) -> Result<(), BaseError> {
        let topic = Self::build_topic(agent_id, session_id, event.event_type());

        let msg = QueueMessage {
            event,
            session_id: session_id.to_string(),
        };

        let channels = self.channels.read().await;
        if let Some(tx) = channels.get(&topic) {
            tx.send(msg).map_err(|_| {
                build_error(
                    StatusCode::AgentControllerEventQueueError,
                    "event publish failed",
                )
            })?;
        } else {
            log::warn!("No subscriber for topic {}", topic);
        }

        // Give handler task time to process the event.
        tokio::time::sleep(tokio::time::Duration::from_millis(50)).await;

        Ok(())
    }

    /// Fire-and-forget publish - does not wait for handler.
    pub async fn publish_event_async(
        &self,
        agent_id: &str,
        session_id: &str,
        event: ControllerEvent,
    ) -> Result<(), BaseError> {
        let topic = Self::build_topic(agent_id, session_id, event.event_type());

        let msg = QueueMessage {
            event,
            session_id: session_id.to_string(),
        };

        let channels = self.channels.read().await;
        if let Some(tx) = channels.get(&topic) {
            tx.send(msg).map_err(|_| {
                build_error(
                    StatusCode::AgentControllerEventQueueError,
                    "event publish failed",
                )
            })?;
        }

        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use async_trait::async_trait;

    struct MockEventHandler;

    #[async_trait]
    impl EventHandler for MockEventHandler {
        async fn handle_input(&self, _input: EventHandlerInput) -> Option<serde_json::Value> {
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

    #[tokio::test]
    async fn subscribe_and_publish() {
        let eq = EventQueue::new(ControllerConfig::default());
        eq.set_event_handler(Arc::new(MockEventHandler)).await;

        eq.subscribe("agent1", "session1").await.unwrap();

        let event = ControllerEvent::Input(InputEvent::from_text("hello"));
        eq.publish_event("agent1", "session1", event).await.unwrap();
    }

    #[tokio::test]
    async fn unsubscribe() {
        let eq = EventQueue::new(ControllerConfig::default());
        eq.set_event_handler(Arc::new(MockEventHandler)).await;

        eq.subscribe("agent1", "session1").await.unwrap();
        eq.unsubscribe("agent1", "session1").await;

        let channels = eq.channels.read().await;
        assert!(channels.is_empty());
    }

    #[tokio::test]
    async fn publish_without_subscriber() {
        let eq = EventQueue::new(ControllerConfig::default());
        let event = ControllerEvent::Input(InputEvent::from_text("hello"));
        let result = eq.publish_event("agent1", "session1", event).await;
        assert!(result.is_ok());
    }

    #[tokio::test]
    async fn start_stop_lifecycle() {
        let eq = EventQueue::new(ControllerConfig::default());
        assert!(!eq.is_running());

        eq.start();
        assert!(eq.is_running());

        eq.subscribe("a", "s").await.unwrap();
        {
            let channels = eq.channels.read().await;
            assert!(!channels.is_empty());
        }

        eq.stop().await;
        assert!(!eq.is_running());
        let channels = eq.channels.read().await;
        assert!(channels.is_empty());
    }

    #[tokio::test]
    async fn unsubscribe_all_clears_channels() {
        let eq = EventQueue::new(ControllerConfig::default());
        eq.subscribe("a", "s").await.unwrap();
        assert!(!eq.channels.read().await.is_empty());

        eq.unsubscribe_all().await;
        assert!(eq.channels.read().await.is_empty());
    }

    #[tokio::test]
    async fn config_get_set() {
        let eq = EventQueue::new(ControllerConfig::default());
        let mut cfg = eq.get_config().await;
        let original = cfg.event_queue_size;
        cfg.event_queue_size = original + 10;
        eq.set_config(cfg).await;
        assert_eq!(eq.get_config().await.event_queue_size, original + 10);
    }
}
