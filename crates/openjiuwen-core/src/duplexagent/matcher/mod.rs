//! Duplex-agent matcher: routes user input to task types and tool calls.
//! Mirrors Java `com.openjiuwen.core.duplexagent.matcher`.
//!
//! The `TaskMatcher` trait + `MatcherRegistry`/`MatcherResultHandler` runtime
//! still depend on the live session/LLM wiring; pure-data + context types
//! (`MatchResult`, `MatchContext`, query/tool-call utils) are sunk here.

pub mod coordinator;
pub mod match_context;
pub mod match_result;
pub mod matcher_query_utils;
pub mod matcher_registry;
pub mod matcher_tool_calls;
pub mod task_matcher;

pub use match_context::MatchContext;
pub use match_result::MatchResult;
pub use matcher_registry::MatcherRegistry;
pub use task_matcher::{AbstractTaskMatcher, TaskMatcher};
