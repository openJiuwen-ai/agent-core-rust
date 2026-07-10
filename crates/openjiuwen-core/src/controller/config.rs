use serde::{Deserialize, Serialize};

/// Controller configuration — controls task scheduling, event queue, and streaming behavior.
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
}

fn default_max_concurrent_tasks() -> u32 { 5 }
fn default_schedule_interval() -> f64 { 1.0 }
fn default_task_priority() -> i32 { 1 }
fn default_task_type() -> String { "react".to_string() }
fn default_event_queue_size() -> u32 { 10000 }
fn default_event_timeout() -> f64 { 300.0 }
fn default_stream_first_frame_timeout() -> f64 { 30.0 }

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
        }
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
    fn config_serde_roundtrip() {
        let config = ControllerConfig::default();
        let json = serde_json::to_string(&config).unwrap();
        let back: ControllerConfig = serde_json::from_str(&json).unwrap();
        assert_eq!(config, back);
    }
}
