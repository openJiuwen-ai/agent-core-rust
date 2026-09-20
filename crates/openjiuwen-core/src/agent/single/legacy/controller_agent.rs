//! Legacy controller-driven agent wrapper. Mirrors Java
//! `com.openjiuwen.core.singleagent.legacy.ControllerAgent`.
//!
//! Composes [`LegacyBaseAgent`] (shared state + the context engine) and a
//! [`BaseController`]. The controller is wired to the agent via
//! [`BaseController::setup_from_agent`] (config + the shared context-engine
//! `Arc`), mirroring java `controller.setupFromAgent(this)`.
//!
//! **Divergences:**
//! - **Session type:** java `invoke(inputs, Session)` accepts any `Session`;
//!   rust takes `Option<Arc<AgentSessionApi>>` (`None` => create one from
//!   `conversation_id`). The java "non-`AgentSessionApi` session" branch is not
//!   representable in rust (`Session` is a struct, not a trait) - the legacy
//!   shim has no rust consumer, so this is structural parity only.
//! - **`post_run` stub:** java's `finally { if (session == null)
//!   effectiveSession.postRun(); }` is stubbed - rust `AgentSessionApi::post_run`
//!   requires a `snapshot_builder` the legacy path cannot supply (see
//!   [`crate::agent::single::legacy::task_session::TaskSession::post_run`]).
//! - **`stream` degraded:** java drains `streamOutput` into a list; rust
//!   `AgentSessionApi` exposes no drain, so [`Self::stream`] returns the invoke
//!   result as a single-element vec.

use std::sync::Arc;

use serde_json::Value;

use crate::common::exception::{build_error, BaseError, StatusCode};
use crate::controller::legacy::base_controller::BaseController;
use crate::session::agent_session::{AgentCard, AgentSessionApi};
use crate::agent::single::legacy::base_agent::LegacyBaseAgent;
use crate::agent::single::legacy::config::AgentConfig;

/// Legacy controller-driven agent wrapper.
///
/// Mirrors Java `com.openjiuwen.core.singleagent.legacy.ControllerAgent`
/// (extends `BaseAgent`). Holds the shared base state + a [`BaseController`].
pub struct ControllerAgent {
    /// Shared legacy base state (config, tools, workflows, context engine).
    pub base: LegacyBaseAgent<AgentConfig>,
    controller: Option<Arc<BaseController>>,
}

impl ControllerAgent {
    /// Construct (java `ControllerAgent(agentConfig, controller)`). When a
    /// controller is supplied it is wired to the agent via
    /// [`BaseController::setup_from_agent`] (serialized config + shared
    /// context-engine `Arc`).
    pub fn new(agent_config: AgentConfig, controller: Option<BaseController>) -> Self {
        let base = LegacyBaseAgent::new(agent_config);
        let controller = controller.map(|c| {
            let config_value = serde_json::to_value(&base.agent_config).unwrap_or(Value::Null);
            c.setup_from_agent(config_value, Some(base.context_engine.clone()));
            Arc::new(c)
        });
        Self { base, controller }
    }

    /// The wired controller (java `getController`).
    pub fn get_controller(&self) -> Option<&Arc<BaseController>> {
        self.controller.as_ref()
    }

    /// Replace the controller (java `setController`). Re-wires the new
    /// controller to the agent via `setup_from_agent`.
    pub fn set_controller(&mut self, controller: Option<BaseController>) {
        self.controller = controller.map(|c| {
            let config_value = serde_json::to_value(&self.base.agent_config).unwrap_or(Value::Null);
            c.setup_from_agent(config_value, Some(self.base.context_engine.clone()));
            Arc::new(c)
        });
    }

