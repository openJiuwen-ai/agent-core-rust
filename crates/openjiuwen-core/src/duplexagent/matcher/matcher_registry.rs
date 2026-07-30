//! Registry for `TaskMatcher` instances. Mirrors Java `MatcherRegistry`.
//!
//! Java's `ReentrantReadWriteLock` becomes a `RwLock`; matchers are held as
//! `Vec<Arc<dyn TaskMatcher>>` (Java `List<TaskMatcher>` of references) keyed
//! by id in a `HashMap<String, Arc<dyn TaskMatcher>>`. The priority-override
//! decorator (`PriorityOverrideTaskMatcher`) is a private inner struct.

use std::collections::HashMap;
use std::sync::{Arc, RwLock};

use crate::controller::task::Task;
use crate::foundation::llm::tool_call::ToolCall;
use crate::foundation::llm::BaseMessage;

use super::match_context::MatchContext;
use super::match_result::MatchResult;
use super::task_matcher::TaskMatcher;

/// Registry for `TaskMatcher` instances. Mirrors Java `MatcherRegistry`.
pub struct MatcherRegistry {
    lock: RwLock<RegistryState>,
}

struct RegistryState {
    matchers: Vec<Arc<dyn TaskMatcher>>,
    matcher_by_id: HashMap<String, Arc<dyn TaskMatcher>>,
}

impl Default for MatcherRegistry {
    fn default() -> Self {
        Self::new()
    }
}

impl MatcherRegistry {
    pub fn new() -> Self {
        Self {
            lock: RwLock::new(RegistryState {
                matchers: Vec::new(),
                matcher_by_id: HashMap::new(),
            }),
        }
    }

    /// Register a matcher, replacing any existing one with the same id.
    /// Mirrors Java `registerMatcher(TaskMatcher)`.
    pub fn register_matcher(&self, matcher: Arc<dyn TaskMatcher>) {
        let mut state = self.lock.write().unwrap();
        let id = matcher.get_matcher_id().to_string();
        state.matchers.retain(|m| m.get_matcher_id() != id);
        state.matchers.push(matcher.clone());
        state.matcher_by_id.insert(id, matcher);
        state.matchers.sort_by_key(|m| m.get_priority());
    }

    /// Register a matcher while overriding its priority for ordering.
    /// Mirrors Java `registerMatcher(TaskMatcher, int priority)`.
    pub fn register_matcher_with_priority(&self, matcher: Arc<dyn TaskMatcher>, priority: i32) {
        let wrapped: Arc<dyn TaskMatcher> =
            Arc::new(PriorityOverrideTaskMatcher::new(matcher, priority));
        self.register_matcher(wrapped);
    }

    /// Remove a matcher by id. Mirrors Java `removeMatcher`.
    pub fn remove_matcher(&self, matcher_id: &str) {
        if matcher_id.is_empty() {
            return;
        }
        let mut state = self.lock.write().unwrap();
        state.matchers.retain(|m| m.get_matcher_id() != matcher_id);
        state.matcher_by_id.remove(matcher_id);
    }

    /// Remove all matchers. Mirrors Java `clear`.
    pub fn clear(&self) {
        let mut state = self.lock.write().unwrap();
        state.matchers.clear();
        state.matcher_by_id.clear();
    }

    pub fn get_matcher_by_id(&self, matcher_id: &str) -> Option<Arc<dyn TaskMatcher>> {
        let state = self.lock.read().unwrap();
        state.matcher_by_id.get(matcher_id).cloned()
    }

    /// A snapshot copy of the registered matchers in priority order.
    /// Mirrors Java `getMatchers()` (`List.copyOf`).
    pub fn get_matchers(&self) -> Vec<Arc<dyn TaskMatcher>> {
        let state = self.lock.read().unwrap();
        state.matchers.clone()
    }

    pub fn size(&self) -> usize {
        let state = self.lock.read().unwrap();
        state.matchers.len()
    }
}

/// Priority-override decorator. Mirrors Java `PriorityOverrideTaskMatcher`.
/// On a match the result is relabeled with the overridden priority; on a
/// non-match a fresh `no_match` carries the overridden priority.
struct PriorityOverrideTaskMatcher {
    delegate: Arc<dyn TaskMatcher>,
    priority: i32,
}

impl PriorityOverrideTaskMatcher {
    fn new(delegate: Arc<dyn TaskMatcher>, priority: i32) -> Self {
        Self { delegate, priority }
    }
}

impl TaskMatcher for PriorityOverrideTaskMatcher {
    fn get_priority(&self) -> i32 {
        self.priority
    }

    fn get_matcher_id(&self) -> &str {
        self.delegate.get_matcher_id()
    }

