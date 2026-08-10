//! Duplex controller configuration: matcher parallel coordination and routing
//! defaults. Mirrors Java `DuplexControllerConfig extends ControllerConfig`.
//!
//! Rust has no class inheritance, so the Java subclass is ported as
//! **composition**: [`DuplexControllerConfig`] owns a `base: ControllerConfig`
//! plus the duplex-specific fields. `default_task_type` lives on the duplex
//! config itself (gold declares `defaultTaskType` on the subclass; gold
//! `ControllerConfig` has no such field), keeping `base` identical to gold
//! `ControllerConfig`.

use crate::common::exception::{BaseError, StatusCode, build_error};
use crate::controller::config::ControllerConfig;

const DEFAULT_TASK_TYPE: &str = "default_task_type";

fn default_default_task_type() -> String {
    DEFAULT_TASK_TYPE.to_string()
}

/// Rail role for the built-in duplex delegation rail bundle. Mirrors Java
/// `DuplexControllerConfig.RailRole` (gold: `NONE`/`HOST`/`WORKER`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum RailRole {
    /// Do not auto-install host/worker delegation rails.
    None,
    /// SA / host: `forHost()`.
    Host,
    /// DA / worker: `forWorkerUaAtomicity` when session UA is enabled.
    Worker,
}

impl Default for RailRole {
    fn default() -> Self {
        RailRole::None
    }
}

/// Worker background history mode. Mirrors Java
/// `DuplexControllerConfig.WorkerBgHistoryMode` (gold:
/// `ISOLATED`/`FULL_SESSION`/`SINCE_PLACEHOLDER`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum WorkerBgHistoryMode {
    Isolated,
    FullSession,
    SincePlaceholder,
}

impl Default for WorkerBgHistoryMode {
    fn default() -> Self {
        WorkerBgHistoryMode::Isolated
    }
}

/// Duplex controller config (composition over `ControllerConfig`).
#[derive(Debug, Clone, serde::Serialize, serde::Deserialize)]
pub struct DuplexControllerConfig {
    pub base: ControllerConfig,
    /// Default task type (gold `DuplexControllerConfig.defaultTaskType`,
    /// default `"default_task_type"`). Owned by the duplex config, not the
    /// base — gold declares it on the subclass, and gold `ControllerConfig`
    /// has no such field.
    #[serde(default = "default_default_task_type")]
    pub default_task_type: String,
    pub enable_parallel_coordination: bool,
    pub enable_immediate_matcher_tool_dispatch: bool,
    /// When true, multiple queries may run concurrently within the same session.
    pub allow_parallel_session_queries: bool,
    /// When true, User+Assistant pairs commit atomically with turn ordering.
    pub enable_session_ua_atomicity: bool,
    /// When true, commit synthetic TA placeholders for remote delegations still
    /// in-flight on new user turns.
    pub enable_in_flight_delegation_placeholder: bool,
    /// When true, dispatch a synthetic InputEvent when a placeholder delegation
    /// completes in the background.
    pub enable_background_completion_event: bool,
    /// Built-in duplex rail bundle role; applied on `DuplexReActAgent.configure`.
    #[serde(default)]
    pub rail_role: RailRole,
    /// Worker background history mode.
    #[serde(default)]
    pub worker_bg_history_mode: WorkerBgHistoryMode,
    /// When true, install `DuplexDelegationRails.forMcpInputResp()`.
    #[serde(default)]
    pub enable_mcp_input_resp: bool,
}

impl Default for DuplexControllerConfig {
    fn default() -> Self {
        Self {
            base: ControllerConfig::default_config(),
            default_task_type: default_default_task_type(),
            enable_parallel_coordination: false,
            enable_immediate_matcher_tool_dispatch: false,
            allow_parallel_session_queries: true,
            enable_session_ua_atomicity: false,
            enable_in_flight_delegation_placeholder: false,
            enable_background_completion_event: false,
            rail_role: RailRole::None,
            worker_bg_history_mode: WorkerBgHistoryMode::Isolated,
            enable_mcp_input_resp: false,
        }
    }
}

