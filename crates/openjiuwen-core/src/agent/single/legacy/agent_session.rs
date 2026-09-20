//! Legacy agent session factory. Mirrors Java
//! `com.openjiuwen.core.singleagent.legacy.AgentSession`.

use std::collections::HashMap;

use crate::common::exception::BaseError;
use crate::session::agent_session::{AgentCard, AgentSessionApi};
use crate::session::checkpointer::{CheckpointerFactory, SharedCheckpointer};

/// Legacy agent session factory (`@Deprecated`).
///
/// Mirrors Java `com.openjiuwen.core.singleagent.legacy.AgentSession`. Owns a
/// default [`SharedCheckpointer`] and produces prepared [`AgentSessionApi`]
/// instances via [`pre_run`](Self::pre_run). Use `AgentSessionApi` directly in
/// modern code.
pub struct AgentSession {
    checkpointer: SharedCheckpointer,
}

impl AgentSession {
    /// Create a legacy agent session with the default checkpointer (java
    /// `CheckpointerFactory.getCheckpointer()`).
    pub fn new() -> Self {
        Self {
            // java no-arg getCheckpointer() -> rust get_checkpointer(None)
            // (default in-memory singleton).
            checkpointer: CheckpointerFactory::get_checkpointer(None),
        }
    }

    /// Create and prepare a session for execution (java `preRun`).
    ///
    /// Creates an [`AgentSessionApi`] for `session_id` (defaulting to
    /// `"default_session"` when empty, matching java) and runs the pre-run
    /// hook (recovers any prior snapshot + seeds inputs into state).
    pub async fn pre_run(
        &self,
        session_id: &str,
        inputs: Option<&HashMap<String, serde_json::Value>>,
    ) -> Result<AgentSessionApi, BaseError> {
        let sid = if session_id.is_empty() {
            "default_session"
        } else {
            session_id
        };
        let session = AgentSessionApi::create(Some(sid), None, AgentCard::None);
        // java preRun(Map<String,Object>) -> rust pre_run(Option<&Value>):
        // convert the map to a JSON object (None when absent/empty).
        let inputs_value = match inputs {
            Some(m) if !m.is_empty() => serde_json::to_value(m).ok(),
            _ => None,
        };
        session.pre_run(inputs_value.as_ref()).await?;
        Ok(session)
    }

    /// Release session resources (java `release`).
    ///
    /// Delegates to the checkpointer. `SharedCheckpointer` is never `None`
    /// (it is an `Arc`), so the java null-guard is unnecessary here.
    pub async fn release(&self, session_id: &str) -> Result<(), BaseError> {
        self.checkpointer.release(session_id).await
    }
}

impl Default for AgentSession {
    fn default() -> Self {
        Self::new()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn pre_run_creates_session_with_id() {
        let s = AgentSession::new();
        let session = s.pre_run("sess-1", None).await.unwrap();
        assert_eq!(session.session_id(), "sess-1");
    }

    #[tokio::test]
    async fn pre_run_defaults_empty_session_id() {
        // java: sessionId == null || isEmpty() -> "default_session".
        let s = AgentSession::new();
        let session = s.pre_run("", None).await.unwrap();
        assert_eq!(session.session_id(), "default_session");
    }

    #[tokio::test]
    async fn pre_run_seeds_inputs_from_map() {
        let s = AgentSession::new();
        let mut inputs = HashMap::new();
        inputs.insert("q".to_string(), serde_json::json!("hello"));
        let session = s.pre_run("sess-2", Some(&inputs)).await.unwrap();
        assert_eq!(session.session_id(), "sess-2");
    }
}
