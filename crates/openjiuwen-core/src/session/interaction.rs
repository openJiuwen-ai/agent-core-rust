use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use std::sync::Arc;

use crate::common::exception::{BaseError, StatusCode, build_error};

/// Interactive input — user feedback for interrupted workflows/tools.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct InteractiveInput {
    #[serde(default)]
    user_inputs: HashMap<String, String>,
    #[serde(default)]
    raw_inputs: Option<serde_json::Value>,
}

impl InteractiveInput {
    pub fn new() -> Self {
        Self {
            user_inputs: HashMap::new(),
            raw_inputs: None,
        }
    }

    pub fn from_raw(raw: &str) -> Self {
        Self {
            user_inputs: HashMap::new(),
            raw_inputs: Some(serde_json::Value::String(raw.to_string())),
        }
    }

    pub fn update(&mut self, component_id: &str, value: &str) {
        self.user_inputs.insert(component_id.to_string(), value.to_string());
    }

    pub fn user_inputs(&self) -> &HashMap<String, String> {
        &self.user_inputs
    }

    pub fn raw_inputs(&self) -> Option<&serde_json::Value> {
        self.raw_inputs.as_ref()
    }
}

/// Error raised when an agent execution is interrupted for user interaction.
///
/// Mirrors Java `com.openjiuwen.core.session.interaction.AgentInterrupt`
/// (extends RuntimeException — here an Execution-class `BaseError` so the
/// ReAct loop can catch it as recoverable). Carried message matches Java's
/// `AgentInterrupt(String message)`.
#[derive(Debug, Clone)]
pub struct AgentInterrupt {
    pub message: Option<String>,
}

impl AgentInterrupt {
    pub fn new() -> Self {
        Self { message: None }
    }

    pub fn with_message(message: impl Into<String>) -> Self {
        Self {
            message: Some(message.into()),
        }
    }

    pub fn message(&self) -> Option<&str> {
        self.message.as_deref()
    }

    /// Convert to a `BaseError` (Execution class — recoverable) so the host
    /// / ReAct loop can inspect it uniformly with other recoverable errors.
    pub fn into_error(self) -> BaseError {
        build_error(
            StatusCode::SessionError,
            self.message.unwrap_or_else(|| "Agent interrupted for user interaction.".to_string()),
        )
    }
}

impl Default for AgentInterrupt {
    fn default() -> Self {
        Self::new()
    }
}

impl std::fmt::Display for AgentInterrupt {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match &self.message {
            Some(m) => write!(f, "AgentInterrupt: {m}"),
            None => write!(f, "AgentInterrupt"),
        }
    }
}

impl std::error::Error for AgentInterrupt {}

/// Simple agent interaction — interrupts agent execution via the checkpointer.
///
/// Mirrors Java `com.openjiuwen.core.session.interaction.SimpleAgentInteraction`.
/// Java casts `agentSession.checkpointer()` to the abstract `Checkpointer` and
/// calls `interruptAgentExecute(session)`, then throws `AgentInterrupt`.
/// Rust's checkpointer has no per-call `interrupt_agent_execute` slot (the
/// save/recover/clear surface is the persistence primitive); interrupt in Rust
/// is modeled as: persist the current snapshot (the "save on interruption" the
/// InMemoryCheckpointer does inside `interruptAgentExecute`), then raise
/// `AgentInterrupt`. The snapshot-build is delegated to the caller via the
/// `AgentSessionApi` (which owns the messages list) — this struct is the thin
/// interrupt façade over the checkpointer + error.
#[derive(Clone)]
pub struct SimpleAgentInteraction {
    checkpointer: Option<Arc<dyn crate::session::checkpointer::Checkpointer>>,
    snapshot_builder: Arc<dyn Fn() -> crate::session::checkpointer::SessionSnapshot + Send + Sync>,
}

impl SimpleAgentInteraction {
    /// Construct with the checkpointer + a snapshot-builder closure. The
    /// builder is invoked at interrupt time to snapshot the live messages
    /// (mirrors Java's `agentStore.save(session)` reading session.state()).
    pub fn new(
        checkpointer: Option<Arc<dyn crate::session::checkpointer::Checkpointer>>,
        snapshot_builder: Arc<dyn Fn() -> crate::session::checkpointer::SessionSnapshot + Send + Sync>,
    ) -> Self {
        Self {
            checkpointer,
            snapshot_builder,
        }
    }

