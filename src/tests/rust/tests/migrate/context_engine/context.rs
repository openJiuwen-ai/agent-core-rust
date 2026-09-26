//! context 模块测试迁移（ModelContext 部分）。
//!
//! 覆盖 `ModelContext`（`openjiuwen_core::context::ModelContext`；context_engine
//! 已收 crate 私有，统一经 `context` 门面访问）。
//!
//! 迁移自 Java：
//! - `ModelContextTest.java` / `context/SessionModelContextTest.java` 的可迁移部分
//!   → `ModelContextTest`
//!
//! 注：原同文件的 `ContextMessageBuffer` / `context_utils` 用例已随 context_engine
//! 私有化整体挪入 crate 内部（`context_message_buffer::migrate_tests` /
//! `context_utils::migrate_tests`），此处不再保留。
//!
//! ## 迁移说明 / 差异
//! - Java 用 `UserMessage`/`AssistantMessage`/`ToolMessage` 子类；Rust 统一用
//!   `BaseMessage`（role/content 字段）。
//! - `ModelContext` 在 Rust 中缓冲无 history（`ContextMessageBuffer::new`），
//!   history 相关用例（`getMessages(null,false)` 等）语义不同，跳过；仅迁移
//!   add/get/pop/set/clear messages、get_context_window、statistic、
//!   max_context_message_num、enable_reload、offload 读取。
//! - `reloaderTool`、`saveState/loadState`（Rust 为 no-op / checkpointer 路径）、
//!   KV cache 相关用例跳过。

use std::collections::HashMap;

use serde_json::Value;

use openjiuwen_core::context::{ContextEngineConfig, ModelContext};
use openjiuwen_core::models::BaseMessage;

fn user_msg(content: &str) -> BaseMessage {
    msg("user", content)
}

fn assistant_msg(content: &str) -> BaseMessage {
    msg("assistant", content)
}

fn msg(role: &str, content: &str) -> BaseMessage {
    BaseMessage {
        role: role.to_string(),
        content: Value::String(content.to_string()),
        name: None,
        tool_call_id: None,
        tool_calls: None,
        reasoning_content: None,
        metadata: None,
    }
}

fn tool_msg(tool_call_id: &str, content: &str) -> BaseMessage {
    BaseMessage {
        role: "tool".to_string(),
        content: Value::String(content.to_string()),
        name: None,
        tool_call_id: Some(tool_call_id.to_string()),
        tool_calls: None,
        reasoning_content: None,
        metadata: None,
    }
}

fn contents(msgs: &[BaseMessage]) -> Vec<String> {
    msgs.iter().map(|m| m.content_str()).collect()
}

// ============================== ModelContext ==============================

/// 配置：无默认 window/round 截断，便于测试显式控制。
fn plain_config() -> ContextEngineConfig {
    let mut c = ContextEngineConfig::new();
    c.default_window_round_num = None;
    c.default_window_message_num = None;
    c
}

#[test]
fn model_context_new_has_zero_size() {
    let ctx = ModelContext::new("test_session", 50);
    assert_eq!(ctx.session_id(), "test_session");
    assert!(ctx.get_messages().is_empty());
}

#[tokio::test]
async fn model_context_add_messages_increases_size() {
    let mut ctx = ModelContext::new("s1", 200);
    ctx.add_messages(vec![user_msg("hello"), assistant_msg("hi")]).await;
    assert_eq!(ctx.get_messages().len(), 2);
}

#[tokio::test]
async fn model_context_get_messages_returns_added() {
    let mut ctx = ModelContext::new("s1", 200);
    ctx.add_message(user_msg("q1")).await;
    ctx.add_message(assistant_msg("a1")).await;
    let msgs = ctx.get_messages();
    assert_eq!(contents(msgs), vec!["q1".to_string(), "a1".to_string()]);
}

#[tokio::test]
async fn model_context_pop_messages_removes_from_end() {
    let mut ctx = ModelContext::new("s1", 200);
    ctx.add_messages(vec![user_msg("a"), user_msg("b"), user_msg("c")]).await;
    let popped = ctx.pop_messages(2, true);
    assert_eq!(popped.len(), 2);
    assert_eq!(ctx.get_messages().len(), 1);
}

#[tokio::test]
async fn model_context_set_messages_replaces_all() {
    let mut ctx = ModelContext::new("s1", 200);
    ctx.add_message(user_msg("old")).await;
    ctx.set_messages(vec![user_msg("new1"), user_msg("new2")]);
    assert_eq!(ctx.get_messages().len(), 2);
}

