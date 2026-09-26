//! schema 模块测试迁移（ContextStats / ContextWindow 部分）。
//!
//! 覆盖 `ContextStats` / `ContextWindow`（`openjiuwen_core::context::{ContextStats,
//! ContextWindow}`；context_engine 已收 crate 私有，统一经 `context` 门面访问）。
//!
//! 迁移自 Java：
//! - `ContextStatsTest.java` → `ContextStats`
//! - `ContextWindowTest.java` → `ContextWindow`
//!
//! 注：原同文件的 `ContextCompressionState` 4 用例与 `OffloadMessages` 3 用例已随
//! context_engine 私有化挪入 crate 内部（`schema::migrate_tests` /
//! `processor::base::migrate_tests`），此处不再保留。
//!
//! ## 迁移说明 / 差异
//! - Java POJO 用 builder 构造；Rust 用结构体字面量 / `Default`。

use openjiuwen_core::context::{ContextStats, ContextWindow};
use openjiuwen_core::models::BaseMessage;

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
    let tool = openjiuwen_core::tools::ToolInfo::new(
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
