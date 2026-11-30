//! Result of a `TaskMatcher::match` invocation. Mirrors Java `MatchResult`
//! (a record).
//!
//! Java `presetAnswer` is `Object` and `params` is `Map<String,Object>`; Rust
//! uses `serde_json::Value` for both (the only JSON-able carriers available).

use std::collections::HashMap;
use std::time::{SystemTime, UNIX_EPOCH};

use serde_json::Value;

#[derive(Debug, Clone, PartialEq)]
pub struct MatchResult {
    matched: bool,
    matcher_id: String,
    priority: i32,
    task_type: Option<String>,
    // Java `params` is `Map<String,Object>` and may be `null` (`noMatch` /
    // `qaMatched` leave it `null`; `matched` carries a - possibly empty - map).
    // Rust models that as `Option`: `None` == Java `null`, `Some(map)` == the
    // non-null map (an empty map is still `Some`).
    params: Option<HashMap<String, Value>>,
    preset_answer: Option<Value>,
    complete_time_ms: i64,
}

impl MatchResult {
    pub fn matched(&self) -> bool {
        self.matched
    }
    pub fn matcher_id(&self) -> &str {
        &self.matcher_id
    }
    pub fn priority(&self) -> i32 {
        self.priority
    }
    pub fn task_type(&self) -> Option<&str> {
        self.task_type.as_deref()
    }
    pub fn params(&self) -> Option<&HashMap<String, Value>> {
        self.params.as_ref()
    }
    pub fn preset_answer(&self) -> Option<&Value> {
        self.preset_answer.as_ref()
    }
    pub fn complete_time_ms(&self) -> i64 {
        self.complete_time_ms
    }

    /// Non-match result - mirrors Java `noMatch`.
    pub fn no_match(matcher_id: &str, priority: i32) -> Self {
        Self {
            matched: false,
            matcher_id: matcher_id.to_string(),
            priority,
            task_type: None,
            params: None,
            preset_answer: None,
            complete_time_ms: now_millis(),
        }
    }

    /// Successful match routing to a task type - mirrors Java `matched`. Named
    /// `matched_with` to avoid clashing with the `matched()` accessor.
    pub fn matched_with(
        matcher_id: &str,
        priority: i32,
        task_type: &str,
        params: HashMap<String, Value>,
    ) -> Self {
        Self {
            matched: true,
            matcher_id: matcher_id.to_string(),
            priority,
            task_type: Some(task_type.to_string()),
            params: Some(params),
            preset_answer: None,
            complete_time_ms: now_millis(),
        }
    }

    /// QA direct match with a preset answer - mirrors Java `qaMatched`.
    pub fn qa_matched(matcher_id: &str, priority: i32, preset_answer: Value) -> Self {
        Self {
            matched: true,
            matcher_id: matcher_id.to_string(),
            priority,
            task_type: Some("qa_direct".to_string()),
            params: None,
            preset_answer: Some(preset_answer),
            complete_time_ms: now_millis(),
        }
    }

    /// Relabel an existing result with a new matcher id + priority, preserving
    /// matched/task_type/params/preset_answer/complete_time_ms - mirrors the
    /// Java `PriorityOverrideTaskMatcher` 7-arg `new MatchResult(...)` rebuild.
    pub fn relabel(source: &MatchResult, matcher_id: &str, priority: i32) -> Self {
        Self {
            matched: source.matched,
            matcher_id: matcher_id.to_string(),
            priority,
            task_type: source.task_type.clone(),
            params: source.params.clone(),
            preset_answer: source.preset_answer.clone(),
            complete_time_ms: source.complete_time_ms,
        }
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

    #[test]
    fn no_match_factory() {
        let r = MatchResult::no_match("m1", 1);
        assert!(!r.matched());
        assert_eq!(r.matcher_id(), "m1");
        assert_eq!(r.priority(), 1);
        assert!(r.task_type().is_none());
        assert!(r.preset_answer().is_none());
    }

    #[test]
    fn matched_factory() {
        let mut params = HashMap::new();
        params.insert("k".to_string(), Value::from("v"));
        let r = MatchResult::matched_with("m1", 2, "task_a", params);
        assert!(r.matched());
        assert_eq!(r.task_type(), Some("task_a"));
        assert_eq!(r.params().unwrap().get("k"), Some(&Value::from("v")));
    }

    #[test]
    fn qa_matched_factory() {
        let r = MatchResult::qa_matched("m1", 3, Value::from("answer"));
        assert!(r.matched());
        assert_eq!(r.task_type(), Some("qa_direct"));
        assert_eq!(r.preset_answer(), Some(&Value::from("answer")));
    }
}
