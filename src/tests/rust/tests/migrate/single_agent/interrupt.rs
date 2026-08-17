//! 迁移自 Java `singleagent/ReActAgentInterruptRegressionTest.java` 中关于
//! `interrupt` 数据类（`InterruptRequest`/`ToolCallInterruptRequest`/
//! `ToolInterruptError`）的构造逻辑；完整的 ReAct 中断循环为集成测试，跳过。

use serde_json::json;

use openjiuwen_core::common::exception::{BaseError, StatusCode};
use openjiuwen_core::foundation::llm::tool_call::ToolCall;
use openjiuwen_core::single_agent::interrupt::{
    InterruptRequest, ToolCallInterruptRequest, ToolInterruptEntry, ToolInterruptError,
    ToolInterruptionState,
};

fn tc(id: &str, name: &str) -> ToolCall {
    ToolCall::new(id, name, "{}")
}

#[test]
fn interrupt_request_defaults_empty_maps() {
    let req = InterruptRequest::new();
    assert!(req.context.is_empty());
    assert!(req.payload_schema.is_empty());
    assert!(req.interrupt_id.is_none());
    assert!(req.auto_confirm_key.is_none());
}

#[test]
fn from_tool_call_enriches_with_request_and_call() {
    // Java `AskUserInterruptRail.resolveInterrupt`：构造带 interruptId/message/context
    // 的 InterruptRequest，再经 fromToolCall 附上工具信息。
    let request = InterruptRequest {
        interrupt_id: Some("ask-user-call".to_string()),
        message: Some("Please provide your name".to_string()),
        context: serde_json::Map::from_iter([("tool_call_id".to_string(), json!("ask-user-call"))]),
        payload_schema: serde_json::Map::new(),
        auto_confirm_key: None,
    };
    let tool = tc("ask-user-call", "ask_user");
    let enriched = ToolCallInterruptRequest::from_tool_call(Some(&request), Some(&tool));
    assert_eq!(enriched.base.interrupt_id.as_deref(), Some("ask-user-call"));
    assert_eq!(enriched.base.message.as_deref(), Some("Please provide your name"));
    assert_eq!(enriched.base.context.get("tool_call_id"), Some(&json!("ask-user-call")));
    assert_eq!(enriched.tool_call_id.as_deref(), Some("ask-user-call"));
    assert_eq!(enriched.tool_name.as_deref(), Some("ask_user"));
}

#[test]
fn from_tool_call_handles_none_inputs() {
    let enriched = ToolCallInterruptRequest::from_tool_call(None, None);
    assert!(enriched.tool_call_id.is_none());
    assert!(enriched.base.interrupt_id.is_none());
}

#[test]
fn tool_interrupt_error_message_falls_back_when_no_request() {
    let err = ToolInterruptError::new(None, None);
    assert_eq!(err.to_string(), "Tool execution interrupted");
    assert!(err.request().is_none());
}

#[test]
fn tool_interrupt_error_uses_request_message() {
    let req = InterruptRequest::with_message("Please provide your name");
    let err = ToolInterruptError::new(Some(req.clone()), Some(tc("c1", "ask_user")));
    assert_eq!(err.to_string(), "Please provide your name");
    assert_eq!(err.request().unwrap().message.as_deref(), Some("Please provide your name"));
    assert_eq!(err.tool_call().unwrap().name, "ask_user");
}

#[test]
fn tool_interrupt_error_bridges_to_base_error() {
    let err = ToolInterruptError::new(None, None);
    let base: BaseError = (&err).into();
    assert_eq!(base.status(), StatusCode::AgentToolExecutionError);
    assert_eq!(base.message(), "Tool execution interrupted");
}

#[test]
fn interruption_keys_stable() {
    assert_eq!(ToolInterruptionState::INTERRUPTION_KEY, "__react_agent_interruption__");
    assert_eq!(ToolInterruptionState::RESUME_USER_INPUT_KEY, "_resume_user_input");
}

#[test]
fn tool_interrupt_entry_serde_roundtrip() {
    let entry = ToolInterruptEntry::new(
        Some(tc("c1", "ask_user")),
        Some(InterruptRequest::with_message("m")),
    );
    let s = serde_json::to_string(&entry).unwrap();
    let back: ToolInterruptEntry = serde_json::from_str(&s).unwrap();
    assert_eq!(entry, back);
}

#[test]
fn tool_call_interrupt_request_flattens_base_fields() {
    // Java 子类把基类字段内联序列化（不嵌套 "base" 对象）。
    let enriched = ToolCallInterruptRequest::from_tool_call(
        Some(&InterruptRequest { interrupt_id: Some("i1".into()), ..Default::default() }),
        Some(&tc("c1", "search")),
    );
    let s = serde_json::to_string(&enriched).unwrap();
    assert!(s.contains("\"interrupt_id\""), "base field flattened: {s}");
    assert!(s.contains("\"tool_call_id\""));
    assert!(!s.contains("\"base\""), "no nested base object: {s}");
}