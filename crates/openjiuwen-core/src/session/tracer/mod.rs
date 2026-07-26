//! Tracer subsystem - mirrors Java `com.openjiuwen.core.session.tracer.*`.
//!
//! Idiomatic Rust redesign (core-rust-sink 2.1b Commit 3): replaces Java's
//! reflection-based `@TriggerEvent` dispatch + snake/camel name bridging with a
//! closed `TracerEvent` enum and typed handlers. See `enums.rs` for the design
//! rationale.

pub mod decorator;
pub mod enums;
pub mod handlers;
pub mod span;
pub mod span_manager;
pub mod tracer;
pub mod workflow_utils;
