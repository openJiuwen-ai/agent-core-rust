//! Helper for remote-agent tool-call argument parsing.
//!
//! Mirrors Java `InFlightDelegationToolCallFilter`. Formerly dropped duplicate
//! same-tool+query calls while one was in-flight. That starved barge handoff
//! (planned `{*}-agent` toolCalls must still execute / queue). Filtering is
//! intentionally a no-op; callers should always run the planned toolCalls.
//!
//! In Java the methods accept the `Session` interface and silently no-op unless
//! the concrete instance is an `AgentSessionApi`. In Rust `filter_duplicates`
//! drops the session parameter entirely (it is unused once filtering became a
//! no-op identity transform); `extract_query_from_tool_args` takes the raw
//! `&str` arguments payload directly.

use crate::foundation::llm::tool_call::ToolCall;

use super::delegation_tool_args_util::parse_args;

/// Process-wide helper; all access is via associated functions.
pub struct InFlightDelegationToolCallFilter {
    _private: (),
}

impl InFlightDelegationToolCallFilter {
    /// Identity transform — planned toolCalls are never dropped for in-flight
    /// duplicates. Mirrors Java `filterDuplicates(Session, List<ToolCall>)`.
    ///
    /// The session parameter is dropped: filtering is a no-op so no session
    /// lookup is needed. Returns the input unchanged.
    pub fn filter_duplicates(tool_calls: Vec<ToolCall>) -> Vec<ToolCall> {
        tool_calls
    }

    /// Extract the user-facing query from a tool-call arguments payload —
    /// prefers `query`, falls back to `subtask` (SA remote-agent tools such as
    /// `{*}-agent` often use the latter). Mirrors Java
    /// `DelegationToolArgsUtil.extractUserText`.
    /// Returns `None` when the args are not an object, lack both keys,
    /// or the values are blank.
    pub fn extract_query_from_tool_args(tool_args: &str) -> Option<String> {
        let args = parse_args(tool_args);
        for key in ["query", "subtask"] {
            let Some(value) = args.get(key) else {
                continue;
            };
            let text = match value {
                serde_json::Value::String(s) => s.clone(),
                other => other.to_string(),
            };
            let trimmed = text.trim();
            if !trimmed.is_empty() {
                return Some(trimmed.to_string());
            }
        }
        None
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn filter_duplicates_is_identity() {
        let calls = vec![ToolCall {
            id: Some("c1".to_string()),
            type_: "function".to_string(),
            name: "navi_search".to_string(),
            arguments: r#"{"query":"x"}"#.to_string(),
            index: None,
        }];
        let out = InFlightDelegationToolCallFilter::filter_duplicates(calls.clone());
        assert_eq!(out.len(), 1);
        assert_eq!(out[0].id, calls[0].id);
    }

    #[test]
    fn filter_duplicates_empty_stays_empty() {
        assert!(InFlightDelegationToolCallFilter::filter_duplicates(Vec::new()).is_empty());
    }

    #[test]
    fn extract_query_string_value() {
        let q =
            InFlightDelegationToolCallFilter::extract_query_from_tool_args(r#"{"query":"去哪"}"#);
        assert_eq!(q.as_deref(), Some("去哪"));
    }

    #[test]
    fn extract_query_trims_whitespace() {
        let q =
            InFlightDelegationToolCallFilter::extract_query_from_tool_args(r#"{"query":"  hi  "}"#);
        assert_eq!(q.as_deref(), Some("hi"));
    }

    #[test]
    fn extract_query_blank_returns_none() {
        assert!(
            InFlightDelegationToolCallFilter::extract_query_from_tool_args(r#"{"query":"  "}"#)
                .is_none()
        );
    }

    #[test]
    fn extract_query_missing_key_returns_none() {
        assert!(
            InFlightDelegationToolCallFilter::extract_query_from_tool_args(r#"{"other":1}"#)
                .is_none()
        );
    }

    #[test]
    fn extract_query_falls_back_to_subtask() {
        // Mirrors Java `extractUserText`: prefer `query`, then `subtask`
        // (SA remote-agent tools like navi-agent use `subtask`).
        let q = InFlightDelegationToolCallFilter::extract_query_from_tool_args(
            r#"{"subtask":"导航去陆家嘴"}"#,
        );
        assert_eq!(q.as_deref(), Some("导航去陆家嘴"));
    }

    #[test]
    fn extract_query_prefers_query_over_subtask() {
        let q = InFlightDelegationToolCallFilter::extract_query_from_tool_args(
            r#"{"query":"去北京大学","subtask":"导航去陆家嘴"}"#,
        );
        assert_eq!(q.as_deref(), Some("去北京大学"));
    }

    #[test]
    fn extract_query_blank_query_falls_back_to_subtask() {
        let q = InFlightDelegationToolCallFilter::extract_query_from_tool_args(
            r#"{"query":"  ","subtask":"导航去陆家嘴"}"#,
        );
        assert_eq!(q.as_deref(), Some("导航去陆家嘴"));
    }

    #[test]
    fn extract_query_non_object_returns_none() {
        assert!(
            InFlightDelegationToolCallFilter::extract_query_from_tool_args("not json").is_none()
        );
        assert!(InFlightDelegationToolCallFilter::extract_query_from_tool_args("").is_none());
    }

    #[test]
    fn extract_query_non_string_value_stringifies() {
        // A non-string `query` (e.g. a number) is stringified, then trimmed.
        let q = InFlightDelegationToolCallFilter::extract_query_from_tool_args(r#"{"query":42}"#);
        assert_eq!(q.as_deref(), Some("42"));
    }
}
