//! SPI for formatting background delegation completion `U*` synthetic user
//! text.
//!
//! Mirrors Java `BackgroundCompletionQueryFormatter` (1:1 file mirror,
//! `@FunctionalInterface` with a `DEFAULT` lambda). Register on
//! `ReactRuntimeConfig` so the same formatter is used when building the
//! `InputEvent` and when the ReactLoop presents the user turn to the model.
//! The default text matches legacy `buildSyntheticUserQuery`.

use super::background_delegation_completion_payload::BackgroundDelegationCompletionPayload;

/// SPI for formatting background delegation completion `U*` synthetic user
/// text - mirrors Java `BackgroundCompletionQueryFormatter`.
pub trait BackgroundCompletionQueryFormatter: Send + Sync {
    fn format(&self, payload: Option<&BackgroundDelegationCompletionPayload>) -> String;
}

/// Default formatter - mirrors the Java `DEFAULT` lambda.
pub struct DefaultBackgroundCompletionQueryFormatter;

impl BackgroundCompletionQueryFormatter for DefaultBackgroundCompletionQueryFormatter {
    fn format(&self, payload: Option<&BackgroundDelegationCompletionPayload>) -> String {
        let payload = match payload {
            Some(p) => p,
            None => return String::new(),
        };
        let query_part = payload
            .user_query
            .as_deref()
            .filter(|q| !q.trim().is_empty())
            .map(|q| format!("（原请求：{}）", q.trim()))
            .unwrap_or_default();
        let tool_content =
            BackgroundDelegationCompletionPayload::format_tool_content(Some(payload));
        // Java `"...。" + "。工具结果：\n" + toolContent` — the period, the
        // "工具结果：" label and ONE newline (no extra line break after 。).
        format!(
            "后台委派已完成：{}{}。工具结果：\n{}",
            payload.tool_name, query_part, tool_content
        )
    }
}

/// Build the synthetic user query with an optional formatter override -
/// mirrors Java `BackgroundDelegationCompletionPayload.formatUserQuery`
/// (formatter defaults to the Java `DEFAULT` lambda).
pub fn format_user_query(
    payload: Option<&BackgroundDelegationCompletionPayload>,
    formatter: Option<&dyn BackgroundCompletionQueryFormatter>,
) -> String {
    match formatter {
        Some(f) => f.format(payload),
        None => DefaultBackgroundCompletionQueryFormatter.format(payload),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn default_formatter_query_shape() {
        let p = BackgroundDelegationCompletionPayload::new("c1", "search")
            .with_user_query("find x")
            .with_tool_result(serde_json::json!({"output": "done"}));
        let q = DefaultBackgroundCompletionQueryFormatter.format(Some(&p));
        assert!(q.starts_with("后台委派已完成：search（原请求：find x）"));
        assert!(q.contains("工具结果：\ndone"));
        // Java exact shape: "。工具结果：\n" — no extra newline after the
        // closing period.
        assert_eq!(
            q,
            "后台委派已完成：search（原请求：find x）。工具结果：\ndone"
        );
    }
}
