//! Duplex-agent react loop support. Mirrors Java
//! `com.openjiuwen.core.duplexagent.react`.
//!
//! `ReactLoop`/`ReActTaskExecutor` still depend on the live `LLM` runner and
//! are deferred; `ReactRuntimeConfig`/`SessionHistoryLoader`/policy types are
//! sunk here (they depend only on sunk data carriers + `context_engine`
//! `ProcessorSpec`).

pub mod background_completion_async_event_emitter;
pub mod background_completion_policy;
pub mod context_commit_policy;
pub mod context_write_phase;
pub mod react_loop;
pub mod react_runtime_config;
pub mod session_history_loader;
pub mod task_scoped_model_filter_rail;

pub use background_completion_policy::{BackgroundCompletionPolicy, BackgroundCompletionPolicyBuilder, ResultDelivery, ToolExposureMode};
pub use context_commit_policy::ContextCommitPolicy;
pub use context_write_phase::ContextWritePhase;
pub use react_runtime_config::{ReactRuntimeConfig, ReactRuntimeConfigBuilder};
pub use session_history_loader::SessionHistoryLoader;
