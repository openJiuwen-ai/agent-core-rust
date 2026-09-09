//! Coordinates concurrent matcher execution and LLM intent recognition.
//! Mirrors Java `ParallelCoordinator`.
//!
//! Java runs the LLM (`callModelOnly`, returns a `CompletableFuture`) and the
//! matchers (`MatcherRunner.runWithPriorityWait`, blocks) so they overlap: if a
//! matcher hits, the LLM future is `cancel(true)`-ed; otherwise the LLM is
//! awaited with a timeout. Rust mirrors this exactly:
//! - the LLM is `tokio::spawn`-ed (returns a `JoinHandle`) so it progresses
//!   while matchers run;
//! - on a matcher hit the handle is aborted via `AbortHandle` (mirrors
//!   `cancel(true)`);
//! - on no match the handle is awaited via `tokio::time::timeout` against a
//!   `sleep(timeout)` (mirrors `future.get(timeout)` -> `TimeoutException`),
//!   aborting on timeout.
//!
//! Java's `coordinatorExecutor` (a shared `ExecutorService` shut down in
//! `coordinate`'s finally block) collapses to the ambient tokio runtime: the
//! spawned LLM handle is always resolved or aborted on every path, so there is
//! no owned pool to shut down (the finally block is a no-op in rust).

use std::sync::Arc;
use std::time::Duration;

use tokio::time::timeout;

use crate::common::logging::Loggers;
use crate::controller::schema::event::Event;
use crate::duplexagent::matcher::{MatchContext, MatcherRegistry};
use crate::session::agent_session::AgentSessionApi;

use super::coordinator_result::CoordinatorResult;
use super::llm_async_runner::LlmAsyncRunner;
use super::matcher_runner::MatcherRunner;
use super::react_llm_runner::{PlanInvoker, ReactLlmRunner};
use super::timeline_tracker::{EventKind, TimelineTracker};

/// Coordinates concurrent matcher execution and LLM intent recognition.
/// Mirrors Java `ParallelCoordinator`.
pub struct ParallelCoordinator {
    matcher_runner: MatcherRunner,
    llm_runner: ReactLlmRunner,
    timeline_tracker: TimelineTracker,
    llm_timeout_seconds: f64,
}

impl ParallelCoordinator {
    /// Mirror Java `ParallelCoordinator(MatcherRegistry, ReactLlmRunner.PlanInvoker)`.
    pub fn new(registry: &MatcherRegistry, plan_invoker: Arc<dyn PlanInvoker>) -> Self {
        Self::new_with_timeout(registry, plan_invoker, 300.0)
    }

    /// Mirror Java `ParallelCoordinator(MatcherRegistry, PlanInvoker, double)`.
    pub fn new_with_timeout(
        registry: &MatcherRegistry,
        plan_invoker: Arc<dyn PlanInvoker>,
        llm_timeout_seconds: f64,
    ) -> Self {
        Self {
            matcher_runner: MatcherRunner::new(registry.get_matchers()),
            llm_runner: ReactLlmRunner::new(plan_invoker),
            timeline_tracker: TimelineTracker::new(),
            llm_timeout_seconds,
        }
    }

    /// Mirror Java `getTimelineTracker`.
    pub fn timeline_tracker(&self) -> &TimelineTracker {
        &self.timeline_tracker
    }

    /// Mirror Java `coordinate`. The Java finally block (executor shutdown)
    /// collapses to a no-op in rust (ambient runtime; the LLM handle is
    /// resolved/aborted on every path inside `coordinate_internal`).
    pub async fn coordinate(
        &mut self,
        query: &str,
        match_context: &MatchContext,
        event: &Event,
        session: Arc<AgentSessionApi>,
    ) -> CoordinatorResult {
        self.coordinate_internal(query, match_context, event, session)
            .await
    }

