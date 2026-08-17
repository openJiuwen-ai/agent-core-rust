//! schema 模块测试迁移。
//!
//! 迁移自 Java：
//! - `schema/ContextCompressionStateTest.java` → `ContextCompressionMetric` /
//!   `ContextCompressionSaved` / `ContextCompressionState`（`openjiuwen_core::context_engine::schema`）
//! - `ContextStatsTest.java` → `ContextStats`
//! - `ContextWindowTest.java` → `ContextWindow`
//! - `schema/OffloadMessagesTest.java` → `create_offload_message` / `is_offload_message`
//!   （`openjiuwen_core::context_engine::processor::base`）
//!
//! ## 迁移说明 / 差异
//! - Java POJO 用 builder 构造；Rust 用结构体字面量 / `Default`。
//! - `ContextCompressionState` 的 `type` 关键字字段在 Rust 重命名为 `type_`，
//!   JSON 序列化仍为 `type`（蛇形别名）。
//! - `OffloadMessagesTest` 中 Java 的 `OffloadUserMessage`/`OffloadMixin` 子类体系
//!   在 Rust 统一为带 `offload_handle`/`offload_type` metadata 的 `BaseMessage`
//!   （见 `processor::base::create_offload_message`），`is_offload_message` 取代
//!   `instanceof OffloadMixin`。

use openjiuwen_core::context_engine::processor::base::{create_offload_message, is_offload_message};
use openjiuwen_core::context_engine::schema::{
    CONTEXT_COMPRESSION_STATE_TYPE, ContextCompressionMetric, ContextCompressionSaved,
    ContextCompressionState, ContextStats, ContextWindow,
};
use openjiuwen_core::foundation::llm::message::BaseMessage;
use std::collections::HashMap;

fn ctx_msg(role: &str, content: &str) -> BaseMessage {
    BaseMessage {
        role: role.to_string(),
        content: serde_json::Value::String(content.to_string()),
        name: None,
        tool_call_id: None,
        tool_calls: None,
        reasoning_content: None,
        metadata: None,
    }
}

// ============================== ContextCompressionState ==============================

#[test]
fn compression_metric_defaults() {
    let metric = ContextCompressionMetric::default();
    assert!(metric.time.is_none());
    assert_eq!(metric.messages, 0);
    assert_eq!(metric.tokens, 0);
    assert!(metric.context_percent.is_none());
}

#[test]
fn compression_saved_defaults() {
    let saved = ContextCompressionSaved::default();
    assert_eq!(saved.messages, 0);
    assert_eq!(saved.tokens, 0);
    assert_eq!(saved.percent, 0.0);
}

#[test]
fn compression_state_defaults() {
    let state = ContextCompressionState::default();
    assert_eq!(state.type_, CONTEXT_COMPRESSION_STATE_TYPE);
    assert_eq!(state.processor, "");
    assert_eq!(state.model, "");
    assert_eq!(state.statistic, ContextStats::default());
    assert_eq!(state.summary, "");
    assert!(state.after.is_none());
    assert!(state.saved.is_none());
    assert!(state.duration_ms.is_none());
    assert!(state.context_max.is_none());
    assert!(state.error.is_none());
}

#[test]
fn compression_state_json_properties_align_with_python_schema() {
    let state = ContextCompressionState {
        operation_id: Some("op-1".to_string()),
        status: Some("completed".to_string()),
        phase: Some("active_compress".to_string()),
        processor: "RoundLevelCompressor".to_string(),
        model: "demo-model".to_string(),
        before: Some(ContextCompressionMetric {
            time: Some("2026-05-08T12:00:00.000+08:00".to_string()),
            messages: 10,
            tokens: 2000,
            context_percent: Some(10),
        }),
        after: Some(ContextCompressionMetric {
            time: None,
            messages: 4,
            tokens: 500,
            context_percent: Some(2),
        }),
        statistic: ContextStats {
            total_messages: 4,
            total_tokens: 500,
            ..ContextStats::default()
        },
        saved: Some(ContextCompressionSaved {
            messages: 6,
            tokens: 1500,
            percent: 75.0,
        }),
        duration_ms: Some(1234),
        context_max: Some(20000),
        summary: "compressed".to_string(),
        error: Some("none".to_string()),
        ..ContextCompressionState::default()
    };

    let json = serde_json::to_string(&state).unwrap();
    assert!(json.contains("\"operation_id\":\"op-1\""));
    assert!(json.contains("\"duration_ms\":1234"));
    assert!(json.contains("\"context_max\":20000"));
    assert!(json.contains("\"context_percent\":10"));
    assert_eq!(state.status.as_deref(), Some("completed"));
    assert_eq!(state.phase.as_deref(), Some("active_compress"));
    assert_eq!(state.saved.as_ref().unwrap().percent, 75.0);
}

