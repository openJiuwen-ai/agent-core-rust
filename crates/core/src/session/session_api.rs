//! SessionApi - the minimal session interface required by ContextEngine and
//! the session subsystem. Mirrors Java `com.openjiuwen.core.session.Session`.
//!
//! The existing concrete `Session` struct (in `session/session.rs`) implements
//! this trait (non-breaking: inherent methods are kept for direct callers).
//!
//! `Send + Sync` so `Arc<dyn SessionApi>` can be stored in async contexts and
//! the thread-local [`SessionContextHolder`](crate::session::context_holder).

use std::collections::HashMap;

use serde_json::Value;

use crate::common::exception::BaseError;

/// Minimal session interface. Mirrors Java `com.openjiuwen.core.session.Session`
/// (4 abstract + 2 default methods).
pub trait SessionApi: Send + Sync {
    /// Unique session identifier. (Java: `getSessionId() -> String`)
    fn get_session_id(&self) -> &str;

    /// Retrieve a named state block from session storage. Returns `None` if
    /// absent. (Java: `getState(key) -> Object`, null on miss)
    fn get_state(&self, key: &str) -> Option<Value>;

    /// Merge the given state map into session storage. (Java:
    /// `updateState(Map<String,Object>)`; Rust adds `Result` so a remote-backed
    /// session can surface errors.)
    fn update_state(&self, state: &HashMap<String, Value>) -> Result<(), BaseError>;

    /// Write a streaming payload to the session output channel. (Java default:
    /// no-op.) The concrete `Session` overrides this via its inherent async
    /// `write_stream(OutputSchema)` path; this trait default is the
    /// interface-level no-op used when only `&dyn SessionApi` is available.
    fn write_stream(&self, _data: Value) -> Result<(), BaseError> {
        Ok(())
    }

    /// Set the current operator id for tracing/attribution. Pass `None` to
    /// clear. (Java default: no-op.)
    fn set_current_operator_id(&self, _operator_id: Option<&str>) {
        // default no-op
    }

    /// Get the current operator id for the active execution span. (Java
    /// default: return null.)
    fn get_current_operator_id(&self) -> Option<String> {
        None
    }
}
