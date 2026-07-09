use async_trait::async_trait;

use crate::controller::schema::event::Event;

/// Input passed to EventHandler methods.
#[derive(Debug, Clone)]
pub struct EventHandlerInput {
    pub event: Event,
    pub session_id: String,
}

/// EventHandler trait — abstract handler for controller events.
///
/// Each controller type implements different event handlers.
/// For example, a nav controller handles input by creating navigation tasks,
/// while a PC controller creates desktop automation tasks.
#[async_trait]
pub trait EventHandler: Send + Sync {
    async fn handle_input(&self, input: EventHandlerInput) -> Option<serde_json::Value>;
    async fn handle_task_interaction(&self, input: EventHandlerInput) -> Option<serde_json::Value>;
    async fn handle_task_completion(&self, input: EventHandlerInput) -> Option<serde_json::Value>;
    async fn handle_task_failed(&self, input: EventHandlerInput) -> Option<serde_json::Value>;
    async fn handle_follow_up(&self, input: EventHandlerInput) -> Option<serde_json::Value>;
}
