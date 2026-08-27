//! Coordinator result/timeline DTOs + live coordination classes. Mirrors Java
//! `com.openjiuwen.core.duplexagent.matcher.coordinator`.
//!
//! `LlmPendingResult` owns a `ModelContext` clone (rust unified Java's
//! `ModelContext`/`SessionModelContext` into one concrete struct).
//! `CoordinatorResult` references `LlmPendingResult`.
//!
//! Live coordination (`ParallelCoordinator`/`MatcherRunner`/`LlmAsyncRunner`/
//! `ReactLlmRunner`/`ParallelCoordination`) is sunk: Java's `ExecutorService` +
//! `CompletableFuture` concurrency collapses to the ambient tokio runtime
//! (`spawn_blocking` for sync matchers, `tokio::spawn` for the async LLM,
//! `JoinHandle::abort` for cancellation). Java `CoordinatorExecutors` (the
//! executor factory/shutdown helper) folds away - it has no rust consumer once
//! the executor is ambient, so it is not ported as a standalone module.

pub mod coordinator_result;
pub mod llm_async_runner;
pub mod llm_pending_result;
pub mod llm_pending_task_registry;
pub mod matcher_run_result;
pub mod matcher_runner;
pub mod parallel_coordination;
pub mod parallel_coordinator;
pub mod react_llm_runner;
pub mod timeline_tracker;

pub use coordinator_result::{CoordinatorResult, ResultSource};
pub use llm_async_runner::LlmAsyncRunner;
pub use llm_pending_result::LlmPendingResult;
pub use llm_pending_task_registry::{contains as llm_pending_contains, store as store_llm_pending, take as take_llm_pending};
pub use matcher_run_result::MatcherRunResult;
pub use matcher_runner::MatcherRunner;
pub use parallel_coordinator::ParallelCoordinator;
pub use react_llm_runner::{PlanInvoker, ReactLlmRunner};
pub use timeline_tracker::{EventKind, TimelineEvent, TimelineTracker};
