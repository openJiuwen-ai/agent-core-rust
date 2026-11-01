//! 回调触发端口（`AgentCallbackFirer`）与转向队列契约（`SteeringQueue`）。

use super::agent_callback_context::AgentCallbackContext;
use super::agent_callback_event::AgentCallbackEvent;

/// Queue contract used by callback contexts for runtime steering.
/// Rust port of Java `SteeringQueue`.
pub trait SteeringQueue: Send + Sync {
    fn push_steering(&self, message: &str);
    fn drain_steering(&self) -> Vec<String>;
}

/// Interface for objects (the agent) that can fire callback events.
/// Rust port of Java `AgentCallbackFirer` — decouples the context from
/// `BaseAgent`.
///
/// Receives a `&mut AgentCallbackContext` so an `on_exception` rail can
/// request a retry (Java's firer gets the same mutable context — rails
/// mutate retry/force-finish/exception state).
///
/// The context's borrow lifetime `'b` is split from its data lifetime `'a`
/// (`'b: 'a`): the firer may borrow the context for a shorter scope than the
/// references the context itself holds. This lets `AgentCallbackContext::fire`
/// hand the firer a `&mut self` whose borrow lifetime is the call's scope,
/// while the data the context points at (agent/session/steering) lives for
/// `'a`.
pub trait AgentCallbackFirer: Send + Sync {
    /// Fire a callback event with the given context. The future is boxed
    /// so the firer can drive multiple async rails.
    fn fire_callback_event<'a, 'b>(
        &'b self,
        event: AgentCallbackEvent,
        ctx: &'b mut AgentCallbackContext<'a>,
    ) -> std::pin::Pin<Box<dyn std::future::Future<Output = ()> + Send + 'b>>
    where
        'a: 'b;
}