// ============================== ContextStats ==============================

#[test]
fn context_stats_defaults() {
    let stats = ContextStats::default();
    assert_eq!(stats.total_messages, 0);
    assert_eq!(stats.total_tokens, 0);
    assert_eq!(stats.total_dialogues, 0);
    assert_eq!(stats.system_messages, 0);
    assert_eq!(stats.user_messages, 0);
    assert_eq!(stats.assistant_messages, 0);
    assert_eq!(stats.tool_messages, 0);
    assert_eq!(stats.tools, 0);
}

#[test]
fn context_stats_builder_sets_fields() {
    let stats = ContextStats {
        total_messages: 10,
        total_tokens: 500,
        user_messages: 3,
        assistant_messages: 3,
        system_messages: 1,
        tool_messages: 3,
        ..ContextStats::default()
    };
    assert_eq!(stats.total_messages, 10);
    assert_eq!(stats.total_tokens, 500);
    assert_eq!(stats.user_messages, 3);
}

// ============================== ContextWindow ==============================

#[test]
fn context_window_defaults() {
    let window = ContextWindow::default();
    assert!(window.system_messages.is_empty());
    assert!(window.context_messages.is_empty());
    assert!(window.tools.is_empty());
}

#[test]
fn context_window_get_messages_combines_system_and_context() {
    let window = ContextWindow {
        system_messages: vec![ctx_msg("system", "You are helpful")],
        context_messages: vec![ctx_msg("user", "Hello"), ctx_msg("assistant", "Hi there")],
        tools: vec![],
        statistic: ContextStats::default(),
    };
    let messages = window.get_messages();
    assert_eq!(messages.len(), 3);
    assert_eq!(messages[0].role, "system");
    assert_eq!(messages[1].role, "user");
    assert_eq!(messages[2].role, "assistant");
}

#[test]
fn context_window_get_tool_list_returns_tools() {
    let tool = openjiuwen_core::foundation::tool::tool_info::ToolInfo::new(
        "t",
        "d",
        serde_json::json!({"type": "object"}),
    );
    let window = ContextWindow {
        tools: vec![tool],
        ..ContextWindow::default()
    };
    assert_eq!(window.get_tool_list().len(), 1);
}

// ============================== OffloadMessages ==============================

#[test]
fn create_offload_message_marks_user_offload_metadata() {
    let extra = HashMap::new();
    let msg = create_offload_message("user", "test content", "handle1", "in_memory", &extra);
    assert_eq!(msg.role, "user");
    assert_eq!(msg.content_str(), "test content");
    assert!(is_offload_message(&msg));
    let meta = msg.metadata.as_ref().unwrap().as_object().unwrap();
    assert_eq!(meta.get("offload_handle").and_then(|v| v.as_str()), Some("handle1"));
    assert_eq!(meta.get("offload_type").and_then(|v| v.as_str()), Some("in_memory"));
}

#[test]
fn create_offload_message_preserves_role_for_unknown() {
    let extra = HashMap::new();
    let msg = create_offload_message("tool", "tool result", "handle4", "in_memory", &extra);
    assert_eq!(msg.role, "tool");
    assert!(is_offload_message(&msg));
}

#[test]
fn create_offload_message_carries_metadata_map() {
    let extra = HashMap::new();
    let msg = create_offload_message("assistant", "summarized", "handle2", "in_memory", &extra);
    assert!(msg.metadata.is_some());
    assert_eq!(msg.role, "assistant");
}