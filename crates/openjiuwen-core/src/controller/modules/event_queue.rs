use std::collections::HashMap;
use std::sync::Arc;
use tokio::sync::{broadcast, Mutex as TokioMutex, RwLock};

use crate::common::exception::{BaseError, StatusCode, build_error};
use crate::controller::config::ControllerConfig;
use crate::controller::modules::event_handler::{EventHandler, EventHandlerInput};
use crate::controller::schema::event::{Event, EventType};

/// Message published through the event queue.
#[derive(Debug, Clone)]
pub struct QueueMessage {
    pub event: Event,
    pub session_id: String,
}

/// EventQueue — pub/sub system using tokio broadcast channels.
///
/// Topic format: `{agent_id}_{session_id}_{event_type}`
/// Each topic has its own broadcast channel.
/// When subscribing, a handler task is spawned that reads from the broadcast
/// channel and calls the appropriate EventHandler method.
///
/// For synchronous publish_event (wait for handler), we use a separate
/// oneshot channel that's created per call and tracked alongside the message.
pub struct EventQueue {
    config: ControllerConfig,
    channels: Arc<RwLock<HashMap<String, broadcast::Sender<QueueMessage>>>>,
    handler: Arc<TokioMutex<Option<Arc<dyn EventHandler>>>>,
}

impl EventQueue {
    pub fn new(config: ControllerConfig) -> Self {
        Self {
            config,
            channels: Arc::new(RwLock::new(HashMap::new())),
            handler: Arc::new(TokioMutex::new(None)),
        }
    }

    pub async fn set_event_handler(&self, handler: Arc<dyn EventHandler>) {
        let mut h = self.handler.lock().await;
        *h = Some(handler);
    }

    fn build_topic(agent_id: &str, session_id: &str, event_type: EventType) -> String {
        format!("{}_{}_{}", agent_id, session_id, event_type.as_str())
    }

    /// Subscribe to all event types for a given agent + session.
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
        let mut channels = self.channels.write().await;
        if !channels.contains_key(topic) {
            let (tx, _) = broadcast::channel(self.config.event_queue_size as usize);
            channels.insert(topic.to_string(), tx);
        }

        // Spawn handler task for this topic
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
                    let result = match msg.event.event_type {
                        EventType::Input => handler.handle_input(input).await,
                        EventType::TaskInteraction => handler.handle_task_interaction(input).await,
                        EventType::TaskCompletion => handler.handle_task_completion(input).await,
                        EventType::TaskFailed => handler.handle_task_failed(input).await,
                        EventType::FollowUp => handler.handle_follow_up(input).await,
                    };
                    log::debug!("Event {} handled for session {}", msg.event.event_type.as_str(), msg.session_id);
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

    /// Synchronous publish — sends event and waits briefly for handler processing.
    /// Note: in this Rust implementation, broadcast is fire-and-forget by default.
    /// For true synchronous handling, the handler task reads from the broadcast
    /// channel and processes the event. We wait a small delay to allow processing.
    pub async fn publish_event(
        &self,
        agent_id: &str,
        session_id: &str,
        event: Event,
    ) -> Result<(), BaseError> {
        let topic = Self::build_topic(agent_id, session_id, event.event_type);

        let msg = QueueMessage {
            event,
            session_id: session_id.to_string(),
        };

        let channels = self.channels.read().await;
        if let Some(tx) = channels.get(&topic) {
            tx.send(msg).map_err(|_| build_error(StatusCode::AgentControllerEventQueueError, "event publish failed"))?;
        } else {
            log::warn!("No subscriber for topic {}", topic);
        }

        // Give handler task time to process the event
        tokio::time::sleep(tokio::time::Duration::from_millis(50)).await;

        Ok(())
    }

    /// Fire-and-forget publish — does not wait for handler.
    pub async fn publish_event_async(
        &self,
        agent_id: &str,
        session_id: &str,
        event: Event,
    ) -> Result<(), BaseError> {
        let topic = Self::build_topic(agent_id, session_id, event.event_type);

        let msg = QueueMessage {
            event,
            session_id: session_id.to_string(),
        };

        let channels = self.channels.read().await;
        if let Some(tx) = channels.get(&topic) {
            tx.send(msg).map_err(|_| build_error(StatusCode::AgentControllerEventQueueError, "event publish failed"))?;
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
        async fn handle_task_interaction(&self, _input: EventHandlerInput) -> Option<serde_json::Value> { None }
        async fn handle_task_completion(&self, _input: EventHandlerInput) -> Option<serde_json::Value> { None }
        async fn handle_task_failed(&self, _input: EventHandlerInput) -> Option<serde_json::Value> { None }
        async fn handle_follow_up(&self, _input: EventHandlerInput) -> Option<serde_json::Value> { None }
    }

    #[tokio::test]
    async fn subscribe_and_publish() {
        let eq = EventQueue::new(ControllerConfig::default());
        eq.set_event_handler(Arc::new(MockEventHandler)).await;

        eq.subscribe("agent1", "session1").await.unwrap();

        let event = Event::new(EventType::Input);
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
        let event = Event::new(EventType::Input);
        let result = eq.publish_event("agent1", "session1", event).await;
        assert!(result.is_ok());
    }
}
