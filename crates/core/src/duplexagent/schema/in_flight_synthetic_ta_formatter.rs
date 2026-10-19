//! SPI for formatting synthetic T*A* messages when a new user turn commits
//! in-flight delegations (close the interrupted round before handling the
//! barge).
//!
//! Mirrors Java `InFlightSyntheticTaFormatter` (1:1 file mirror,
//! `@FunctionalInterface` with a `DEFAULT` lambda). Register on
//! `ReactRuntimeConfig`. Takes tool name / user query rather than
//! `InFlightDelegation` so this contract stays free of the `delegation`
//! implementation package.
//!
//! The trait carries the rust-internal name [`InFlightPlaceholderFormatter`]
//! (the crate's established name) plus the Java-facing alias
//! [`InFlightSyntheticTaFormatter`], matching the historical java naming pair.

use super::synthetic_ta_content::InFlightPlaceholderContent;

/// Formats a synthetic in-flight placeholder pair - mirrors Java
/// `InFlightSyntheticTaFormatter` (rust-internal name kept from the original
/// port).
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
        // Java: `toolName == null && (userQuery == null || isBlank)` -> ("","").
        // Only a *null* tool name triggers the empty result — an empty
        // (non-null) name formats as `name = ""` and proceeds.
        if tool_name.is_none() && user_blank {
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
    fn empty_non_null_tool_name_does_not_trigger_empty_result() {
        // Java checks `toolName == null`, not blank: an empty (non-null) name
        // formats with `name = ""` instead of returning ("","").
        let c = DefaultInFlightPlaceholderFormatter.format(Some(""), None);
        assert_eq!(
            c.tool_message_content,
            "[synthetic/in_flight]  正在后台执行…"
        );
        assert_eq!(
            c.assistant_message_content,
            "已知  已在后台执行，我将先处理用户的新请求。"
        );
    }
}
