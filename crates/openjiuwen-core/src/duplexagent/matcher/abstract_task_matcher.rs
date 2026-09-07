//! Base for `TaskMatcher` implementations with shared identity fields.
//! Mirrors Java `AbstractTaskMatcher` (1:1 file mirror). The `TaskMatcher`
//! trait this base implements lives in the sibling
//! [`super::task_matcher`] (Java `TaskMatcher`).

use super::match_result::MatchResult;

/// Base for `TaskMatcher` implementations with shared identity fields.
/// Mirrors Java `AbstractTaskMatcher`.
pub struct AbstractTaskMatcher {
    matcher_id: String,
    priority: i32,
}

impl AbstractTaskMatcher {
    /// Mirror Java `AbstractTaskMatcher(matcherId, priority)` — blank id panics
    /// (java throws `IllegalArgumentException`).
    pub fn new(matcher_id: &str, priority: i32) -> Self {
        let id = matcher_id.trim();
        if id.is_empty() {
            panic!("matcherId is required");
        }
        Self {
            matcher_id: id.to_string(),
            priority,
        }
    }

    pub fn matcher_id(&self) -> &str {
        &self.matcher_id
    }

    pub fn priority(&self) -> i32 {
        self.priority
    }

    /// Non-match result carrying this matcher's identity - mirrors Java
    /// `noMatch()`.
    pub fn no_match(&self) -> MatchResult {
        MatchResult::no_match(&self.matcher_id, self.priority)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn abstract_matcher_strips_id_and_rejects_blank() {
        let m = AbstractTaskMatcher::new("  m1  ", 1);
        assert_eq!(m.matcher_id(), "m1");
        assert_eq!(m.priority(), 1);
    }

    #[test]
    #[should_panic(expected = "matcherId is required")]
    fn abstract_matcher_blank_panics() {
        let _ = AbstractTaskMatcher::new("   ", 0);
    }

    #[test]
    fn no_match_carries_identity() {
        let m = AbstractTaskMatcher::new("dummy", 5);
        let r = m.no_match();
        assert!(!r.matched());
        assert_eq!(r.matcher_id(), "dummy");
        assert_eq!(r.priority(), 5);
    }
}