    /// Resolve the effective session (java `toAgentSession`).
    ///
    /// Returns `(session, owned)`: `owned = true` when the session was created
    /// here (caller passed `None`), signaling the caller to run `post_run`
    /// cleanup (stubbed).
    async fn to_agent_session(
        &self,
        inputs: &Value,
        session: Option<Arc<AgentSessionApi>>,
    ) -> Result<(Arc<AgentSessionApi>, bool), BaseError> {
        if let Some(s) = session {
            return Ok((s, false));
        }
        // java: String.valueOf(inputs.getOrDefault("conversation_id", "default_session")).
        let raw = inputs
            .get("conversation_id")
            .and_then(|v| v.as_str())
            .unwrap_or("default_session");
        let session_id = if raw.is_empty() {
            "default_session"
        } else {
            raw
        };
        let session = AgentSessionApi::create(Some(session_id), None, AgentCard::None);
        // java preRun(inputs) -> rust pre_run(Some(inputs)).
        session.pre_run(Some(inputs)).await?;
        Ok((Arc::new(session), true))
    }

    fn require_controller(&self) -> Result<&Arc<BaseController>, BaseError> {
        self.controller.as_ref().ok_or_else(|| {
            build_error(
                StatusCode::AgentControllerRuntimeError,
                "controller is required for ControllerAgent",
            )
        })
    }

    /// Invoke the controller (java `invoke`). Returns the controller result;
    /// runs (stubbed) `post_run` cleanup when the session was created here.
    pub async fn invoke(
        &self,
        inputs: &Value,
        session: Option<Arc<AgentSessionApi>>,
    ) -> Result<Value, BaseError> {
        let controller = self.require_controller()?;
        let (effective, owned) = self.to_agent_session(inputs, session).await?;
        let result = controller.invoke(inputs, effective.clone()).await;
        if owned {
            // java finally: if (session == null) effectiveSession.postRun().
            log::warn!(
                "ControllerAgent.invoke: post_run cleanup is a stub \
                 (snapshot_builder unavailable on the legacy path)."
            );
        }
        Ok(result)
    }

    /// Streaming invoke (java `stream`).
    ///
    /// **Degraded:** returns the invoke result as a single-element vec (no
    /// `streamOutput` drain - rust `AgentSessionApi` exposes none).
    pub async fn stream(
        &self,
        inputs: &Value,
        session: Option<Arc<AgentSessionApi>>,
    ) -> Result<Vec<Value>, BaseError> {
        let controller = self.require_controller()?;
        let (effective, owned) = self.to_agent_session(inputs, session).await?;
        let result = controller.invoke(inputs, effective.clone()).await;
        let mut outputs = Vec::new();
        // java: effectiveSession.streamOutput(outputs::add); (no rust drain).
        if outputs.is_empty() && !result.is_null() {
            outputs.push(result);
        }
        if owned {
            log::warn!(
                "ControllerAgent.stream: post_run cleanup is a stub \
                 (snapshot_builder unavailable on the legacy path)."
            );
        }
        Ok(outputs)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn new_with_controller_wires_it() {
        let cfg = AgentConfig::default();
        let controller = BaseController::new(Value::Null, None);
        let agent = ControllerAgent::new(cfg, Some(controller));
        assert!(agent.get_controller().is_some());
        // Base context engine is shared (Arc present).
        assert!(agent.base.get_context_engine().try_lock().is_ok());
    }

    #[test]
    fn new_without_controller_leaves_none() {
        let agent = ControllerAgent::new(AgentConfig::default(), None);
        assert!(agent.get_controller().is_none());
    }

    #[tokio::test]
    async fn invoke_without_controller_returns_error() {
        let agent = ControllerAgent::new(AgentConfig::default(), None);
        let inputs = serde_json::json!({"conversation_id": "c-1"});
        let err = agent.invoke(&inputs, None).await.unwrap_err();
        assert_eq!(err.status(), StatusCode::AgentControllerRuntimeError);
    }

    #[tokio::test]
    async fn stream_without_controller_returns_error() {
        let agent = ControllerAgent::new(AgentConfig::default(), None);
        let inputs = serde_json::json!({});
        let err = agent.stream(&inputs, None).await.unwrap_err();
        assert_eq!(err.status(), StatusCode::AgentControllerRuntimeError);
    }

    #[test]
    fn set_controller_swaps_and_wires() {
        let mut agent = ControllerAgent::new(AgentConfig::default(), None);
        assert!(agent.get_controller().is_none());
        agent.set_controller(Some(BaseController::new(Value::Null, None)));
        assert!(agent.get_controller().is_some());
        // Clearing is supported too.
        agent.set_controller(None);
        assert!(agent.get_controller().is_none());
    }
}
