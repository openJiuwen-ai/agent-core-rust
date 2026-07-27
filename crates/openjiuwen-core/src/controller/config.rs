use serde::{Deserialize, Serialize};

use crate::common::exception::{BaseError, StatusCode, build_error};

/// Controller configuration - controls task scheduling, event queue, and streaming behavior.
///
/// Mirrors java `ControllerConfig`. Setter methods (`set_*`) validate the same
/// invariants as java (schedule_interval >= 0.1, task_timeout null or >= 600,
/// event_queue_size >= 1, event_timeout >= 100, intent_confidence_threshold in
/// [0,1]); serde derive constructs without validating (mirrors java POJO
/// setters / Jackson deserialization). Use [`ControllerConfig::validate`] to
/// check all invariants at once.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct ControllerConfig {
    /// Max concurrent tasks running at once. 0 = no limit.
    #[serde(default = "default_max_concurrent_tasks")]
    pub max_concurrent_tasks: u32,

    /// Schedule loop poll interval in seconds.
    #[serde(default = "default_schedule_interval")]
    pub schedule_interval: f64,

    /// Optional task execution timeout in seconds.
    #[serde(default)]
    pub task_timeout: Option<f64>,

    /// Default task priority.
    #[serde(default = "default_task_priority")]
    pub default_task_priority: i32,

    /// Default task type used when no matcher routes an input event. The Rust
    /// controller has no matchers yet (3e gap), so every input is submitted as
    /// a task of this type. Mirrors Java CockpitController's default task type.
    /// An executor for this type must be registered (e.g. the built-in ReAct
    /// task executor wired by JniControllerAgent.create) for invoke to produce
    /// output. Defaults to "react".
    #[serde(default = "default_task_type")]
    pub default_task_type: String,

    /// Whether to persist TaskManager state across sessions.
    #[serde(default)]
    pub enable_task_persistence: bool,

    /// Event queue channel capacity.
    #[serde(default = "default_event_queue_size")]
    pub event_queue_size: u32,

    /// Event processing timeout in seconds.
    #[serde(default = "default_event_timeout")]
    pub event_timeout: f64,

    /// Whether to use intent recognition before task creation.
    #[serde(default)]
    pub enable_intent_recognition: bool,

    /// Suppress the all_tasks_processed completion signal.
    #[serde(default)]
    pub suppress_completion_signal: bool,

    /// Timeout for waiting for the first stream chunk in seconds.
    #[serde(default = "default_stream_first_frame_timeout")]
    pub stream_first_frame_timeout: f64,

    // ==================== Intent recognition configuration ====================

    /// Intent LLM model id (mirrors java `intentLlmId`, default `""`). `None`
    /// means "use the default model" (the ModelProvider decides).
    #[serde(default)]
    pub intent_llm_id: Option<String>,

    /// Confidence threshold for intent recognition (default 0.7). Intents
    /// with confidence below this fall back to `unknown_task`.
    #[serde(default = "default_intent_confidence_threshold")]
    pub intent_confidence_threshold: f64,

    /// Supported intent tool names exposed to the recognizer LLM (default:
    /// the 5 core tools). Mirrors java `intentTypeList`.
    #[serde(default = "default_intent_type_list")]
    pub intent_type_list: Vec<String>,
}

fn default_max_concurrent_tasks() -> u32 { 5 }
fn default_schedule_interval() -> f64 { 1.0 }
fn default_task_priority() -> i32 { 1 }
fn default_task_type() -> String { "react".to_string() }
fn default_event_queue_size() -> u32 { 10000 }
fn default_event_timeout() -> f64 { 300.0 }
fn default_stream_first_frame_timeout() -> f64 { 30.0 }
fn default_intent_confidence_threshold() -> f64 { 0.7 }
fn default_intent_type_list() -> Vec<String> {
    vec![
        "create_task".to_string(),
        "pause_task".to_string(),
        "resume_task".to_string(),
        "cancel_task".to_string(),
        "unknown_task".to_string(),
    ]
}

impl Default for ControllerConfig {
    fn default() -> Self {
        Self {
            max_concurrent_tasks: default_max_concurrent_tasks(),
            schedule_interval: default_schedule_interval(),
            task_timeout: None,
            default_task_priority: default_task_priority(),
            default_task_type: default_task_type(),
            enable_task_persistence: false,
            event_queue_size: default_event_queue_size(),
            event_timeout: default_event_timeout(),
            enable_intent_recognition: false,
            suppress_completion_signal: false,
            stream_first_frame_timeout: default_stream_first_frame_timeout(),
            intent_llm_id: None,
            intent_confidence_threshold: default_intent_confidence_threshold(),
            intent_type_list: default_intent_type_list(),
        }
    }
}

impl ControllerConfig {
    /// Default config (mirrors java `ControllerConfig.defaultConfig()`).
    pub fn default_config() -> Self {
        Self::default()
    }

