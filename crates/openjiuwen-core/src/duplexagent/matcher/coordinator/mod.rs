//! Coordinator result/timeline DTOs. Mirrors Java
//! `com.openjiuwen.core.duplexagent.matcher.coordinator`.
//!
//! `LlmPendingResult` owns a `ModelContext` clone (rust unified Java's
//! `ModelContext`/`SessionModelContext` into one concrete struct). `CoordinatorResult`
//! references `LlmPendingResult`.
//! `ParallelCoordinator`/`MatcherRunner`/`LlmAsyncRunner`/`ReactLlmRunner`/
//! `ParallelCoordination`/`CoordinatorExecutors` depend on LLM + Executor and
//! are deferred.

pub mod coordinator_result;
pub mod llm_pending_result;
pub mod matcher_run_result;
pub mod timeline_tracker;

pub use coordinator_result::{CoordinatorResult, ResultSource};
pub use llm_pending_result::LlmPendingResult;
pub use matcher_run_result::MatcherRunResult;
pub use timeline_tracker::{EventKind, TimelineEvent, TimelineTracker};