#[tokio::test]
async fn model_context_clear_messages_removes_all() {
    let mut ctx = ModelContext::new("s1", 200);
    ctx.add_messages(vec![user_msg("a"), assistant_msg("b")]).await;
    ctx.clear_messages();
    assert!(ctx.get_messages().is_empty());
}

#[tokio::test]
async fn model_context_max_context_message_num_truncates() {
    let mut ctx = ModelContext::new("s1", 3);
    for i in 0..5 {
        ctx.add_message(user_msg(&format!("msg {}", i))).await;
    }
    assert_eq!(ctx.get_messages().len(), 3);
    // 最旧的被丢弃。
    assert_eq!(ctx.get_messages()[0].content_str(), "msg 2");
}

#[tokio::test]
async fn model_context_get_context_window_respects_window_size() {
    let mut ctx = ModelContext::with_config("s1", plain_config(), None);
    for i in 0..3 {
        ctx.add_message(user_msg(&format!("u{}", i))).await;
        ctx.add_message(assistant_msg(&format!("a{}", i))).await;
    }
    let mut kwargs = HashMap::new();
    let window = ctx
        .get_context_window(vec![], vec![], Some(4), None, &mut kwargs)
        .await;
    assert!(window.system_messages.is_empty());
    assert_eq!(window.context_messages.len(), 4);
    // window_size=4 取最后 4 条：u1,a1,u2,a2 → [0]=u1、[3]=a2。
    assert_eq!(window.context_messages[0].content_str(), "u1");
    assert_eq!(window.context_messages[3].content_str(), "a2");
}

#[tokio::test]
async fn model_context_get_context_window_strips_leading_tool_messages() {
    let mut ctx = ModelContext::with_config("s1", plain_config(), None);
    ctx.add_messages(vec![
        tool_msg("call_1", "tool_result"),
        user_msg("question"),
        assistant_msg("answer"),
    ])
    .await;
    let mut kwargs = HashMap::new();
    let window = ctx
        .get_context_window(vec![], vec![], None, None, &mut kwargs)
        .await;
    // 首条不应为 tool。
    assert!(!window.context_messages.is_empty());
    assert_ne!(window.context_messages[0].role, "tool");
}

#[tokio::test]
async fn model_context_get_context_window_slices_by_dialogue_round() {
    let mut ctx = ModelContext::with_config("s1", plain_config(), None);
    for i in 0..3 {
        ctx.add_message(user_msg(&format!("u{}", i))).await;
        ctx.add_message(assistant_msg(&format!("a{}", i))).await;
    }
    let mut kwargs = HashMap::new();
    let window = ctx
        .get_context_window(vec![], vec![], None, Some(1), &mut kwargs)
        .await;
    assert_eq!(window.context_messages.len(), 2);
    assert_eq!(window.context_messages[0].content_str(), "u2");
}

#[tokio::test]
async fn model_context_get_context_window_adds_reloader_prompt_when_enabled() {
    let mut cfg = plain_config();
    cfg.enable_reload = true;
    let mut ctx = ModelContext::with_config("s1", cfg, None);
    ctx.add_message(user_msg("hi")).await;
    let mut kwargs = HashMap::new();
    let window = ctx
        .get_context_window(vec![], vec![], None, None, &mut kwargs)
        .await;
    assert_eq!(window.system_messages.len(), 1);
    assert!(window.system_messages[0].content_str().contains("offloaded content"));
}

#[tokio::test]
async fn model_context_get_context_window_attaches_stats() {
    let mut ctx = ModelContext::with_config("s1", plain_config(), None);
    ctx.add_messages(vec![
        user_msg("u"),
        assistant_msg("a"),
        tool_msg("tc-1", "r"),
    ])
    .await;
    let mut kwargs = HashMap::new();
    let window = ctx
        .get_context_window(vec![], vec![], None, None, &mut kwargs)
        .await;
    let stat = &window.statistic;
    assert_eq!(stat.total_messages, 3);
    assert_eq!(stat.user_messages, 1);
    assert_eq!(stat.assistant_messages, 1);
    assert_eq!(stat.tool_messages, 1);
}

#[test]
fn model_context_offload_buffer_returns_none_for_unknown_handle() {
    let ctx = ModelContext::new("s1", 200);
    assert!(ctx.get_offloaded_messages("nope").is_none());
}

#[test]
fn model_context_default_context_id_and_set() {
    let mut ctx = ModelContext::new("s1", 200);
    assert_eq!(ctx.context_id(), "default_context_id");
    ctx.set_context_id("my_ctx");
    assert_eq!(ctx.context_id(), "my_ctx");
}
