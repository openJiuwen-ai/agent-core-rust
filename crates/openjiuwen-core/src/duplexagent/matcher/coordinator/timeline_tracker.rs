//! Records matcher/LLM coordination timeline events for debugging. Mirrors
//! Java `TimelineTracker`.

use std::time::{SystemTime, UNIX_EPOCH};

use crate::duplexagent::matcher::MatchResult;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum EventKind {
    MatcherStarted,
    MatcherCompleted,
    MatcherMatched,
    MatcherCancelled,
    LlmStarted,
    LlmCompleted,
    LlmCancelled,
    CoordinatorDecision,
}

#[derive(Debug, Clone)]
pub struct TimelineEvent {
    kind: EventKind,
    matcher_id: Option<String>,
    priority: i32,
    elapsed_ms: i64,
    detail: Option<String>,
}

impl TimelineEvent {
    pub fn kind(&self) -> EventKind {
        self.kind
    }
    pub fn matcher_id(&self) -> Option<&str> {
        self.matcher_id.as_deref()
    }
    pub fn priority(&self) -> i32 {
        self.priority
    }
    pub fn elapsed_ms(&self) -> i64 {
        self.elapsed_ms
    }
    pub fn detail(&self) -> Option<&str> {
        self.detail.as_deref()
    }
}

#[derive(Debug)]
pub struct TimelineTracker {
    start_time_ms: i64,
    events: Vec<TimelineEvent>,
}

impl Default for TimelineTracker {
    fn default() -> Self {
        Self::new()
    }
}

impl TimelineTracker {
    pub fn new() -> Self {
        Self {
            start_time_ms: now_millis(),
            events: Vec::new(),
        }
    }

    /// Mirror Java `record`.
    pub fn record(
        &mut self,
        kind: EventKind,
        matcher_id: Option<String>,
        priority: i32,
        detail: Option<String>,
    ) {
        self.events.push(TimelineEvent {
            kind,
            matcher_id,
            priority,
            elapsed_ms: now_millis() - self.start_time_ms,
            detail,
        });
    }

    /// Mirror Java `recordMatcherCompleted`.
    pub fn record_matcher_completed(&mut self, result: &MatchResult) {
        self.record(
            EventKind::MatcherCompleted,
            Some(result.matcher_id().to_string()),
            result.priority(),
            Some(format!("matched={}", result.matched())),
        );
    }

    /// Mirror Java `recordMatcherMatched`.
    pub fn record_matcher_matched(&mut self, result: &MatchResult) {
        self.record(
            EventKind::MatcherMatched,
            Some(result.matcher_id().to_string()),
            result.priority(),
            Some(format!(
                "taskType={}",
                result.task_type().unwrap_or("null")
            )),
        );
    }

    /// Mirror Java `getEvents` (defensive copy).
    pub fn events(&self) -> Vec<TimelineEvent> {
        self.events.clone()
    }

    pub fn start_time_ms(&self) -> i64 {
        self.start_time_ms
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
    use std::collections::HashMap;

    #[test]
    fn record_appends_events() {
        let mut t = TimelineTracker::new();
        assert!(t.events().is_empty());
        t.record(EventKind::MatcherStarted, None, 0, None);
        t.record(EventKind::LlmStarted, None, 0, Some("warmup".to_string()));
        let events = t.events();
        assert_eq!(events.len(), 2);
        assert_eq!(events[0].kind(), EventKind::MatcherStarted);
        assert_eq!(events[1].detail(), Some("warmup"));
        assert!(events[0].elapsed_ms >= 0);
    }

    #[test]
    fn record_matcher_helpers() {
        let mut t = TimelineTracker::new();
        let matched = MatchResult::matched_with("m1", 5, "task_a", HashMap::new());
        t.record_matcher_completed(&matched);
        t.record_matcher_matched(&matched);
        let events = t.events();
        assert_eq!(events[0].kind(), EventKind::MatcherCompleted);
        assert_eq!(events[0].matcher_id(), Some("m1"));
        assert_eq!(events[0].priority(), 5);
        assert_eq!(events[0].detail(), Some("matched=true"));
        assert_eq!(events[1].kind(), EventKind::MatcherMatched);
        assert_eq!(events[1].detail(), Some("taskType=task_a"));
    }
}
