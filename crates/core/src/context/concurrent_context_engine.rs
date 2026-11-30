//! Mirrors Java `com.openjiuwen.core.context.ConcurrentContextEngine`.
//!
//! Java subclasses [`ContextEngine`] to wrap the shared session buffer
//! (`default_context_id`) in [`SessionLockedModelContext`] when
//! `setSharedBufferLockEnabled(true)` — the flag is injected by the caller
//! (`DuplexReActAgent`) so the context package stays control-config-free.
//!
//! Rust has no independent subclass: the flag intent is mirrored by
//! `duplex_controller_config_support::is_session_shared_buffer_lock_enabled`
//! and `apply_shared_buffer_lock_flag` is a **documented no-op**
//! (`duplex_react_agent.rs`) because the engine `Mutex<ContextEngine>` always
//! locks — the flag's "selectively wrap" semantics collapse into always-
//! serialized (stronger protection, not a missing toggle).
//!
//! This file is the name-mirror documenting that intent.
//! (report: ConcurrentContextEngine card, aligned/done.)

pub use crate::context::context_engine::ContextEngine;

/// Mirror of Java `setSharedBufferLockEnabled(bool)` — no-op in rust (engine
/// Mutex always locks). Documented, not a missing feature.
pub fn set_shared_buffer_lock_enabled(_enabled: bool) {}

/// Mirror of Java `isSharedBufferLockEnabled()` — rust is always on.
pub fn is_shared_buffer_lock_enabled() -> bool {
    true
}