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

    /// Extract the `query` field from a tool-call arguments payload.
    /// Mirrors package-private Java `extractQueryFromToolArgs(Object)`.
    /// Returns `None` when the args are not an object, lack a `query` key,
    /// or the value is blank.
    pub fn extract_query_from_tool_args(tool_args: &str) -> Option<String> {
        let args = parse_args(tool_args);
        let query = args.get("query")?;
        let text = match query {
            serde_json::Value::String(s) => s.clone(),
            other => other.to_string(),
        };
        let trimmed = text.trim();
        if trimmed.is_empty() {
            None
        } else {
            Some(trimmed.to_string())
        }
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
