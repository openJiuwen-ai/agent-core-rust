//! Matcher abstraction for routing user input to task types and tool calls.
//! Mirrors Java `TaskMatcher` (1:1 file mirror, interface). The shared-identity
//! base class lives in the sibling [`super::abstract_task_matcher`] (Java
//! `AbstractTaskMatcher`).
//!
//! Rust `build_assistant_message` returns a unified [`BaseMessage``] with
//! `role="assistant"` (Java returns the `AssistantMessage` subclass). This
//! keeps the rust pipeline type-uniform — `MessageStamper::stamp_assistant`
//! and `UaCommitHelper::commit_ua_pair` both take `&BaseMessage`, so no
//! subclass bridging is needed.
//!
//! `Task` lives in `controller::task`; `ToolCall` in `foundation::llm`.

use crate::controller::task::Task;
use crate::foundation::llm::tool_call::ToolCall;
use crate::foundation::llm::BaseMessage;
use serde_json::Value;

use super::match_context::MatchContext;
use super::match_result::MatchResult;

/// Matcher abstraction for routing user input to task types and tool calls.
/// Mirrors Java `TaskMatcher`.
pub trait TaskMatcher: Send + Sync {
    /// Priority value; lower numbers run first.
    fn get_priority(&self) -> i32;

    /// Stable matcher identifier for logging and registry lookup.
    fn get_matcher_id(&self) -> &str;

    /// Match the user query against this matcher.
    fn match_query(&self, query: &str, context: &MatchContext) -> MatchResult;

    /// Build tool calls from a successful match result.
    fn build_tool_calls(
        &self,
        result: &MatchResult,
        context: &MatchContext,
        task: &Task,
    ) -> Vec<ToolCall>;

    /// Build an assistant message that can be flushed into model context.
    /// Mirrors the Java default method. With no tool calls the content is the
    /// preset answer (stringified) or `Value::Null` when absent; with tool
    /// calls the message carries them and content is `Value::Null`.
    fn build_assistant_message(
        &self,
        tool_calls: &[ToolCall],
        result: &MatchResult,
    ) -> BaseMessage {
        if tool_calls.is_empty() {
            let content = match result.preset_answer() {
                Some(v) => value_to_string(v),
                None => Value::Null,
            };
            return BaseMessage {
                role: "assistant".to_string(),
                content,
                name: None,
                tool_call_id: None,
                tool_calls: None,
                reasoning_content: None,
                metadata: None,
            };
        }
        BaseMessage {
            role: "assistant".to_string(),
            content: Value::Null,
            name: None,
            tool_call_id: None,
            tool_calls: Some(tool_calls.to_vec()),
            reasoning_content: None,
            metadata: None,
        }
    }
}

/// Stringify a value the way Java `String.valueOf(Object)` does: strings pass
/// through; null → `Value::Null` (so the caller's `None` branch already
/// handles null); booleans/numbers stringify.
fn value_to_string(v: &Value) -> Value {
    match v {
        Value::String(s) => Value::String(s.clone()),
        Value::Null => Value::Null,
        other => Value::String(other.to_string()),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::duplexagent::matcher::abstract_task_matcher::AbstractTaskMatcher;

    /// A minimal concrete matcher to exercise the default method + base class.
    struct DummyMatcher {
        base: AbstractTaskMatcher,
    }

    impl TaskMatcher for DummyMatcher {
        fn get_priority(&self) -> i32 {
            self.base.priority()
        }
        fn get_matcher_id(&self) -> &str {
            self.base.matcher_id()
        }
        fn match_query(&self, _query: &str, _context: &MatchContext) -> MatchResult {
            self.base.no_match()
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

    fn dummy() -> DummyMatcher {
        DummyMatcher {
            base: AbstractTaskMatcher::new("dummy", 5),
        }
    }

    #[test]
    fn build_assistant_message_with_preset_answer() {
        let m = dummy();
        let result = MatchResult::qa_matched("dummy", 5, Value::from("hello"));
        // no tool calls → content is the preset answer
        let msg = m.build_assistant_message(&[], &result);
        assert_eq!(msg.role, "assistant");
        assert_eq!(msg.content, Value::String("hello".into()));
        assert!(msg.tool_calls.is_none());
    }

    #[test]
    fn build_assistant_message_no_preset_is_null() {
        let m = dummy();
        let result = m.base.no_match();
        let msg = m.build_assistant_message(&[], &result);
        assert_eq!(msg.content, Value::Null);
    }

    #[test]
    fn build_assistant_message_with_tool_calls() {
        let m = dummy();
        let result =
            MatchResult::matched_with("dummy", 5, "task_a", std::collections::HashMap::new());
        let tc = ToolCall::new("tc1", "search", "{}");
        let msg = m.build_assistant_message(&[tc], &result);
        assert_eq!(msg.content, Value::Null);
        assert!(msg.tool_calls.is_some());
        assert_eq!(msg.tool_calls.as_ref().unwrap().len(), 1);
    }
}
