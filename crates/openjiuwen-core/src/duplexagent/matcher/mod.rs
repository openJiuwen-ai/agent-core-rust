//! Duplex-agent matcher: routes user input to task types and tool calls.
//! Mirrors Java `com.openjiuwen.core.duplexagent.matcher`.

pub mod abstract_task_matcher;
pub mod coordinator;
pub mod match_context;
pub mod match_result;
pub mod matcher_query_utils;
pub mod matcher_registry;
pub mod matcher_result_handler;
pub mod matcher_tool_call_utils;
pub mod task_matcher;

pub use abstract_task_matcher::AbstractTaskMatcher;
pub use match_context::MatchContext;
pub use match_result::MatchResult;
pub use matcher_registry::MatcherRegistry;
pub use matcher_result_handler::MatcherResultHandler;
pub use task_matcher::TaskMatcher;
