use async_trait::async_trait;

use crate::controller::schema::event::ControllerEvent;

/// Input passed to EventHandler methods.
///
/// `event` is the concrete [`ControllerEvent`] variant (mirrors java's
/// polymorphic `Event` subtype carried by `EventHandlerInput.event`); rust
/// uses an enum so handlers access subclass-specific fields type-safely.
/// `session_id` replaces java's `AgentSessionApi session` (the rust handler
/// looks up the session via the scheduler's sessions map when needed).
#[derive(Debug, Clone)]
pub struct EventHandlerInput {
    pub event: ControllerEvent,
    pub session_id: String,
}

/// EventHandler trait - abstract handler for controller events.
///
/// Each controller type implements different event handlers.
/// For example, a nav controller handles input by creating navigation tasks,
/// while a PC controller creates desktop automation tasks.
///
/// The `Any` supertrait enables a typed downcast at assembly sites that need a
/// concrete handler subtype (mirrors Java `instanceof` checks such as
/// `eventHandler instanceof RoutingEventHandler` in
/// `DuplexController.setEventHandler`): a `&dyn EventHandler` upcasts to a
/// `&dyn Any` (trait upcasting, stable since Rust 1.86), then
/// [`Any::downcast_ref`] resolves the subtype. The base trait stays free of any
/// duplexagent reference - the downcast happens at the call site, preserving
/// layering.
#[async_trait]
pub trait EventHandler: Send + Sync + std::any::Any {
    async fn handle_input(&self, input: EventHandlerInput) -> Option<serde_json::Value>;
    async fn handle_task_interaction(&self, input: EventHandlerInput) -> Option<serde_json::Value>;
    async fn handle_task_completion(&self, input: EventHandlerInput) -> Option<serde_json::Value>;
    async fn handle_task_failed(&self, input: EventHandlerInput) -> Option<serde_json::Value>;
    async fn handle_follow_up(&self, input: EventHandlerInput) -> Option<serde_json::Value>;
}
