//! Migrated from Java `agent-core-contract/.../schema/LlmSchemaContractTest.java`.
//!
//! Rust differences:
//! - `ToolCall`, `ToolMessage`, `AssistantMessage` have public fields rather than
//!   Lombok builders; construct with struct literals / `ToolCall::new`.
//! - `AssistantMessageChunk::add` mutates in place instead of returning a new
//!   chunk; `reasoning_content` is concatenated while `parser_content` and
//!   `finish_reason` are taken from the right chunk only when present.
//! - `UsageMetadata` is not re-exported through `models`, so the chunk's
//!   `usage_metadata` is populated/checked through JSON deserialization.

use openjiuwen_core::models::{
    AssistantMessage, AssistantMessageChunk, ToolCall, ToolMessage, UserMessage,
};
use serde_json::json;

fn tool_call(id: Option<&str>, name: &str, arguments: &str, index: Option<u32>) -> ToolCall {
    ToolCall {
        id: id.map(str::to_string),
        type_: "function".to_string(),
        name: name.to_string(),
        arguments: arguments.to_string(),
        index,
    }
}

#[test]
fn tool_call_defaults_construction_and_json_round_trip() {
    let empty: ToolCall = serde_json::from_value(json!({})).unwrap();
    assert_eq!(empty.type_, "function");
    assert!(empty.id.is_none());

    let constructed = tool_call(Some("call_1"), "search", "{\"q\":\"a\"}", Some(0));
    assert_eq!(constructed.type_, "function");

    let built = tool_call(Some("call_2"), "weather", "{\"city\":\"sh\"}", Some(1));
    assert_eq!(built.id.as_deref(), Some("call_2"));
    assert_eq!(built.name, "weather");
    assert_eq!(built.arguments, "{\"city\":\"sh\"}");
    assert_eq!(built.index, Some(1));

    let value = serde_json::to_value(&built).unwrap();
    assert_eq!(value["id"], "call_2");
    assert_eq!(value["name"], "weather");
    assert_eq!(value["index"], 1);
    assert_eq!(value["type"], "function");

    let parsed: ToolCall = serde_json::from_value(value).unwrap();
    assert_eq!(parsed, built);
}

#[test]
fn tool_message_and_assistant_message_use_expected_json_fields() {
    let tool = ToolMessage {
        role: "tool".to_string(),
        content: json!("result"),
        tool_call_id: "call_1".to_string(),
        name: Some("search".to_string()),
        metadata: None,
    };
    assert_eq!(tool.role, "tool");
    assert_eq!(tool.tool_call_id, "call_1");
    let tool_node = serde_json::to_value(&tool).unwrap();
    assert_eq!(tool_node["tool_call_id"], "call_1");
    assert_eq!(tool_node["role"], "tool");

    let assistant = AssistantMessage {
        role: "assistant".to_string(),
        content: json!("calling tool"),
        tool_calls: Some(vec![tool_call(Some("call_1"), "search", "{}", None)]),
        usage_metadata: None,
        finish_reason: Some("tool_calls".to_string()),
        reasoning_content: None,
        prompt_token_ids: None,
        completion_token_ids: None,
        logprobs: None,
        name: None,
        metadata: None,
        parser_content: None,
    };
    assert_eq!(assistant.role, "assistant");
    let assistant_node = serde_json::to_value(&assistant).unwrap();
    assert_eq!(assistant_node["tool_calls"].as_array().unwrap().len(), 1);
    assert_eq!(assistant_node["tool_calls"][0]["name"], "search");
    assert_eq!(assistant_node["finish_reason"], "tool_calls");

    let user = UserMessage {
        name: Some("alice".to_string()),
        ..UserMessage::new("hello")
    };
    assert_eq!(user.role, "user");
    assert_eq!(user.name.as_deref(), Some("alice"));
}

