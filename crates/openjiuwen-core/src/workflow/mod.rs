//! Workflow-layer interface surface sunk to Rust (Java `com.openjiuwen.core.workflow`).
//!
//! Minimal Rust realization of the workflow types the session/runner layer
//! references. The session/runner layer depends only on the *interfaces* of
//! these - the engine that consumes them stays Java (core-rust-sink R-2/R-3:
//! workflow engine remains a Java thin-shell). Only the POJO / marker surface
//! session/runner touches is sunk here.
//!
//! `WorkflowChunk` mirrors Java `core.workflow.WorkflowChunk`, which itself
//! `extends StreamSchema` (Java `core.session.stream.StreamSchema`) - hence the
//! cross-package `use crate::session::stream::StreamSchema` here, matching the
//! Java import direction exactly.

pub mod workflow_config;
pub mod workflow_spec;

pub use workflow_config::WorkflowConfig;
pub use workflow_spec::WorkflowSpec;

use crate::session::stream::StreamSchema;

// ---- marker trait ----

/// Marker for the workflow-chunk union (Java `WorkflowChunk extends StreamSchema`).
/// `OutputSchema` / `TraceSchema` / `CustomSchema` (in `session::stream`) impl it;
/// the union is expressed via this shared marker (mirrors the Python
/// `WorkflowChunk = Union[OutputSchema, CustomSchema, TraceSchema]`).
pub trait WorkflowChunk: StreamSchema {}
