//! Runs matchers concurrently and resolves results by priority. Mirrors Java
//! `MatcherRunner`.
//!
//! Java submits each matcher to an `ExecutorService` as a `CompletableFuture`,
//! then awaits by ascending priority and cancels lower-priority futures on the
//! first match. Rust mirrors this with `tokio::task::spawn_blocking` (matchers
//! are sync and may block) returning `JoinHandle`s grouped by priority; on the
//! first match, lower-priority handles are `abort()`-ed (mirrors
//! `future.cancel(true)`). Java's owned/shared `ExecutorService` collapses to
//! the ambient tokio blocking-pool.
//!
//! Timeline recording differs from Java only in thread-safety: Java records
//! `MatcherCompleted` from inside the spawned matcher task (a benign
//! `ArrayList` race); rust records it on the coordinating task after the handle
//! resolves, which is race-free and preserves the timeline semantics.
//!
//! Cancellation caveat: Java `future.cancel(true)` interrupts the matcher
//! thread, which can break out of interruptible blocking calls. Rust
//! `JoinHandle::abort()` cannot preempt a running `spawn_blocking` task - a
//! long-running lower-priority matcher runs to completion in the background and
//! its result is discarded. This matches Java for matchers that do not check
//! interrupt status (the common case) and is documented here for the rare
//! interruptible case.

use std::collections::BTreeMap;
use std::sync::Arc;
use std::time::{SystemTime, UNIX_EPOCH};

use tokio::task::JoinHandle;

use crate::common::logging::Loggers;
use crate::duplexagent::matcher::{MatchContext, MatchResult, TaskMatcher};

use super::matcher_run_result::MatcherRunResult;
use super::timeline_tracker::{EventKind, TimelineTracker};

/// Runs matchers concurrently and resolves results by priority. Mirrors Java
/// `MatcherRunner`.
pub struct MatcherRunner {
    matchers: Vec<Arc<dyn TaskMatcher>>,
}

impl MatcherRunner {
    /// Mirror Java `MatcherRunner(List<TaskMatcher>)`.
    pub fn new(matchers: Vec<Arc<dyn TaskMatcher>>) -> Self {
        Self { matchers }
    }

    pub fn get_matcher_count(&self) -> usize {
        self.matchers.len()
    }

