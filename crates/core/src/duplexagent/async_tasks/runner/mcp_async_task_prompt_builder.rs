//! Runner-internal prompt assembly for MCP async task lifecycle rounds.
//! Mirrors Java `com.openjiuwen.core.duplexagent.async.runner.McpAsyncTaskPromptBuilder`
//! (final class with static methods -> free functions, matching
//! `McpInputRespJsonUtil`).
//!
//! Java `safe(String)` (null -> "") collapses - rust `&str`/`String` are
//! non-null (an absent value is the empty string). Java `resolveMessage`'s
//! `req.message() != null` guard is dead (rust `String` non-null) - the `"(无)"`
//! fallback is retained for parity but unreachable.

use serde_json::Value;

use crate::duplexagent::async_tasks::api::mcp_async_task_prompt_config::McpAsyncTaskPromptConfig;
use crate::duplexagent::async_tasks::input::mcp_pending_input_snapshot::McpPendingInputSnapshot;

/// Mirrors Java `buildDelegateResumeHint(config, snapshot)`.
pub fn build_delegate_resume_hint(
    config: &McpAsyncTaskPromptConfig,
    snapshot: &McpPendingInputSnapshot,
) -> String {
    let placeholders: [(&str, String); 5] = [
        ("{mcp_task_id}", snapshot.mcp_task_id.clone()),
        ("{correlation_id}", snapshot.correlation_id.clone()),
        ("{message}", snapshot.elicit_message.clone()),
        (
            "{requested_schema_json}",
            snapshot.requested_schema_json.clone(),
        ),
        (
            "{example_content_json}",
            snapshot.example_content_json.clone(),
        ),
    ];
    apply_placeholders(config.delegate_resume_hint_template(), &placeholders)
}

/// Mirrors Java `buildCompletePrompt(config, resultText)`.
pub fn build_complete_prompt(config: &McpAsyncTaskPromptConfig, result_text: &str) -> String {
    apply_placeholders(
        config.complete_template(),
        &[("{result}", result_text.to_string())],
    )
}

/// Mirrors Java `buildCancelledPrompt(config, reasonText)`.
pub fn build_cancelled_prompt(config: &McpAsyncTaskPromptConfig, reason_text: &str) -> String {
    apply_placeholders(
        config.cancelled_template(),
        &[("{reason}", reason_text.to_string())],
    )
}

/// Mirrors Java `buildFailedPrompt(config, reasonText)`.
pub fn build_failed_prompt(config: &McpAsyncTaskPromptConfig, reason_text: &str) -> String {
    apply_placeholders(
        config.failed_template(),
        &[("{reason}", reason_text.to_string())],
    )
}

/// Mirrors Java `applyPlaceholders` (private). Sequential `str::replace` (java
/// `String.replace`); order is irrelevant for non-overlapping placeholders.
fn apply_placeholders(template: &str, placeholders: &[(&str, String)]) -> String {
    let mut result = template.to_string();
    for (key, value) in placeholders {
        result = result.replace(key, value);
    }
    result
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::duplexagent::async_tasks::input::McpPendingInputSnapshot;

    fn config() -> McpAsyncTaskPromptConfig {
        McpAsyncTaskPromptConfig::default()
    }

    #[test]
    fn build_complete_prompt_substitutes_result() {
        let p = build_complete_prompt(&config(), "done");
        assert!(p.contains("结果: done"));
        assert!(!p.contains("{result}"));
    }

    #[test]
    fn build_cancelled_and_failed_substitute_reason() {
        let c = build_cancelled_prompt(&config(), "user-cancelled");
        assert!(c.contains("原因: user-cancelled"));
        let f = build_failed_prompt(&config(), "boom");
        assert!(f.contains("原因: boom"));
    }

    #[test]
    fn build_delegate_resume_hint_substitutes_snapshot() {
        let snapshot = McpPendingInputSnapshot::new(
            "t1",
            "c1",
            "{\"text\":\"x\"}",
            "问句",
            "{\"type\":\"object\"}",
        );
        let p = build_delegate_resume_hint(&config(), &snapshot);
        assert!(p.contains("mcp_task_id=t1"));
        assert!(p.contains("correlation_id=c1"));
        assert!(p.contains("问句"));
        assert!(p.contains("\"type\":\"object\""));
        // example_content_json is inlined into the hint example.
        assert!(p.contains("{\"text\":\"x\"}"));
        assert!(!p.contains("{mcp_task_id}"));
        assert!(!p.contains("{example_content_json}"));
    }
}