    fn match_query(&self, query: &str, context: &MatchContext) -> MatchResult {
        let result = self.delegate.match_query(query, context);
        if !result.matched() {
            return MatchResult::no_match(self.delegate.get_matcher_id(), self.priority);
        }
        MatchResult::relabel(
            &result,
            result.matcher_id(),
            self.priority,
        )
    }

    fn build_tool_calls(
        &self,
        result: &MatchResult,
        context: &MatchContext,
        task: &Task,
    ) -> Vec<ToolCall> {
        self.delegate.build_tool_calls(result, context, task)
    }

    fn build_assistant_message(&self, tool_calls: &[ToolCall], result: &MatchResult) -> BaseMessage {
        self.delegate.build_assistant_message(tool_calls, result)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A controllable matcher for registry tests: matches when query == its id.
    struct StubMatcher {
        id: String,
        priority: i32,
    }

    impl StubMatcher {
        fn new(id: &str, priority: i32) -> Self {
            Self {
                id: id.to_string(),
                priority,
            }
        }
    }

    impl TaskMatcher for StubMatcher {
        fn get_priority(&self) -> i32 {
            self.priority
        }
        fn get_matcher_id(&self) -> &str {
            &self.id
        }
        fn match_query(&self, query: &str, _context: &MatchContext) -> MatchResult {
            if query == self.id {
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

    fn empty_ctx() -> MatchContext {
        use crate::session::agent_session::AgentSessionApi;
        MatchContext::new(Arc::new(AgentSessionApi::with_id(Some("s1"))))
    }

    #[test]
    fn register_and_size() {
        let reg = MatcherRegistry::new();
        assert_eq!(reg.size(), 0);
        reg.register_matcher(Arc::new(StubMatcher::new("a", 5)));
        reg.register_matcher(Arc::new(StubMatcher::new("b", 1)));
        assert_eq!(reg.size(), 2);
    }

    #[test]
    fn register_replaces_same_id() {
        let reg = MatcherRegistry::new();
        reg.register_matcher(Arc::new(StubMatcher::new("a", 5)));
        reg.register_matcher(Arc::new(StubMatcher::new("a", 9)));
        assert_eq!(reg.size(), 1);
        assert_eq!(reg.get_matchers()[0].get_priority(), 9);
    }

    #[test]
    fn matchers_sorted_by_priority() {
        let reg = MatcherRegistry::new();
        reg.register_matcher(Arc::new(StubMatcher::new("high", 99)));
        reg.register_matcher(Arc::new(StubMatcher::new("low", 1)));
        reg.register_matcher(Arc::new(StubMatcher::new("mid", 50)));
        let matchers = reg.get_matchers();
        let ids: Vec<_> = matchers.iter().map(|m| m.get_matcher_id()).collect();
        assert_eq!(ids, vec!["low", "mid", "high"]);
    }

    #[test]
    fn get_matcher_by_id() {
        let reg = MatcherRegistry::new();
        reg.register_matcher(Arc::new(StubMatcher::new("a", 5)));
        assert!(reg.get_matcher_by_id("a").is_some());
        assert!(reg.get_matcher_by_id("missing").is_none());
    }

    #[test]
    fn remove_matcher() {
        let reg = MatcherRegistry::new();
        reg.register_matcher(Arc::new(StubMatcher::new("a", 5)));
        reg.remove_matcher("a");
        assert_eq!(reg.size(), 0);
        reg.remove_matcher(""); // no-op, no panic
    }

    #[test]
    fn clear_removes_all() {
        let reg = MatcherRegistry::new();
        reg.register_matcher(Arc::new(StubMatcher::new("a", 1)));
        reg.register_matcher(Arc::new(StubMatcher::new("b", 2)));
        reg.clear();
        assert_eq!(reg.size(), 0);
    }

    #[test]
    fn priority_override_relabeled_on_match() {
        let reg = MatcherRegistry::new();
        reg.register_matcher_with_priority(Arc::new(StubMatcher::new("a", 5)), 100);
        let m = reg.get_matcher_by_id("a").unwrap();
        assert_eq!(m.get_priority(), 100);
        let ctx = empty_ctx();
        let result = m.match_query("a", &ctx);
        assert!(result.matched());
        assert_eq!(result.priority(), 100); // overridden, not 5
        assert_eq!(result.matcher_id(), "a");
    }

    #[test]
    fn priority_override_relabeled_on_no_match() {
        let reg = MatcherRegistry::new();
        reg.register_matcher_with_priority(Arc::new(StubMatcher::new("a", 5)), 100);
        let m = reg.get_matcher_by_id("a").unwrap();
        let ctx = empty_ctx();
        let result = m.match_query("not-a", &ctx);
        assert!(!result.matched());
        assert_eq!(result.priority(), 100);
    }
}