    /// Run all matchers concurrently, waiting by ascending priority and stopping
    /// on first match. Mirrors Java `runWithPriorityWait`.
    pub async fn run_with_priority_wait(
        &self,
        query: &str,
        context: &MatchContext,
        mut tracker: Option<&mut TimelineTracker>,
    ) -> MatcherRunResult {
        if self.matchers.is_empty() {
            return MatcherRunResult::no_match(Vec::new());
        }
        let start = now_millis();
        // Matchers are sync and may block; run each on the blocking pool. They
        // share a read-only clone of the context (Java shares one reference).
        let context = Arc::new(context.clone());
        let query = query.to_string();

        // Spawn every matcher concurrently, grouped by priority (ascending).
        // Java starts all futures up front, then awaits by priority.
        let mut by_priority: BTreeMap<i32, Vec<(String, JoinHandle<MatchResult>)>> =
            BTreeMap::new();
        for matcher in &self.matchers {
            let priority = matcher.get_priority();
            let id = matcher.get_matcher_id().to_string();
            if let Some(t) = tracker.as_mut() {
                t.record(
                    EventKind::MatcherStarted,
                    Some(id.clone()),
                    priority,
                    Some("async started".to_string()),
                );
            }
            let m = matcher.clone();
            let ctx = context.clone();
            let q = query.clone();
            let handle = tokio::task::spawn_blocking(move || {
                let matcher_start = now_millis();
                let result = m.match_query(&q, &ctx);
                Loggers::controller().debug(&format!(
                    "Matcher {} (p={}) finished in {}ms, matched={}",
                    m.get_matcher_id(),
                    m.get_priority(),
                    now_millis() - matcher_start,
                    result.matched()
                ));
                result
            });
            by_priority.entry(priority).or_default().push((id, handle));
        }

        Loggers::controller().info(&format!(
            "MatcherRunner started {} matchers",
            self.matchers.len()
        ));

        let mut accumulated: Vec<MatchResult> = Vec::new();
        let keys: Vec<i32> = by_priority.keys().copied().collect();
        for priority in keys {
            let mut group = by_priority.remove(&priority).unwrap_or_default();
            let mut group_results: Vec<MatchResult> = Vec::new();
            for (id, handle) in group.drain(..) {
                match handle.await {
                    Ok(result) => {
                        if let Some(t) = tracker.as_mut() {
                            t.record_matcher_completed(&result);
                        }
                        group_results.push(result);
                    }
                    Err(e) if e.is_cancelled() => {
                        if let Some(t) = tracker.as_mut() {
                            t.record(
                                EventKind::MatcherCancelled,
                                Some(id.clone()),
                                priority,
                                Some("cancelled by higher priority match".to_string()),
                            );
                        }
                        group_results.push(MatchResult::no_match(
                            &format!("{}_cancelled", id),
                            priority,
                        ));
                    }
                    Err(_) => {
                        Loggers::controller().error(&format!(
                            "Matcher {} (p={}) failed: join error",
                            id, priority
                        ));
                        group_results.push(MatchResult::no_match(&id, priority));
                    }
                }
            }

            if let Some(matched) = group_results.iter().find(|r| r.matched()).cloned() {
                // Abort remaining lower-priority matchers (still in `by_priority`).
                // Mirrors Java `cancelLowerPriorityFutures`, which only cancels —
                // it records no MATCHER_CANCELLED timeline events (that record
                // exists only on the `CancellationException` path, which never
                // awaits these groups). `abort()` on an already-finished handle
                // is a no-op, mirroring Java's `!future.isDone()` guard.
                for lg in by_priority.values_mut() {
                    for (_id, handle) in lg.iter_mut() {
                        handle.abort();
                    }
                }
                Loggers::controller().info(&format!(
                    "Matcher {} (p={}) matched after {}ms",
                    matched.matcher_id(),
                    priority,
                    now_millis() - start
                ));
                // Java `collectCompletedResults(futures, priority)` re-collects
                // every done group up to and including the matched priority, so
                // the matched group appears twice in `completedResults`: once
                // from `priorityResults` and once from the re-collection.
                // Mirror that: [current..., lower..., current...].
                let mut all_completed = accumulated.clone();
                all_completed.extend(group_results.clone());
                return MatcherRunResult::matched(matched, group_results, all_completed);
            }
            accumulated.extend(group_results);
        }
        MatcherRunResult::no_match(accumulated)
    }
}

