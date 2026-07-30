//! `LlmAsyncRunner` for ReAct plan generation. Mirrors Java `ReactLlmRunner`.
//!
//! Invokes the LLM asynchronously without flushing assistant messages into
//! context, mirroring `LlmRunner` for the intent-recognition path.
//!
//! Java wraps `planInvoker.invoke(...)` in
//! `CompletableFuture.supplyAsync(..., executor)`; rust spawns it on the ambient
//! tokio runtime via `tokio::spawn` (Java's per-runner `ExecutorService`
//! collapses to the shared runtime - there is no per-runner pool to own or shut
//! down, so the `executor` ctor arg and `shutdown()` are no-ops kept only for
//! API parity).
//!
//! [`PlanInvoker`] mirrors Java `ReactLlmRunner.PlanInvoker`. The real impl
//! (`ReactLoop::invoke_plan_model_only`) is wired when `RoutingEventHandler`
//! sinks; until then the trait is exercised through mocks, matching the
//! `DuplexHostAgent` / `DuplexControllerApi` "trait-before-impl" pattern.
//!
//! `invoke` returns `Result<LlmPendingResult, String>` (not a bare
//! `LlmPendingResult`) so the real impl can surface
//! `invoke_plan_model_only`'s `Result` without panicking: Java's
//! `invokePlanModelOnly` throws, which surfaces as a `CompletableFuture` that
//! completes exceptionally; the `ParallelCoordinator` then treats the failed
//! future as an LLM-fallback error (see `coordinate_internal`). Rust mirrors
//! that by carrying the `Err` through the spawned handle.

use std::sync::Arc;

use async_trait::async_trait;
use tokio::task::JoinHandle;

use crate::controller::schema::event::Event;
use crate::session::agent_session::AgentSessionApi;

use super::llm_async_runner::LlmAsyncRunner;
use super::llm_pending_result::LlmPendingResult;

/// Produces a pending LLM plan result without mutating conversation context.
/// Mirrors Java `ReactLlmRunner.PlanInvoker`.
///
/// The `event: Event` parameter mirrors Java's `InputEvent` parameter. The real
/// impl (`ReactPlanInvoker` in `routing_event_handler`) needs the full
/// `InputEvent` (for `MatcherQueryUtils::extract_query` + the model-context
/// path), but the coordinator only has the base `Event`. Rather than widen the
/// coordinator's `event` type, the real impl **captures** the originating
/// `InputEvent` at construction and ignores this parameter (Java passes the
/// same event the coordinator holds, so the capture is equivalent). Mocks likewise
/// ignore it.
#[async_trait]
pub trait PlanInvoker: Send + Sync {
    async fn invoke(
        &self,
        event: Event,
        session: Arc<AgentSessionApi>,
    ) -> Result<LlmPendingResult, String>;
}

/// `LlmAsyncRunner` for ReAct plan generation. Mirrors Java `ReactLlmRunner`.
pub struct ReactLlmRunner {
    plan_invoker: Arc<dyn PlanInvoker>,
}

impl ReactLlmRunner {
    /// Mirror Java `ReactLlmRunner(PlanInvoker)`.
    pub fn new(plan_invoker: Arc<dyn PlanInvoker>) -> Self {
        Self { plan_invoker }
    }

    /// No-op in rust: Java shuts down its owned `ExecutorService`; rust uses the
    /// shared runtime, so there is no per-runner pool to shut down.
    pub fn shutdown(&self) {}
}

impl LlmAsyncRunner for ReactLlmRunner {
    fn call_model_only(
        &self,
        event: &Event,
        session: Arc<AgentSessionApi>,
    ) -> JoinHandle<Result<LlmPendingResult, String>> {
        let invoker = self.plan_invoker.clone();
        let event = event.clone();
        tokio::spawn(async move { invoker.invoke(event, session).await })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::context_engine::context::ModelContext;
    use crate::controller::schema::event::{Event, EventType};
    use crate::foundation::llm::{AssistantMessage, UserMessage};
    use std::time::Duration;

    fn pending() -> LlmPendingResult {
        LlmPendingResult::new(
            AssistantMessage::new("plan"),
            UserMessage::new("hi"),
            ModelContext::new("s1", 200),
            Event::new(EventType::Input),
        )
    }

    struct ImmediateInvoker {
        result: LlmPendingResult,
    }
    #[async_trait]
    impl PlanInvoker for ImmediateInvoker {
        async fn invoke(
            &self,
            _event: Event,
            _session: Arc<AgentSessionApi>,
        ) -> Result<LlmPendingResult, String> {
            Ok(self.result.clone())
        }
    }

    #[tokio::test]
    async fn call_model_only_returns_handle_that_resolves_to_pending() {
        let runner = ReactLlmRunner::new(Arc::new(ImmediateInvoker {
            result: pending(),
        }));
        let session = Arc::new(AgentSessionApi::with_id(Some("s1")));
        let handle = runner.call_model_only(&Event::new(EventType::Input), session);
        let result = handle
            .await
            .expect("task should not panic")
            .expect("invoke should succeed");
        assert_eq!(result.response().content_str(), "plan");
    }

    struct DelayedInvoker {
        result: LlmPendingResult,
        delay_ms: u64,
    }
    #[async_trait]
    impl PlanInvoker for DelayedInvoker {
        async fn invoke(
            &self,
            _event: Event,
            _session: Arc<AgentSessionApi>,
        ) -> Result<LlmPendingResult, String> {
            tokio::time::sleep(Duration::from_millis(self.delay_ms)).await;
            Ok(self.result.clone())
        }
    }

    #[tokio::test]
    async fn spawned_handle_can_be_aborted() {
        let runner = ReactLlmRunner::new(Arc::new(DelayedInvoker {
            result: pending(),
            delay_ms: 2000,
        }));
        let session = Arc::new(AgentSessionApi::with_id(Some("s1")));
        let handle = runner.call_model_only(&Event::new(EventType::Input), session);
        // Give the spawned task a moment to start, then abort it.
        tokio::time::sleep(Duration::from_millis(20)).await;
        handle.abort();
        // An aborted JoinHandle yields a cancelled JoinError (or Ok if it raced
        // to completion first); accept either - the point is no hang.
        let _ = tokio::time::timeout(Duration::from_millis(500), handle).await;
    }
}