impl DuplexControllerConfig {
    /// Wrap an existing [`ControllerConfig`] with duplex defaults.
    pub fn new(base: ControllerConfig) -> Self {
        Self {
            base,
            ..Default::default()
        }
    }

    /// Default task type (gold `DuplexControllerConfig.defaultTaskType`).
    pub fn default_task_type(&self) -> &str {
        &self.default_task_type
    }

    /// Set the default task type; rejects blank values - mirrors Java
    /// `setDefaultTaskType` (throws on blank).
    pub fn set_default_task_type(&mut self, default_task_type: &str) -> Result<(), BaseError> {
        if default_task_type.trim().is_empty() {
            return Err(build_error(
                StatusCode::Error,
                "defaultTaskType must not be blank",
            ));
        }
        self.default_task_type = default_task_type.trim().to_string();
        Ok(())
    }

    pub fn enable_parallel_coordination(&self) -> bool {
        self.enable_parallel_coordination
    }
    pub fn set_enable_parallel_coordination(&mut self, v: bool) {
        self.enable_parallel_coordination = v;
    }

    pub fn enable_immediate_matcher_tool_dispatch(&self) -> bool {
        self.enable_immediate_matcher_tool_dispatch
    }
    pub fn set_enable_immediate_matcher_tool_dispatch(&mut self, v: bool) {
        self.enable_immediate_matcher_tool_dispatch = v;
    }

    pub fn allow_parallel_session_queries(&self) -> bool {
        self.allow_parallel_session_queries
    }
    pub fn set_allow_parallel_session_queries(&mut self, v: bool) {
        self.allow_parallel_session_queries = v;
    }

    pub fn enable_session_ua_atomicity(&self) -> bool {
        self.enable_session_ua_atomicity
    }
    pub fn set_enable_session_ua_atomicity(&mut self, v: bool) {
        self.enable_session_ua_atomicity = v;
    }

    pub fn enable_in_flight_delegation_placeholder(&self) -> bool {
        self.enable_in_flight_delegation_placeholder
    }
    pub fn set_enable_in_flight_delegation_placeholder(&mut self, v: bool) {
        self.enable_in_flight_delegation_placeholder = v;
    }

    pub fn enable_background_completion_event(&self) -> bool {
        self.enable_background_completion_event
    }
    pub fn set_enable_background_completion_event(&mut self, v: bool) {
        self.enable_background_completion_event = v;
    }

    pub fn rail_role(&self) -> RailRole {
        self.rail_role
    }
    pub fn set_rail_role(&mut self, v: RailRole) {
        self.rail_role = v;
    }

    pub fn worker_bg_history_mode(&self) -> WorkerBgHistoryMode {
        self.worker_bg_history_mode
    }
    pub fn set_worker_bg_history_mode(&mut self, v: WorkerBgHistoryMode) {
        self.worker_bg_history_mode = v;
    }

    pub fn enable_mcp_input_resp(&self) -> bool {
        self.enable_mcp_input_resp
    }
    pub fn set_enable_mcp_input_resp(&mut self, v: bool) {
        self.enable_mcp_input_resp = v;
    }

    /// The default-task-type fallback used when the field is blank.
    pub(crate) fn fallback_default_task_type() -> &'static str {
        DEFAULT_TASK_TYPE
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn defaults() {
        let c = DuplexControllerConfig::default();
        assert!(!c.enable_parallel_coordination);
        assert!(c.allow_parallel_session_queries);
        assert!(!c.enable_session_ua_atomicity);
    }

    #[test]
    fn set_default_task_type_rejects_blank() {
        let mut c = DuplexControllerConfig::default();
        assert!(c.set_default_task_type("  ").is_err());
        c.set_default_task_type(" duplex_task ").unwrap();
        assert_eq!(c.default_task_type(), "duplex_task");
    }
}
