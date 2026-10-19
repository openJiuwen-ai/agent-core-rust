//! Abstraction for async LLM invocation used by `ParallelCoordinator`.
//! Mirrors Java `LlmAsyncRunner`.
//!
//! Java `callModelOnly(Event, AgentSessionApi)` returns a
//! `CompletableFuture<LlmPendingResult>` - i.e. it kicks off the LLM call on an
//! executor and returns a handle to the **already-running** computation. Rust
//! mirrors this with a [`tokio::task::JoinHandle`]: `call_model_only` spawns the
//! async LLM work on the ambient tokio runtime and returns immediately. The
//! `JoinHandle` is the rust analog of `CompletableFuture` - `abort()` cancels
//! (mirrors `future.cancel(true)`), `await` joins (mirrors `future.get()`).

use std::sync::Arc;

use tokio::task::JoinHandle;

use crate::controller::schema::event::Event;
use crate::session::agent_session::AgentSessionApi;

use super::llm_pending_result::LlmPendingResult;

/// Async LLM invocation abstraction. Mirrors Java `LlmAsyncRunner`.
pub trait LlmAsyncRunner: Send + Sync {
    /// Kick off the LLM call and return a handle to the running computation.
    /// Mirrors Java `callModelOnly(Event, AgentSessionApi) -> CompletableFuture`.
    ///
    /// The `JoinHandle` carries `Result<LlmPendingResult, String>` so a failed
    /// `invoke` (e.g. `invoke_plan_model_only` `Err`) surfaces as a completed
    /// handle rather than a panicking task - mirroring Java's exceptionally
    /// completed `CompletableFuture`.
    fn call_model_only(
        &self,
        event: &Event,
        session: Arc<AgentSessionApi>,
    ) -> JoinHandle<Result<LlmPendingResult, String>>;
}