    /// Validate all invariants (mirrors the union of java setters' checks).
    pub fn validate(&self) -> Result<(), BaseError> {
        if self.schedule_interval < 0.1 {
            return Err(build_error(
                StatusCode::ParamError,
                "scheduleInterval must be >= 0.1",
            ));
        }
        if let Some(t) = self.task_timeout {
            if t < 600.0 {
                return Err(build_error(
                    StatusCode::ParamError,
                    "taskTimeout must be >= 600 or null",
                ));
            }
        }
        if self.event_queue_size < 1 {
            return Err(build_error(
                StatusCode::ParamError,
                "eventQueueSize must be >= 1",
            ));
        }
        if self.event_timeout < 100.0 {
            return Err(build_error(
                StatusCode::ParamError,
                "eventTimeout must be >= 100",
            ));
        }
        if self.intent_confidence_threshold < 0.0 || self.intent_confidence_threshold > 1.0 {
            return Err(build_error(
                StatusCode::ParamError,
                "intentConfidenceThreshold must be between 0.0 and 1.0",
            ));
        }
        Ok(())
    }

    // ---- validating setters (mirror java setters) ----

    pub fn set_schedule_interval(&mut self, v: f64) -> Result<(), BaseError> {
        if v < 0.1 {
            return Err(build_error(
                StatusCode::ParamError,
                "scheduleInterval must be >= 0.1",
            ));
        }
        self.schedule_interval = v;
        Ok(())
    }

    pub fn set_task_timeout(&mut self, v: Option<f64>) -> Result<(), BaseError> {
        if let Some(t) = v {
            if t < 600.0 {
                return Err(build_error(
                    StatusCode::ParamError,
                    "taskTimeout must be >= 600 or null",
                ));
            }
        }
        self.task_timeout = v;
        Ok(())
    }

    pub fn set_event_queue_size(&mut self, v: u32) -> Result<(), BaseError> {
        if v < 1 {
            return Err(build_error(
                StatusCode::ParamError,
                "eventQueueSize must be >= 1",
            ));
        }
        self.event_queue_size = v;
        Ok(())
    }

    pub fn set_event_timeout(&mut self, v: f64) -> Result<(), BaseError> {
        if v < 100.0 {
            return Err(build_error(
                StatusCode::ParamError,
                "eventTimeout must be >= 100",
            ));
        }
        self.event_timeout = v;
        Ok(())
    }

    pub fn set_intent_confidence_threshold(&mut self, v: f64) -> Result<(), BaseError> {
        if !(0.0..=1.0).contains(&v) {
            return Err(build_error(
                StatusCode::ParamError,
                "intentConfidenceThreshold must be between 0.0 and 1.0",
            ));
        }
        self.intent_confidence_threshold = v;
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn config_default() {
        let config = ControllerConfig::default();
        assert_eq!(config.max_concurrent_tasks, 5);
        assert_eq!(config.schedule_interval, 1.0);
        assert!(config.task_timeout.is_none());
        assert_eq!(config.default_task_priority, 1);
        assert_eq!(config.default_task_type, "react");
        assert!(!config.enable_task_persistence);
        assert_eq!(config.event_queue_size, 10000);
        assert_eq!(config.event_timeout, 300.0);
        assert!(!config.enable_intent_recognition);
        assert!(!config.suppress_completion_signal);
        assert_eq!(config.stream_first_frame_timeout, 30.0);
    }

    #[test]
    fn config_intent_defaults() {
        let config = ControllerConfig::default();
        assert!(config.intent_llm_id.is_none());
        assert_eq!(config.intent_confidence_threshold, 0.7);
        assert_eq!(
            config.intent_type_list,
            vec![
                "create_task".to_string(),
                "pause_task".to_string(),
                "resume_task".to_string(),
                "cancel_task".to_string(),
                "unknown_task".to_string(),
            ]
        );
    }

    #[test]
    fn config_validate_ok() {
        ControllerConfig::default().validate().unwrap();
    }

    #[test]
    fn config_validate_errors() {
        let mut c = ControllerConfig::default();
        c.schedule_interval = 0.05;
        assert!(c.validate().is_err());

        let mut c = ControllerConfig::default();
        c.task_timeout = Some(60.0);
        assert!(c.validate().is_err());

        let mut c = ControllerConfig::default();
        c.event_queue_size = 0;
        assert!(c.validate().is_err());

        let mut c = ControllerConfig::default();
        c.event_timeout = 50.0;
        assert!(c.validate().is_err());

        let mut c = ControllerConfig::default();
        c.intent_confidence_threshold = 1.5;
        assert!(c.validate().is_err());
    }

    #[test]
    fn config_validating_setters() {
        let mut c = ControllerConfig::default();
        assert!(c.set_schedule_interval(0.1).is_ok());
        assert!(c.set_schedule_interval(0.05).is_err());
        assert!(c.set_task_timeout(None).is_ok());
        assert!(c.set_task_timeout(Some(600.0)).is_ok());
        assert!(c.set_task_timeout(Some(60.0)).is_err());
        assert!(c.set_event_queue_size(1).is_ok());
        assert!(c.set_event_queue_size(0).is_err());
        assert!(c.set_event_timeout(100.0).is_ok());
        assert!(c.set_event_timeout(99.0).is_err());
        assert!(c.set_intent_confidence_threshold(0.0).is_ok());
        assert!(c.set_intent_confidence_threshold(1.0).is_ok());
        assert!(c.set_intent_confidence_threshold(1.01).is_err());
    }

    #[test]
    fn config_serde_roundtrip() {
        let config = ControllerConfig::default();
        let json = serde_json::to_string(&config).unwrap();
        let back: ControllerConfig = serde_json::from_str(&json).unwrap();
        assert_eq!(config, back);
    }
}