    /// Wait for user inputs by interrupting agent execution: persist the
    /// current snapshot (save-on-interrupt), then raise `AgentInterrupt`.
    ///
    /// This is `async` because the checkpointer save is async. The Java
    /// version is synchronous and throws; Rust returns the `AgentInterrupt`
    /// as `Err` from the await — callers propagate it up as a control-flow
    /// signal (the ReAct loop's outer driver catches it to pause for input).
    pub async fn wait_user_inputs(
        &self,
        session_id: &str,
        message: Option<&str>,
    ) -> Result<(), AgentInterrupt> {
        if let Some(cp) = &self.checkpointer {
            let snap = (self.snapshot_builder)();
            if let Err(e) = cp.save(session_id, &snap).await {
                log::warn!(
                    "SimpleAgentInteraction: checkpointer save-on-interrupt failed (session={}): {}",
                    session_id,
                    e
                );
            }
        }
        Err(match message {
            Some(m) => AgentInterrupt::with_message(m),
            None => AgentInterrupt::new(),
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn interactive_input_raw() {
        let ii = InteractiveInput::from_raw("hello");
        assert_eq!(ii.raw_inputs().unwrap(), &serde_json::json!("hello"));
    }

    #[test]
    fn interactive_input_update() {
        let mut ii = InteractiveInput::new();
        ii.update("comp1", "value1");
        assert_eq!(ii.user_inputs().get("comp1"), Some(&"value1".to_string()));
    }

    #[test]
    fn agent_interrupt_message() {
        let a = AgentInterrupt::with_message("need input");
        assert_eq!(a.message(), Some("need input"));
        let err = a.into_error();
        assert_eq!(err.status(), StatusCode::SessionError);
        assert_eq!(err.message(), "need input");
    }

    #[test]
    fn agent_interrupt_display() {
        let a = AgentInterrupt::with_message("pause");
        assert_eq!(format!("{a}"), "AgentInterrupt: pause");
        let b = AgentInterrupt::new();
        assert_eq!(format!("{b}"), "AgentInterrupt");
    }

    #[tokio::test]
    async fn simple_interaction_raises_interrupt() {
        // No checkpointer — still raises the interrupt (save is skipped).
        let builder: Arc<dyn Fn() -> crate::session::checkpointer::SessionSnapshot + Send + Sync> =
            Arc::new(|| crate::session::checkpointer::SessionSnapshot::from_messages(&[]));
        let interaction = SimpleAgentInteraction::new(None, builder);
        let result = interaction.wait_user_inputs("s1", Some("reply please")).await;
        assert!(result.is_err());
        let interrupt = result.unwrap_err();
        assert_eq!(interrupt.message(), Some("reply please"));
    }

    #[tokio::test]
    async fn simple_interaction_persists_then_interrupts() {
        use crate::session::checkpointer::inmemory::InMemoryCheckpointer;
        use crate::foundation::llm::message::BaseMessage;
        use async_trait::async_trait;
        use std::sync::Mutex;

        // A tiny checkpointer that records save calls (decorates InMemory).
        struct Recording(InMemoryCheckpointer, Mutex<Vec<String>>);

        #[async_trait]
        impl crate::session::checkpointer::Checkpointer for Recording {
            async fn save(
                &self,
                session_id: &str,
                snapshot: &crate::session::checkpointer::SessionSnapshot,
            ) -> Result<(), BaseError> {
                self.1.lock().unwrap().push(session_id.to_string());
                self.0.save(session_id, snapshot).await
            }
            async fn recover(
                &self,
                session_id: &str,
            ) -> Result<Option<crate::session::checkpointer::SessionSnapshot>, BaseError> {
                self.0.recover(session_id).await
            }
            async fn clear(&self, session_id: &str) -> Result<(), BaseError> {
                self.0.clear(session_id).await
            }
        }

        let messages = vec![BaseMessage {
            role: "user".to_string(),
            content: serde_json::Value::String("hi".to_string()),
            name: None,
            tool_call_id: None,
            tool_calls: None,
            reasoning_content: None,
            metadata: None,
        }];
        let messages_for_closure = messages.clone();
        let builder: Arc<dyn Fn() -> crate::session::checkpointer::SessionSnapshot + Send + Sync> =
            Arc::new(move || {
                crate::session::checkpointer::SessionSnapshot::from_messages(&messages_for_closure)
            });
        let recorded = Arc::new(Recording(InMemoryCheckpointer::new(), Mutex::new(Vec::new())));
        let cp: Arc<dyn crate::session::checkpointer::Checkpointer> = recorded.clone();
        let interaction = SimpleAgentInteraction::new(Some(cp), builder);

        let result = interaction.wait_user_inputs("s-int", Some("reply")).await;
        assert!(result.is_err());
        // Save-on-interrupt was called with the right session id.
        assert_eq!(recorded.1.lock().unwrap().as_slice(), &["s-int".to_string()]);
    }
}