#[test]
fn chunk_merge_concatenates_content_and_reasoning_and_keeps_metadata_precedence() {
    let left = AssistantMessageChunk {
        content: Some("he".to_string()),
        finish_reason: Some("stop".to_string()),
        reasoning_content: Some("left-reasoning".to_string()),
        parser_content: Some(json!("left-parser")),
        ..AssistantMessageChunk::empty()
    };
    let right: AssistantMessageChunk = serde_json::from_value(json!({
        "content": "llo",
        "reasoning_content": "right-reasoning",
        "usage_metadata": {"total_tokens": 7}
    }))
    .unwrap();

    let mut merged = left.clone();
    merged.add(&right);
    assert_eq!(merged.content.as_deref(), Some("hello"));
    // Rust keeps the left finish_reason when the right chunk does not set one.
    assert_eq!(merged.finish_reason.as_deref(), Some("stop"));
    // Reasoning content is concatenated across chunks.
    assert_eq!(
        merged.reasoning_content.as_deref(),
        Some("left-reasoningright-reasoning")
    );
    // parser_content from the left survives when the right does not set it.
    assert_eq!(merged.parser_content, Some(json!("left-parser")));
    assert_eq!(
        merged.usage_metadata.as_ref().map(|u| u.total_tokens),
        Some(7)
    );

    let override_chunk = AssistantMessageChunk {
        finish_reason: Some("length".to_string()),
        ..AssistantMessageChunk::empty()
    };
    let mut overridden = left;
    overridden.add(&override_chunk);
    assert_eq!(overridden.finish_reason.as_deref(), Some("length"));
}

#[test]
fn chunk_merge_appends_tool_call_fragments_by_index() {
    let left = AssistantMessageChunk {
        content: Some(String::new()),
        tool_calls: Some(vec![tool_call(
            Some("call_1"),
            "search",
            "{\"q\":",
            Some(0),
        )]),
        ..AssistantMessageChunk::empty()
    };
    let right = AssistantMessageChunk {
        content: Some(String::new()),
        tool_calls: Some(vec![tool_call(None, "", "\"java\"}", Some(0))]),
        ..AssistantMessageChunk::empty()
    };

    let mut merged = left;
    merged.add(&right);
    let calls = merged.tool_calls.expect("tool calls present");
    assert_eq!(calls.len(), 1);
    assert_eq!(calls[0].id.as_deref(), Some("call_1"));
    assert_eq!(calls[0].name, "search");
    assert_eq!(calls[0].arguments, "{\"q\":\"java\"}");
    assert_eq!(calls[0].index, Some(0));
}

#[test]
fn chunk_merge_keeps_distinct_tool_calls_and_merges_by_index() {
    let left = AssistantMessageChunk {
        tool_calls: Some(vec![
            tool_call(Some("call_1"), "search", "{\"a\":", Some(0)),
            tool_call(Some("call_2"), "weather", "{}", Some(1)),
        ]),
        ..AssistantMessageChunk::empty()
    };
    let right = AssistantMessageChunk {
        tool_calls: Some(vec![
            tool_call(None, "", "1}", Some(0)),
            tool_call(Some("call_3"), "navi", "{}", Some(2)),
        ]),
        ..AssistantMessageChunk::empty()
    };

    let mut merged = left;
    merged.add(&right);
    let calls = merged.tool_calls.expect("tool calls present");
    assert_eq!(calls.len(), 3);
    assert_eq!(calls[0].arguments, "{\"a\":1}");
    assert_eq!(calls[1].id.as_deref(), Some("call_2"));
    assert_eq!(calls[2].id.as_deref(), Some("call_3"));
}

#[test]
fn chunk_merge_falls_back_for_pure_arguments_fragment() {
    let left = AssistantMessageChunk {
        tool_calls: Some(vec![tool_call(
            Some("call_1"),
            "search",
            "{\"a\":",
            Some(0),
        )]),
        ..AssistantMessageChunk::empty()
    };
    let right = AssistantMessageChunk {
        tool_calls: Some(vec![tool_call(None, "", "1}", None)]),
        ..AssistantMessageChunk::empty()
    };

    let mut merged = left;
    merged.add(&right);
    let calls = merged.tool_calls.expect("tool calls present");
    assert_eq!(calls.len(), 1);
    assert_eq!(calls[0].id.as_deref(), Some("call_1"));
    assert_eq!(calls[0].arguments, "{\"a\":1}");
}
