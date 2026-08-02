//! Result of `ParallelCoordinator::coordinate`. Mirrors Java
//! `CoordinatorResult`.

use crate::duplexagent::matcher::MatchResult;

use super::LlmPendingResult;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ResultSource {
    Matcher,
    Llm,
    Error,
}

#[derive(Clone)]
pub struct CoordinatorResult {
    source: ResultSource,
    match_result: Option<MatchResult>,
    llm_pending: Option<LlmPendingResult>,
    all_matcher_results: Vec<MatchResult>,
    error_message: Option<String>,
}

impl CoordinatorResult {
    fn new(
        source: ResultSource,
        match_result: Option<MatchResult>,
        llm_pending: Option<LlmPendingResult>,
        all_matcher_results: Vec<MatchResult>,
        error_message: Option<String>,
    ) -> Self {
        Self {
            source,
            match_result,
            llm_pending,
            all_matcher_results,
            error_message,
        }
    }

    /// Mirror Java `fromMatcher`.
    pub fn from_matcher(matched: MatchResult, all: Vec<MatchResult>) -> Self {
        Self::new(ResultSource::Matcher, Some(matched), None, all, None)
    }

    /// Mirror Java `fromLlm`.
    pub fn from_llm(pending: LlmPendingResult, all: Vec<MatchResult>) -> Self {
        Self::new(ResultSource::Llm, None, Some(pending), all, None)
    }

    /// Mirror Java `error`.
    pub fn error(error: String, all: Vec<MatchResult>) -> Self {
        Self::new(ResultSource::Error, None, None, all, Some(error))
    }

    pub fn source(&self) -> ResultSource {
        self.source
    }
    pub fn match_result(&self) -> Option<&MatchResult> {
        self.match_result.as_ref()
    }
    pub fn llm_pending(&self) -> Option<&LlmPendingResult> {
        self.llm_pending.as_ref()
    }
    pub fn all_matcher_results(&self) -> &[MatchResult] {
        &self.all_matcher_results
    }
    pub fn error_message(&self) -> Option<&str> {
        self.error_message.as_deref()
    }

    pub fn is_matcher(&self) -> bool {
        self.source == ResultSource::Matcher
    }
    pub fn is_llm(&self) -> bool {
        self.source == ResultSource::Llm
    }
    pub fn is_error(&self) -> bool {
        self.source == ResultSource::Error
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::context_engine::context::ModelContext;
    use crate::controller::schema::event::{Event, EventType};
    use crate::foundation::llm::{AssistantMessage, UserMessage};
    use std::collections::HashMap;

    fn mr(id: &str) -> MatchResult {
        MatchResult::matched_with(id, 1, "task_a", HashMap::new())
    }

    fn pending() -> LlmPendingResult {
        LlmPendingResult::new(
            AssistantMessage::new("resp"),
            UserMessage::new("hi"),
            ModelContext::new("s1", 200),
            Event::new(EventType::Input),
        )
    }

    #[test]
    fn from_matcher_factory() {
        let r = CoordinatorResult::from_matcher(mr("m1"), vec![mr("m2")]);
        assert!(r.is_matcher());
        assert!(!r.is_llm());
        assert_eq!(r.match_result().unwrap().matcher_id(), "m1");
        assert_eq!(r.all_matcher_results().len(), 1);
        assert!(r.llm_pending().is_none());
        assert!(r.error_message().is_none());
    }

    #[test]
    fn from_llm_factory() {
        let r = CoordinatorResult::from_llm(pending(), vec![]);
        assert!(r.is_llm());
        assert!(r.llm_pending().is_some());
        assert!(r.match_result().is_none());
    }

    #[test]
    fn error_factory() {
        let r = CoordinatorResult::error("boom".to_string(), vec![]);
        assert!(r.is_error());
        assert_eq!(r.error_message(), Some("boom"));
    }
}
