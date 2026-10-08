//! Mirrors Java `com.openjiuwen.core.context.SessionSharedBufferLock`.
//!
//! Java keeps a per-session `ConcurrentHashMap<String, ReentrantLock>` so the
//! shared `default_context_id` message buffer is mutex-guarded per session, and
//! clears the lock on session removal (`removeSession`) to avoid a leak.
//!
//! Rust has no lock-table twin: mutual exclusion is carried by the engine-level
//! `Arc<Mutex<ContextEngine>>` (always locked, every session), and the shared
//! context-id sentinel lives on the rust [`ModelContext`]
//! (`context_engine/context.rs`, `"default_context_id"`). The per-session lock-
//! granularity vs one-big-engine-lock is a possible perf optimization, not a
//! correctness gap (report: SessionSharedBufferLock card, aligned/done).
//!
//! NOTE: this is NOT `duplexagent/ua/session_shared_context_buffer.rs` (that is
//! barge-time cross-clone message visibility in `UaCommitHelper`); do not
//! confuse the two.

/// The shared-buffer sentinel context id (Java `SHARED_CONTEXT_ID`).
pub const SHARED_CONTEXT_ID: &str = "default_context_id";

/// Java `isSharedSessionBuffer(contextId)`: null / blank (whitespace-only
/// included — Java `isBlank`) / the shared sentinel all count as "shared".
pub fn is_shared_session_buffer(context_id: Option<&str>) -> bool {
    match context_id {
        None => true,
        Some(id) => id.trim().is_empty() || id == SHARED_CONTEXT_ID,
    }
}

/// Java `removeSession` — a no-op reminder in rust: there is no per-session
/// lock table to clean (the engine Mutex owns all). Kept as a name-mirror so
/// callers porting `removeSession` calls find the intent documented.
pub fn remove_session(_session_id: &str) {}

/// Java `withExclusive`/`runExclusive` — no-op contract in rust: buffer access
/// is already serialized by the engine Mutex (clone-out: short lock, clone,
/// no lock held across await).
pub fn with_exclusive<T>(_session_id: &str, action: impl FnOnce() -> T) -> T {
    action()
}