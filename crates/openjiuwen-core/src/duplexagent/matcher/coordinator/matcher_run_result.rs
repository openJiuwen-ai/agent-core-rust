//! Aggregated result from `MatcherRunner`. Mirrors Java `MatcherRunResult`.

use crate::duplexagent::matcher::MatchResult;

#[derive(Debug, Clone)]
pub struct MatcherRunResult {
    has_match: bool,
    matched_result: Option<MatchResult>,
    completed_results: Vec<MatchResult>,
    error_message: Option<String>,
}

impl MatcherRunResult {
    fn new(
        has_match: bool,
        matched_result: Option<MatchResult>,
        completed_results: Vec<MatchResult>,
        error_message: Option<String>,
    ) -> Self {
        Self {
            has_match,
            matched_result,
            completed_results,
            error_message,
        }
    }

    /// Mirror Java `matched`: combine current-priority results with all
    /// completed results into `completedResults`.
    pub fn matched(
        matched: MatchResult,
        current_priority_results: Vec<MatchResult>,
        all_completed_results: Vec<MatchResult>,
    ) -> Self {
        let mut combined = current_priority_results;
        combined.extend(all_completed_results);
        Self::new(true, Some(matched), combined, None)
    }

    /// Mirror Java `noMatch`.
    pub fn no_match(all_results: Vec<MatchResult>) -> Self {
        Self::new(false, None, all_results, None)
    }

    /// Mirror Java `error`.
    pub fn error(error: String, results: Vec<MatchResult>) -> Self {
        Self::new(false, None, results, Some(error))
    }

    pub fn has_match(&self) -> bool {
        self.has_match
    }
    pub fn matched_result(&self) -> Option<&MatchResult> {
        self.matched_result.as_ref()
    }
    pub fn completed_results(&self) -> &[MatchResult] {
        &self.completed_results
    }
    pub fn error_message(&self) -> Option<&str> {
        self.error_message.as_deref()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn mr(id: &str, matched: bool) -> MatchResult {
        if matched {
            MatchResult::matched_with(id, 1, "task_a", std::collections::HashMap::new())
        } else {
            MatchResult::no_match(id, 1)
        }
    }

    #[test]
    fn matched_combines_results() {
        let r = MatcherRunResult::matched(
            mr("m1", true),
            vec![mr("m2", true)],
            vec![mr("m3", false)],
        );
        assert!(r.has_match());
        assert_eq!(r.matched_result().unwrap().matcher_id(), "m1");
        assert_eq!(r.completed_results().len(), 2);
        assert!(r.error_message().is_none());
    }

    #[test]
    fn no_match_factory() {
        let r = MatcherRunResult::no_match(vec![mr("m1", false)]);
        assert!(!r.has_match());
        assert!(r.matched_result().is_none());
        assert_eq!(r.completed_results().len(), 1);
    }

    #[test]
    fn error_factory() {
        let r = MatcherRunResult::error("boom".to_string(), vec![]);
        assert!(!r.has_match());
        assert_eq!(r.error_message(), Some("boom"));
    }
}
