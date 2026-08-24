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
use crate::duplexagent::async_tasks::input::mcp_input_resp_json_util::build_example_content_json;
use crate::duplexagent::async_tasks::input::mcp_pending_input_snapshot::McpPendingInputSnapshot;
use crate::foundation::tool::mcp::task::elicit::{requested_schema, ElicitFormRequest};

/// Mirrors Java `buildDelegateResumeHint(config, snapshot)`.
pub fn build_delegate_resume_hint(
    config: &McpAsyncTaskPromptConfig,
    snapshot: &McpPendingInputSnapshot,
) -> String {
    let placeholders: [(&str, String); 3] = [
        ("{mcp_task_id}", snapshot.mcp_task_id.clone()),
        ("{correlation_id}", snapshot.correlation_id.clone()),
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

/// Path A: pseudo-user event - LLM outputs text JSON `input_resp`. Mirrors Java
/// `buildInputRequiredPrompt(config, req, mcpTaskId, correlationId)`.
pub fn build_input_required_prompt(
    config: &McpAsyncTaskPromptConfig,
    req: &ElicitFormRequest,
    mcp_task_id: &str,
    correlation_id: &str,
) -> String {
    let message = resolve_message(req);
    let json_example = build_input_resp_json_example(req, mcp_task_id, correlation_id);
    apply_placeholders(
        config.input_required_template(),
        &[("{message}", message), ("{json_example}", json_example)],
    )
}

/// Path B: pseudo-user event - LLM tool-calls with `input_resp` in arguments.
/// Mirrors Java `buildInputRequiredPathBPrompt(config, req, mcpTaskId,
/// correlationId, toolName)`.
pub fn build_input_required_path_b_prompt(
    config: &McpAsyncTaskPromptConfig,
    req: &ElicitFormRequest,
    mcp_task_id: &str,
    correlation_id: &str,
    tool_name: &str,
) -> String {
    let message = resolve_message(req);
    let safe_tool_name = if !tool_name.trim().is_empty() {
        tool_name
    } else {
        "uiagent_action"
    };
    let args_example = build_path_b_args_example(req, mcp_task_id, correlation_id, safe_tool_name);
    apply_placeholders(
        config.input_required_path_b_template(),
        &[
            ("{message}", message),
            ("{tool_name}", safe_tool_name.to_string()),
            ("{args_example}", args_example),
        ],
    )
}

/// Mirrors Java `resolveMessage(req)` (private). The `"(无)"` fallback is dead
/// in rust (`String` is non-null) but retained for parity.
fn resolve_message(req: &ElicitFormRequest) -> String {
    if req.message.is_empty() {
        "(无)".to_string()
    } else {
        req.message.clone()
    }
}

/// Mirrors Java `resolveSchema(req)` (private) -> `McpElicitSupport.requestedSchema`.
fn resolve_schema(req: &ElicitFormRequest) -> Value {
    requested_schema(req)
}

/// Mirrors Java `buildInputRespJsonExample` (private) - the Path A JSON example.
fn build_input_resp_json_example(
    req: &ElicitFormRequest,
    mcp_task_id: &str,
    correlation_id: &str,
) -> String {
    let example_content = build_example_content_json(&resolve_schema(req));
    // Literal braces via named args ({lb}/{rb}) to avoid format! brace-escaping.
    let lb = "{";
    let rb = "}";
    format!(
        "{lb}\n  \"input_resp\": {lb}\n    \"mcp_task_id\": \"{}\",\n    \"correlation_id\": \"{}\",\n    \"content\": {content}\n  {rb}\n{rb}",
        mcp_task_id,
        correlation_id,
        lb = lb,
        rb = rb,
        content = example_content,
    )
}

/// Mirrors Java `buildPathBArgsExample` (private). `uiagent_action`/`uiagent_sop`
/// wrap the `input_resp` in a stringified `actionInfo`/`sopInfo`; anything else
/// is the direct `input_resp` object (identical to the Path A example).
fn build_path_b_args_example(
    req: &ElicitFormRequest,
    mcp_task_id: &str,
    correlation_id: &str,
    safe_tool_name: &str,
) -> String {
    match safe_tool_name {
        "uiagent_action" => nested_args_example("actionInfo", req, mcp_task_id, correlation_id),
        "uiagent_sop" => nested_args_example("sopInfo", req, mcp_task_id, correlation_id),
        _ => build_input_resp_json_example(req, mcp_task_id, correlation_id),
    }
}

/// Builds the `uiagent_action`/`uiagent_sop` args example: a `wrapper_key`
/// whose value is a stringified `input_resp` JSON (quotes escaped). Mirrors the
/// two java branches that differ only in the wrapper key.
fn nested_args_example(
    wrapper_key: &str,
    req: &ElicitFormRequest,
    mcp_task_id: &str,
    correlation_id: &str,
) -> String {
    let example_content = build_example_content_json(&resolve_schema(req));
    let escaped = example_content.replace('"', "\\\"");
    // The wrapper value is a JSON object stringified into a single string field, e.g.
    //   "actionInfo": "{\"input_resp\": {\"mcp_task_id\": \"...\", \"correlation_id\": \"...\", \"content\": ...}}"
    // Literal braces are injected via named args ({lb}/{rb}) to avoid format! brace-escaping.
    let lb = "{";
    let rb = "}";
    let inner = format!(
        "{lb}\\\"input_resp\\\": {lb}\\\"mcp_task_id\\\": \\\"{}\\\", \\\"correlation_id\\\": \\\"{}\\\", \\\"content\\\": {escaped}{rb}{rb}",
        mcp_task_id,
        correlation_id,
        lb = lb,
        rb = rb,
        escaped = escaped,
    );
    format!(
        "{lb}\n  \"{}\": \"{inner}\"\n{rb}",
        wrapper_key,
        lb = lb,
        rb = rb,
        inner = inner,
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
    use crate::foundation::tool::mcp::task::elicit::form_request;
    use serde_json::Value;

    fn config() -> McpAsyncTaskPromptConfig {
        McpAsyncTaskPromptConfig::default()
    }

    fn req(message: &str, schema: Value) -> ElicitFormRequest {
        form_request(message, schema)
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
        let snapshot = McpPendingInputSnapshot::new("t1", "c1", "{\"text\":\"x\"}");
        let p = build_delegate_resume_hint(&config(), &snapshot);
        assert!(p.contains("mcp_task_id=t1"));
        assert!(p.contains("correlation_id=c1"));
        // example_content_json is inlined into the Path A example line.
        assert!(p.contains("{\"text\":\"x\"}"));
        assert!(!p.contains("{mcp_task_id}"));
        assert!(!p.contains("{example_content_json}"));
    }

    #[test]
    fn build_input_required_prompt_path_a_example() {
        // Empty schema -> example content {"text": "<填写输入内容>"}.
        let p =
            build_input_required_prompt(&config(), &req("please fill", Value::Null), "t1", "c1");
        assert!(p.contains("请求说明: please fill"));
        assert!(p.contains("\"mcp_task_id\": \"t1\""));
        assert!(p.contains("\"correlation_id\": \"c1\""));
        assert!(p.contains("\"content\": {\"text\":\"<填写输入内容>\"}"));
        assert!(!p.contains("{json_example}"));
    }

    #[test]
    fn build_input_required_path_b_action_wraps_in_actioninfo() {
        let p = build_input_required_path_b_prompt(
            &config(),
            &req("msg", Value::Null),
            "t1",
            "c1",
            "uiagent_action",
        );
        assert!(p.contains("\"actionInfo\":"));
        assert!(p.contains("\\\"mcp_task_id\\\": \\\"t1\\\""));
        assert!(p.contains("\\\"correlation_id\\\": \\\"c1\\\""));
        assert!(p.contains("工具 \"uiagent_action\""));
        assert!(!p.contains("{args_example}"));
    }

    #[test]
    fn build_input_required_path_b_sop_wraps_in_sopinfo() {
        let p = build_input_required_path_b_prompt(
            &config(),
            &req("msg", Value::Null),
            "t1",
            "c1",
            "uiagent_sop",
        );
        assert!(p.contains("\"sopInfo\":"));
    }

    #[test]
    fn build_input_required_path_b_blank_tool_defaults_to_action() {
        let p = build_input_required_path_b_prompt(
            &config(),
            &req("msg", Value::Null),
            "t1",
            "c1",
            "   ",
        );
        // Blank tool name -> "uiagent_action" -> actionInfo wrapper.
        assert!(p.contains("\"actionInfo\":"));
        assert!(p.contains("工具 \"uiagent_action\""));
    }

    #[test]
    fn build_input_required_path_b_other_tool_uses_direct_input_resp() {
        let p = build_input_required_path_b_prompt(
            &config(),
            &req("msg", Value::Null),
            "t1",
            "c1",
            "my_tool",
        );
        assert!(p.contains("工具 \"my_tool\""));
        // No actionInfo/sopInfo wrapper for an arbitrary tool.
        assert!(!p.contains("\"actionInfo\":"));
        assert!(!p.contains("\"sopInfo\":"));
        assert!(p.contains("\"mcp_task_id\": \"t1\""));
    }

    #[test]
    fn nested_args_example_action_exact_string() {
        // Empty schema -> example content {"text": "<填写输入内容>"}; quotes
        // escaped inside the stringified actionInfo value.
        let s = nested_args_example("actionInfo", &req("m", Value::Null), "t1", "c1");
        let expected = "{\n  \"actionInfo\": \"{\\\"input_resp\\\": {\\\"mcp_task_id\\\": \\\"t1\\\", \\\"correlation_id\\\": \\\"c1\\\", \\\"content\\\": {\\\"text\\\":\\\"<填写输入内容>\\\"}}}\"\n}";
        assert_eq!(s, expected);
    }

    #[test]
    fn build_input_resp_json_example_exact_string() {
        let s = build_input_resp_json_example(&req("m", Value::Null), "t1", "c1");
        let expected = "{\n  \"input_resp\": {\n    \"mcp_task_id\": \"t1\",\n    \"correlation_id\": \"c1\",\n    \"content\": {\"text\":\"<填写输入内容>\"}\n  }\n}";
        assert_eq!(s, expected);
    }

    #[test]
    fn resolve_message_uses_request_message() {
        assert_eq!(resolve_message(&req("hello", Value::Null)), "hello");
        // Empty message -> the (无) fallback (dead in java, live here for empty).
        assert_eq!(resolve_message(&req("", Value::Null)), "(无)");
    }
}
