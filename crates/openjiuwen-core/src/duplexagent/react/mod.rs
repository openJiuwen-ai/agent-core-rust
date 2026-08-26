//! Duplex-agent react loop support. Mirrors Java
//! `com.openjiuwen.core.duplexagent.react`.
//!
//! `ReactLoop` (Phase 7) and `ReActTaskExecutor` (Phase 8) are sunk;
//! `ReactRuntimeConfig`/`SessionHistoryLoader`/policy types are sunk here (they
//! depend only on sunk data carriers + `context_engine` `ProcessorSpec`).

pub mod background_completion_async_event_emitter;
pub mod background_completion_policy;
pub mod cockpit_xml_aligner;
pub mod context_commit_policy;
pub mod context_write_phase;
pub mod react_controller_agent;
pub mod react_loop;
pub(crate) mod reactloop;
pub mod react_runtime_config;
pub mod react_task_executor;
pub mod session_history_loader;
pub mod background_history_rail;
pub mod provider_history_sanitize_rail;
pub mod task_scoped_model_filter_rail;
pub mod tool_exposure_policy;

pub use react_controller_agent::DuplexReActAgent;

pub use background_completion_policy::{
    BackgroundCompletionPolicy, BackgroundCompletionPolicyBuilder, ResultDelivery, ToolExposureMode,
};
pub use context_commit_policy::ContextCommitPolicy;
pub use context_write_phase::ContextWritePhase;
pub use react_runtime_config::{ReactRuntimeConfig, ReactRuntimeConfigBuilder};
pub use session_history_loader::SessionHistoryLoader;
pub use tool_exposure_policy::{ToolExposureMode as FgToolExposureMode, ToolExposurePolicy};