    async fn coordinate_internal(
        &mut self,
        query: &str,
        match_context: &MatchContext,
        event: &Event,
        session: Arc<AgentSessionApi>,
    ) -> CoordinatorResult {
        let start = now_millis();
        self.timeline_tracker.record(
            EventKind::LlmStarted,
            Some("llm".to_string()),
            0,
            Some("async invoke started".to_string()),
        );
        // Kick off the LLM so it overlaps with the matchers. Keep an abort
        // handle so the timeout path can cancel it (timeout borrows the join
        // handle mutably, so a separate abort handle avoids a borrow conflict).
        let llm_handle = self.llm_runner.call_model_only(event, session);
        let abort_handle = llm_handle.abort_handle();

        Loggers::controller().info(&format!(
            "ParallelCoordinator started {} matchers + LLM",
            self.matcher_runner.get_matcher_count()
        ));

        let matcher_result = self
            .matcher_runner
            .run_with_priority_wait(query, match_context, Some(&mut self.timeline_tracker))
            .await;
        let matcher_end = now_millis();

        if matcher_result.has_match() {
            abort_handle.abort();
            let matched = matcher_result
                .matched_result()
                .expect("matched result present when has_match")
                .clone();
            self.timeline_tracker.record(
                EventKind::LlmCancelled,
                Some("llm".to_string()),
                0,
                Some("matcher hit".to_string()),
            );
            self.timeline_tracker.record_matcher_matched(&matched);
            self.timeline_tracker.record(
                EventKind::CoordinatorDecision,
                Some(matched.matcher_id().to_string()),
                matched.priority(),
                Some("use matcher result".to_string()),
            );
            Loggers::controller().info(&format!(
                "Matcher {} matched at {}ms, LLM cancelled",
                matched.matcher_id(),
                matcher_end - start
            ));
            return CoordinatorResult::from_matcher(
                matched,
                matcher_result.completed_results().to_vec(),
            );
        }

        Loggers::controller().info(&format!(
            "No matcher matched after {}ms, waiting for LLM",
            matcher_end - start
        ));

        let timeout_dur = Duration::from_secs_f64(self.llm_timeout_seconds.max(0.001));
        let completed_results = matcher_result.completed_results().to_vec();
        match timeout(timeout_dur, llm_handle).await {
            Ok(Ok(Ok(pending))) => {
                self.timeline_tracker.record(
                    EventKind::LlmCompleted,
                    Some("llm".to_string()),
                    0,
                    Some(format!("elapsedMs={}", now_millis() - start)),
                );
                self.timeline_tracker.record(
                    EventKind::CoordinatorDecision,
                    Some("llm".to_string()),
                    0,
                    Some("use llm fallback".to_string()),
                );
                CoordinatorResult::from_llm(pending, completed_results)
            }
            // `invoke` returned `Err` (e.g. `invoke_plan_model_only` failed) -
            // mirrors Java's exceptionally-completed `CompletableFuture`: the
            // result carries the raw cause message (`e.getMessage()`), the log
            // line carries the prefix.
            Ok(Ok(Err(e))) => {
                Loggers::controller().error(&format!("LLM fallback failed: {}", e));
                CoordinatorResult::error(e, completed_results)
            }
            // Handle cancelled before being awaited - mirrors Java's
            // `CancellationException` catch.
            Ok(Err(e)) if e.is_cancelled() => {
                Loggers::controller().error("LLM future cancelled unexpectedly during fallback");
                CoordinatorResult::error("LLM cancelled".to_string(), completed_results)
            }
            Ok(Err(_)) => {
                Loggers::controller().error("LLM fallback failed");
                CoordinatorResult::error("LLM fallback failed".to_string(), completed_results)
            }
            Err(_) => {
                abort_handle.abort();
                Loggers::controller().error(&format!(
                    "LLM fallback timed out after {}s",
                    self.llm_timeout_seconds
                ));
                CoordinatorResult::error("LLM timed out".to_string(), completed_results)
            }
        }
    }
}

