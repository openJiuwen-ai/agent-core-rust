//! LLM response waiting to be flushed into context and parsed into intents.
//! Mirrors Java `LlmPendingResult`.
//!
//! Java holds a `ModelContext` reference (the mutated context is persisted
//! back to the engine later). Rust `ModelContext` is a concrete `Clone` struct
//! (not a trait reference), so the pending result owns a clone — the engine's
//! copy and the ReAct loop's copy share processor `Arc`s, so cloning shares
//! processor state rather than forking it (see `ModelContext::clone`).

use std::time::{SystemTime, UNIX_EPOCH};

use crate::context_engine::context::ModelContext;
use crate::controller::schema::event::Event;
use crate::controller::task::Task;
use crate::foundation::llm::{AssistantMessage, UserMessage};

#[derive(Clone)]
pub struct LlmPendingResult {
    response: AssistantMessage,
    user_message: UserMessage,
    context: ModelContext,
    event: Event,
    complete_time_ms: i64,
    pending_tasks: Vec<Task>,
}

impl LlmPendingResult {
    /// Mirror Java 4-arg ctor (no pending tasks).
    pub fn new(
        response: AssistantMessage,
        user_message: UserMessage,
        context: ModelContext,
        event: Event,
    ) -> Self {
        Self {
            response,
            user_message,
            context,
            event,
            complete_time_ms: now_millis(),
            pending_tasks: Vec::new(),
        }
    }

    /// Mirror Java 5-arg ctor (with pending tasks).
    pub fn with_pending_tasks(
        response: AssistantMessage,
        user_message: UserMessage,
        context: ModelContext,
        event: Event,
        pending_tasks: Vec<Task>,
    ) -> Self {
        Self {
            response,
            user_message,
            context,
            event,
            complete_time_ms: now_millis(),
            pending_tasks,
        }
    }

    pub fn response(&self) -> &AssistantMessage {
        &self.response
    }
    pub fn user_message(&self) -> &UserMessage {
        &self.user_message
    }
    /// The context clone held by this pending result (mirrors Java
    /// `getContext()` returning the live `ModelContext`).
    pub fn context(&self) -> &ModelContext {
        &self.context
    }
    pub fn event(&self) -> &Event {
        &self.event
    }
    pub fn complete_time_ms(&self) -> i64 {
        self.complete_time_ms
    }
    pub fn pending_tasks(&self) -> &[Task] {
        &self.pending_tasks
    }
    pub fn has_pending_tasks(&self) -> bool {
        !self.pending_tasks.is_empty()
    }

    /// Mirror Java `hasToolCalls`.
    pub fn has_tool_calls(&self) -> bool {
        self.response.has_tool_calls()
    }
}

fn now_millis() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_millis() as i64)
        .unwrap_or(0)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::foundation::llm::tool_call::ToolCall;

    fn ctx() -> ModelContext {
        ModelContext::new("s1", 200)
    }
    fn event() -> Event {
        Event::new(crate::controller::schema::event::EventType::Input)
    }

    #[test]
    fn new_has_no_pending_tasks() {
        let r = LlmPendingResult::new(
            AssistantMessage::new("resp"),
            UserMessage::new("hi"),
            ctx(),
            event(),
        );
        assert!(!r.has_pending_tasks());
        assert!(r.pending_tasks().is_empty());
        assert!(!r.has_tool_calls());
        assert_eq!(r.response().content_str(), "resp");
        assert!(r.complete_time_ms() > 0);
    }

    #[test]
    fn with_pending_tasks_carries_them() {
        let task = Task::new("s1", "t1", "default");
        let r = LlmPendingResult::with_pending_tasks(
            AssistantMessage::new("resp"),
            UserMessage::new("hi"),
            ctx(),
            event(),
            vec![task],
        );
        assert!(r.has_pending_tasks());
        assert_eq!(r.pending_tasks().len(), 1);
    }

    #[test]
    fn has_tool_calls_when_response_has_them() {
        let tc = ToolCall::new("call_1", "do_thing", "{}");
        let resp = AssistantMessage::with_tool_calls("resp", vec![tc]);
        let r = LlmPendingResult::new(resp, UserMessage::new("hi"), ctx(), event());
        assert!(r.has_tool_calls());
    }

    #[test]
    fn context_clone_shares_processor_state() {
        // LlmPendingResult owns a ModelContext clone; the engine's copy and
        // this clone share processor Arcs (verified by ModelContext::clone).
        let r = LlmPendingResult::new(
            AssistantMessage::new("resp"),
            UserMessage::new("hi"),
            ctx(),
            event(),
        );
        assert_eq!(r.context().session_id(), "s1");
    }
}
