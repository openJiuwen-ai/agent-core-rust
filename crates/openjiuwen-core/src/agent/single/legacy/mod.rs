//! Legacy singleagent compat shim. Mirrors Java package
//! `com.openjiuwen.core.singleagent.legacy`.
//!
//! `@Deprecated(since = "0.1.7", forRemoval = true)` backward-compat layer
//! over the modern [`crate::single_agent`] API. No rust/jni/demo/extensions
//! consumer (only java `core.application.llm.LlmAgent` + `dev_tools.tune.*`,
//! neither in the sink); ported for pure structural parity. Modern code should
//! use [`crate::agent::single::react_agent::ReActAgent`] / the controller stack
//! directly.
//!
//! Modules are wired in incrementally as each legacy file sinks (schema +
//! config first; factory/session/base/controller/react agents follow).

pub mod agent_session;
pub mod base_agent;
pub mod config;
pub mod controller_agent;
pub mod legacy_api;
pub mod legacy_react_agent;
pub mod schema;
pub mod task_session;
pub mod workflow_factory;
