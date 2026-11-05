//! Duplex-agent matcher: routes user input to task types and tool calls.
//! Mirrors Java `com.openjiuwen.core.duplexagent.matcher`.

// —— 2026-10-11（C15 门面收窄）：**组内平铺** ——
//
// 子文件/子目录一律 `pub(crate)`，对外只走下方 `pub use` 清单（清单文档 §5 ⑩
// 的目标项，实测 jni ∪ jiuwen-va 消费面）。crate 内深路径不变；非目标项的原
// `pub use` 就地改 `pub(crate) use`（crate 内旧路径照旧可用）。
pub(crate) mod abstract_task_matcher;
pub(crate) mod coordinator;
pub(crate) mod match_context;
pub(crate) mod match_result;
pub(crate) mod matcher_query_utils;
pub(crate) mod matcher_registry;
pub(crate) mod matcher_result_handler;
pub(crate) mod matcher_tool_call_utils;
pub(crate) mod task_matcher;

// —— 组内平铺 ——
pub use match_context::MatchContext;
pub use match_result::MatchResult;
pub use task_matcher::TaskMatcher;
// C ABI 等外部 Host 复用注册与优先级执行，不公开协调器内部模块。
pub use matcher_registry::MatcherRegistry;
pub use coordinator::matcher_runner::MatcherRunner;
pub use coordinator::matcher_run_result::MatcherRunResult;
pub use coordinator::timeline_tracker::TimelineTracker;

// crate 内沿用（非对外项）
pub(crate) use abstract_task_matcher::AbstractTaskMatcher;
pub(crate) use matcher_result_handler::MatcherResultHandler;