fn now_millis() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_millis() as i64)
        .unwrap_or(0)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::controller::task::Task;
    use crate::duplexagent::matcher::MatchContext;
    use crate::foundation::llm::tool_call::ToolCall;
    use crate::session::agent_session::AgentSessionApi;
    use std::collections::HashMap;
    use std::time::Duration;

    /// A controllable matcher: matches when `matched` is true, optionally after
    /// a blocking sleep (to exercise cancellation ordering).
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

    fn ctx() -> MatchContext {
        MatchContext::new(Arc::new(AgentSessionApi::with_id(Some("s1"))))
    }

    fn reg(matchers: Vec<StubMatcher>) -> Vec<Arc<dyn TaskMatcher>> {
        matchers
            .into_iter()
            .map(|m| Arc::new(m) as Arc<dyn TaskMatcher>)
            .collect()
    }

    #[tokio::test]
    async fn empty_returns_no_match() {
        let runner = MatcherRunner::new(vec![]);
        let result = runner.run_with_priority_wait("q", &ctx(), None).await;
        assert!(!result.has_match());
        assert!(result.completed_results().is_empty());
    }

    #[tokio::test]
    async fn highest_priority_match_wins() {
        // Both match; lower priority number runs first and wins.
        let runner = MatcherRunner::new(reg(vec![
            StubMatcher::new("b", 10, true),
            StubMatcher::new("a", 1, true),
        ]));
        let result = runner.run_with_priority_wait("q", &ctx(), None).await;
        assert!(result.has_match());
        assert_eq!(result.matched_result().unwrap().matcher_id(), "a");
    }

    #[tokio::test]
    async fn no_match_returns_all_completed() {
        let runner = MatcherRunner::new(reg(vec![
            StubMatcher::new("a", 1, false),
            StubMatcher::new("b", 2, false),
        ]));
        let result = runner.run_with_priority_wait("q", &ctx(), None).await;
        assert!(!result.has_match());
        assert_eq!(result.completed_results().len(), 2);
    }

    #[tokio::test]
    async fn lower_priority_is_aborted_when_higher_matches() {
        // a (p=1) matches after 20ms; b (p=10) would match after a long sleep.
        // b must be aborted so the run returns promptly with a.
        let runner = MatcherRunner::new(reg(vec![
            StubMatcher::new("b", 10, true).with_delay(2000),
            StubMatcher::new("a", 1, true).with_delay(20),
        ]));
        let start = std::time::Instant::now();
        let result = runner.run_with_priority_wait("q", &ctx(), None).await;
        let elapsed = start.elapsed();
        assert!(result.has_match());
        assert_eq!(result.matched_result().unwrap().matcher_id(), "a");
        // Far faster than b's 2s sleep would allow if it were awaited.
        assert!(elapsed < Duration::from_millis(1000));
    }

    #[tokio::test]
    async fn panicking_matcher_yields_no_match() {
        struct PanicMatcher {
            id: String,
        }
        impl TaskMatcher for PanicMatcher {
            fn get_priority(&self) -> i32 {
                1
            }
            fn get_matcher_id(&self) -> &str {
                &self.id
            }
            fn match_query(&self, _q: &str, _c: &MatchContext) -> MatchResult {
                panic!("boom");
            }
            fn build_tool_calls(
                &self,
                _r: &MatchResult,
                _c: &MatchContext,
                _t: &Task,
            ) -> Vec<ToolCall> {
                Vec::new()
            }
        }
        let runner = MatcherRunner::new(vec![Arc::new(PanicMatcher {
            id: "p".to_string(),
        }) as Arc<dyn TaskMatcher>]);
        let result = runner.run_with_priority_wait("q", &ctx(), None).await;
        assert!(!result.has_match());
        // The panicked matcher is recorded as a no-match completed result.
        assert_eq!(result.completed_results().len(), 1);
    }

    #[tokio::test]
    async fn tracker_records_started_and_completed() {
        let runner = MatcherRunner::new(reg(vec![StubMatcher::new("a", 1, true)]));
        let mut tracker = TimelineTracker::new();
        let result = runner
            .run_with_priority_wait("q", &ctx(), Some(&mut tracker))
            .await;
        assert!(result.has_match());
        let events = tracker.events();
        let kinds: Vec<_> = events.iter().map(|e| e.kind()).collect();
        assert!(kinds.contains(&EventKind::MatcherStarted));
        assert!(kinds.contains(&EventKind::MatcherCompleted));
    }

    #[tokio::test]
    async fn matched_duplicates_current_group_like_java() {
        // Java returns `MatcherRunResult.matched(result, priorityResults,
        // collectCompletedResults(futures, priority))`; the collect re-reads
        // every done group up to the matched priority, so the matched group
        // appears twice: [current..., lower..., current...].
        let runner = MatcherRunner::new(reg(vec![
            StubMatcher::new("a", 1, true),
            StubMatcher::new("b", 10, true).with_delay(2000),
        ]));
        let result = runner.run_with_priority_wait("q", &ctx(), None).await;
        assert!(result.has_match());
        let ids: Vec<_> = result
            .completed_results()
            .iter()
            .map(|r| r.matcher_id())
            .collect();
        assert_eq!(ids, vec!["a", "a"]);
    }

    #[tokio::test]
    async fn abort_path_records_no_cancellation_events() {
        // Java `cancelLowerPriorityFutures` only cancels; it never records
        // MATCHER_CANCELLED timeline events.
        let runner = MatcherRunner::new(reg(vec![
            StubMatcher::new("a", 1, true).with_delay(10),
            StubMatcher::new("b", 10, true).with_delay(2000),
        ]));
        let mut tracker = TimelineTracker::new();
        let result = runner
            .run_with_priority_wait("q", &ctx(), Some(&mut tracker))
            .await;
        assert!(result.has_match());
        assert!(
            !tracker
                .events()
                .iter()
                .any(|e| e.kind() == EventKind::MatcherCancelled)
        );
    }
}