fn now_millis() -> i64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_millis() as i64)
        .unwrap_or(0)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::context_engine::context::ModelContext;
    use crate::controller::schema::event::{Event, EventType};
    use crate::controller::task::Task;
    use crate::duplexagent::matcher::{MatchContext, MatchResult, TaskMatcher};
    use crate::foundation::llm::tool_call::ToolCall;
    use crate::foundation::llm::{AssistantMessage, UserMessage};
    use std::collections::HashMap;
    use std::time::Duration;

    fn pending() -> LlmPendingResult {
        LlmPendingResult::new(
            AssistantMessage::new("plan"),
            UserMessage::new("hi"),
            ModelContext::new("s1", 200),
            Event::new(EventType::Input),
        )
    }

    use super::super::llm_pending_result::LlmPendingResult;

    struct StubMatcher {
        id: String,
        priority: i32,
        matched: bool,
        delay_ms: u64,
    }
    impl StubMatcher {
        fn new(id: &str, priority: i32, matched: bool) -> Self {
            Self {
                id: id.to_string(),
                priority,
                matched,
                delay_ms: 0,
            }
        }
        fn with_delay(mut self, ms: u64) -> Self {
            self.delay_ms = ms;
            self
        }
    }
    impl TaskMatcher for StubMatcher {
        fn get_priority(&self) -> i32 {
            self.priority
        }
        fn get_matcher_id(&self) -> &str {
            &self.id
        }
        fn match_query(&self, _query: &str, _context: &MatchContext) -> MatchResult {
            if self.delay_ms > 0 {
                std::thread::sleep(Duration::from_millis(self.delay_ms));
            }
            if self.matched {
                MatchResult::matched_with(&self.id, self.priority, "stub", HashMap::new())
            } else {
                MatchResult::no_match(&self.id, self.priority)
            }
        }
        fn build_tool_calls(
            &self,
            _result: &MatchResult,
            _context: &MatchContext,
            _task: &Task,
        ) -> Vec<ToolCall> {
            Vec::new()
        }
    }

    struct StubPlanInvoker {
        result: LlmPendingResult,
        delay_ms: u64,
    }
    #[async_trait::async_trait]
    impl PlanInvoker for StubPlanInvoker {
        async fn invoke(
            &self,
            _event: Event,
            _session: Arc<AgentSessionApi>,
        ) -> Result<LlmPendingResult, String> {
            if self.delay_ms > 0 {
                tokio::time::sleep(Duration::from_millis(self.delay_ms)).await;
            }
            Ok(self.result.clone())
        }
    }

    fn registry(matchers: Vec<StubMatcher>) -> MatcherRegistry {
        let reg = MatcherRegistry::new();
        for m in matchers {
            reg.register_matcher(Arc::new(m) as Arc<dyn TaskMatcher>);
        }
        reg
    }

    fn session() -> Arc<AgentSessionApi> {
        Arc::new(AgentSessionApi::with_id(Some("s1")))
    }

    fn match_ctx() -> MatchContext {
        MatchContext::new(session())
    }

    #[tokio::test]
    async fn matcher_hit_aborts_llm() {
        let reg = registry(vec![StubMatcher::new("a", 1, true).with_delay(20)]);
        let invoker = Arc::new(StubPlanInvoker {
            result: pending(),
            delay_ms: 2000,
        });
        let mut coord = ParallelCoordinator::new(&reg, invoker);
        let start = std::time::Instant::now();
        let result = coord
            .coordinate("q", &match_ctx(), &Event::new(EventType::Input), session())
            .await;
        assert!(result.is_matcher());
        assert!(start.elapsed() < Duration::from_millis(1000));
        assert_eq!(result.match_result().unwrap().matcher_id(), "a");
    }

    #[tokio::test]
    async fn llm_fallback_when_no_match() {
        let reg = registry(vec![StubMatcher::new("a", 1, false).with_delay(10)]);
        let invoker = Arc::new(StubPlanInvoker {
            result: pending(),
            delay_ms: 30,
        });
        let mut coord = ParallelCoordinator::new_with_timeout(&reg, invoker, 5.0);
        let result = coord
            .coordinate("q", &match_ctx(), &Event::new(EventType::Input), session())
            .await;
        assert!(result.is_llm());
        assert_eq!(
            result.llm_pending().unwrap().response().content_str(),
            "plan"
        );
    }

    #[tokio::test]
    async fn llm_timeout_yields_error() {
        let reg = registry(vec![StubMatcher::new("a", 1, false).with_delay(5)]);
        let invoker = Arc::new(StubPlanInvoker {
            result: pending(),
            delay_ms: 2000,
        });
        let mut coord = ParallelCoordinator::new_with_timeout(&reg, invoker, 0.05);
        let result = coord
            .coordinate("q", &match_ctx(), &Event::new(EventType::Input), session())
            .await;
        assert!(result.is_error());
        assert_eq!(result.error_message(), Some("LLM timed out"));
    }

    #[tokio::test]
    async fn empty_registry_falls_through_to_llm() {
        let reg = MatcherRegistry::new();
        let invoker = Arc::new(StubPlanInvoker {
            result: pending(),
            delay_ms: 30,
        });
        let mut coord = ParallelCoordinator::new_with_timeout(&reg, invoker, 5.0);
        let result = coord
            .coordinate("q", &match_ctx(), &Event::new(EventType::Input), session())
            .await;
        assert!(result.is_llm());
    }

    struct FailingInvoker;
    #[async_trait::async_trait]
    impl PlanInvoker for FailingInvoker {
        async fn invoke(
            &self,
            _event: Event,
            _session: Arc<AgentSessionApi>,
        ) -> Result<LlmPendingResult, String> {
            Err("boom".to_string())
        }
    }

    #[tokio::test]
    async fn llm_failure_error_message_is_raw_cause() {
        // Java `CoordinatorResult.error(e.getMessage(), ...)` — the raw cause
        // message, no "LLM fallback failed: " prefix on the result.
        let reg = registry(vec![StubMatcher::new("a", 1, false).with_delay(5)]);
        let mut coord =
            ParallelCoordinator::new_with_timeout(&reg, Arc::new(FailingInvoker), 5.0);
        let result = coord
            .coordinate("q", &match_ctx(), &Event::new(EventType::Input), session())
            .await;
        assert!(result.is_error());
        assert_eq!(result.error_message(), Some("boom"));
    }
}
