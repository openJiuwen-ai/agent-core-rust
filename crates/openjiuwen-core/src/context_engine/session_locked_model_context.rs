//! Mirrors Java `com.openjiuwen.core.context.SessionLockedModelContext`.
//!
//! Java wraps a [`ModelContext`] in a decorator that serializes every buffer
//! read/write under [`SessionSharedBufferLock`] for one session, with
//! `wrap`/`unwrap`/`unwrapFully` helpers.
//!
//! Rust has no decorator twin: serialization is carried by the engine-level
//! `Arc<Mutex<ContextEngine>>` (always locked) plus the clone-out idiom — a
//! short lock, clone the buffer, release, mutate the clone, short lock write
//! back; no lock is held across an await. The UA barge path uses
//! `duplexagent/ua/session_shared_context_buffer.rs` for cross-clone
//! visibility instead of `unwrapFully`.
//!
//! This file is the name-mirror: it documents the contract and re-exports the
//! engine types so callers porting the decorator find the rust-native path.
//! (report: SessionLockedModelContext card, aligned/done.)

pub use crate::context_engine::context::ModelContext;

/// Mirror of Java `wrap(ModelContext)`.
///
/// Rust has no decorator — the context is always already under the engine
/// Mutex when handed out. Returns the context unchanged (idempotent).
pub fn wrap(context: Option<ModelContext>) -> Option<ModelContext> {
    context
}

/// Mirror of Java `unwrap()` (instance method peeling one wrapper layer).
/// Rust has no wrapper layers, so the context is returned as-is.
pub fn unwrap(context: Option<ModelContext>) -> Option<ModelContext> {
    context
}

/// Mirror of Java `unwrapFully(ModelContext)`: peel any wrapper layers to the
/// underlying buffer context. Rust has no nested wrappers, so the context is
/// returned as-is.
pub fn unwrap_fully(context: Option<ModelContext>) -> Option<ModelContext> {
    context
}