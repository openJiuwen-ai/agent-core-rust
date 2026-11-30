//! Sink for publishing async MCP task progress and results to the front-end
//! channel. Mirrors Java `McpAsyncTaskResultSink`.
//!
//! Core-layer trait — implementations live in demo-layer components
//! (e.g. `AsyncResultRegistry`). This avoids a core → demo dependency.
//!
//! Java `Object` data and `Throwable` error map to Rust `serde_json::Value`
//! and `BaseError` respectively — the only JSON-able / error carriers
//! available in the core layer.

use serde_json::Value;

use crate::common::exception::BaseError;

/// Publish async MCP task progress/results to a front-end channel.
///
/// Mirror note: implementations are expected to be `Send + Sync` so they can
/// be stored behind an `Arc` and shared across async tasks; the trait does not
/// mandate it, but typical consumers will require it.
pub trait McpAsyncTaskResultSink: Send + Sync {
    /// Publish a piece of progress or a final message for the given session.
    fn publish(&self, session_id: &str, data: Value);

    /// Publish an error for the given session.
    fn publish_error(&self, session_id: &str, error: &BaseError);

    /// Release resources associated with a session (e.g. close its SSE
    /// connection).
    fn close(&self, session_id: &str);
}
