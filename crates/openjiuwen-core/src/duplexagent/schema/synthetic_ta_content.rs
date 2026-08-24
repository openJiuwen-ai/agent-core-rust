//! In-flight delegation placeholder content + formatter.
//!
//! Mirrors Java:
//! - `SyntheticTaContent` / (legacy name) `InFlightPlaceholderContent` — the
//!   synthetic T*A* pair record used by demo `InFlightSyntheticTaFormatter`
//! - `InFlightPlaceholderFormatter` (`@FunctionalInterface` with a `DEFAULT`
//!   lambda)
//!
//! When a tool call is delegated to the background, a synthetic tool/assistant
//! message pair is injected so the foreground ReAct round can proceed without
//! the real result.

use serde::{Deserialize, Serialize};

/// Synthetic tool/assistant message texts injected while a delegation is
/// in flight.
///
/// Same shape as Java `record SyntheticTaContent(toolMessageContent,
/// assistantMessageContent)` (and the older `InFlightPlaceholderContent`
/// name). Both fields default to `""` (mirrors the Java compact constructor
/// null-coerce).
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct InFlightPlaceholderContent {
    #[serde(default)]
    pub tool_message_content: String,
    #[serde(default)]
    pub assistant_message_content: String,
}

/// Java-facing name for the synthetic T*A* pair — alias of
/// [`InFlightPlaceholderContent`].
///
/// Mirrors `com.openjiuwen.core.duplexagent.schema.SyntheticTaContent`.
pub type SyntheticTaContent = InFlightPlaceholderContent;

impl InFlightPlaceholderContent {
    pub fn new(
        tool_message_content: impl Into<String>,
        assistant_message_content: impl Into<String>,
    ) -> Self {
        Self {
            tool_message_content: tool_message_content.into(),
            assistant_message_content: assistant_message_content.into(),
        }
    }
}

/// Formats a synthetic in-flight placeholder pair - mirrors Java
/// `InFlightPlaceholderFormatter`.
pub trait InFlightPlaceholderFormatter: Send + Sync {
    fn format(
        &self,
        tool_name: Option<&str>,
        user_query: Option<&str>,
    ) -> InFlightPlaceholderContent;
}

/// Java demo-facing name — alias of [`InFlightPlaceholderFormatter`].
///
/// Mirrors `com.openjiuwen.core.duplexagent.schema.InFlightSyntheticTaFormatter`.
pub use InFlightPlaceholderFormatter as InFlightSyntheticTaFormatter;

/// Default formatter - mirrors the Java `DEFAULT` lambda.
pub struct DefaultInFlightPlaceholderFormatter;

impl InFlightPlaceholderFormatter for DefaultInFlightPlaceholderFormatter {
    fn format(
        &self,
        tool_name: Option<&str>,
        user_query: Option<&str>,
    ) -> InFlightPlaceholderContent {
        let user_blank = user_query.map_or(true, |q| q.trim().is_empty());
        // toolName == null AND (userQuery == null || blank) -> ("", "")
        if tool_name.map_or(true, |n| n.is_empty()) && user_blank {
            return InFlightPlaceholderContent::default();
        }
        let name = tool_name.unwrap_or("");
        let query_part = if user_blank {
            String::new()
        } else {
            format!("（{}）", user_query.unwrap_or("").trim())
        };
        InFlightPlaceholderContent::new(
            format!("[synthetic/in_flight] {}{} 正在后台执行…", name, query_part),
            format!("已知 {} 已在后台执行，我将先处理用户的新请求。", name),
        )
    }
}

/// Convenience accessor for the default formatter instance.
pub fn default_formatter() -> DefaultInFlightPlaceholderFormatter {
    DefaultInFlightPlaceholderFormatter
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn empty_when_both_absent() {
        let c = DefaultInFlightPlaceholderFormatter.format(None, None);
        assert_eq!(c, InFlightPlaceholderContent::default());
    }

    #[test]
    fn builds_synthetic_pair_with_query() {
        let c = DefaultInFlightPlaceholderFormatter.format(Some("search"), Some("  find x  "));
        assert!(c
            .tool_message_content
            .starts_with("[synthetic/in_flight] search（find x）"));
        assert!(c.assistant_message_content.contains("search"));
    }

    #[test]
    fn query_only_with_no_tool_name() {
        let c = DefaultInFlightPlaceholderFormatter.format(None, Some("q"));
        // name="" + query_part="（q）"
        assert!(c
            .tool_message_content
            .starts_with("[synthetic/in_flight] （q）"));
    }

    #[test]
    fn synthetic_ta_content_alias_matches_placeholder() {
        let ta: SyntheticTaContent = SyntheticTaContent::new("tool-line", "assistant-line");
        let placeholder: InFlightPlaceholderContent = ta.clone();
        assert_eq!(placeholder.tool_message_content, "tool-line");
        assert_eq!(placeholder.assistant_message_content, "assistant-line");
        assert_eq!(
            ta,
            InFlightPlaceholderContent::new("tool-line", "assistant-line")
        );
    }
}
