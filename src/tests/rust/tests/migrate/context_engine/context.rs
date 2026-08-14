//! context 模块测试迁移。
//!
//! 覆盖三个被测 Rust 模块：
//! - `ContextMessageBuffer`（`openjiuwen_core::context_engine::context_message_buffer`）
//! - `ModelContext`（`openjiuwen_core::context_engine::context`）
//! - `context_utils`（`openjiuwen_core::context_engine::context_utils`）
//!
//! 迁移自 Java：
//! - `context/ContextMessageBufferTest.java` → `ContextMessageBufferTest`
//! - `context/ContextUtilsTest.java` → `ContextUtilsTest`
//! - `ModelContextTest.java` / `context/SessionModelContextTest.java` 的可迁移部分
//!   → `ModelContextTest`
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
//! - `ContextUtils.formatReloadedMessages` 无 Rust 对应，跳过。

use std::collections::HashMap;

use serde_json::Value;

use openjiuwen_core::context_engine::context::ModelContext;
use openjiuwen_core::context_engine::context_engine_config::ContextEngineConfig;
use openjiuwen_core::context_engine::context_message_buffer::ContextMessageBuffer;
use openjiuwen_core::foundation::llm::message::BaseMessage;
use openjiuwen_core::foundation::llm::tool_call::ToolCall;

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

fn assistant_with_tool_call(id: &str, name: &str) -> BaseMessage {
    BaseMessage {
        role: "assistant".to_string(),
        content: Value::String(String::new()),
        name: None,
        tool_call_id: None,
        tool_calls: Some(vec![ToolCall::new(id, name, "{}")]),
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

// ============================== ContextMessageBuffer ==============================

#[test]
fn buffer_new_with_messages_reports_correct_size() {
    let buffer = ContextMessageBuffer::from_history(
        vec![user_msg("hello"), assistant_msg("hi")],
        None,
    );
    assert_eq!(buffer.size(), 2);
}

#[test]
fn buffer_add_back_appends() {
    let mut buffer = ContextMessageBuffer::new();
    buffer.add_back(&[user_msg("hello")]);
    assert_eq!(buffer.size(), 1);
    buffer.add_back(&[assistant_msg("hi")]);
    assert_eq!(buffer.size(), 2);
}

#[test]
fn buffer_get_back_returns_all_when_size_none() {
    let buffer = ContextMessageBuffer::from_history(
        vec![user_msg("a"), user_msg("b"), user_msg("c")],
        None,
    );
    assert_eq!(buffer.get_back(None, true).len(), 3);
}

#[test]
fn buffer_get_back_returns_last_n_with_history() {
    let buffer = ContextMessageBuffer::from_history(
        vec![user_msg("a"), user_msg("b"), user_msg("c")],
        None,
    );
    let result = buffer.get_back(Some(2), true);
    assert_eq!(contents(&result), vec!["b".to_string(), "c".to_string()]);
}

#[test]
fn buffer_pop_back_removes_last_n_with_history() {
    let mut buffer = ContextMessageBuffer::from_history(
        vec![user_msg("a"), user_msg("b"), user_msg("c")],
        None,
    );
    let popped = buffer.pop_back(Some(2), true);
    assert_eq!(popped.len(), 2);
    assert_eq!(buffer.size(), 1);
    assert_eq!(contents(&buffer.get_back_all()), vec!["a"]);
}

#[test]
fn buffer_set_messages_replaces_non_history() {
    let mut buffer = ContextMessageBuffer::new();
    buffer.add_back(&[user_msg("old")]);
    buffer.set_messages(vec![user_msg("new1"), user_msg("new2")], true);
    assert_eq!(buffer.size(), 2);
    assert_eq!(
        contents(&buffer.get_back_all()),
        vec!["new1".to_string(), "new2".to_string()]
    );
}

#[test]
fn buffer_respects_max_buffer_size_by_resizing() {
    let mut buffer = ContextMessageBuffer::from_history(Vec::new(), Some(3));
    buffer.add_back(&[user_msg("a"), user_msg("b"), user_msg("c")]);
    assert_eq!(buffer.size(), 3);
    buffer.add_back(&[user_msg("d")]);
    // 触发 if_need_resize，仍保持 3。
    assert_eq!(buffer.size(), 3);
}

#[test]
fn buffer_rebuild_replaces_all() {
    let mut buffer = ContextMessageBuffer::from_history(
        vec![user_msg("a"), user_msg("b")],
        None,
    );
    buffer.rebuild(vec![user_msg("x"), user_msg("y"), user_msg("z")]);
    assert_eq!(buffer.size(), 3);
}

// ============================== ContextUtils ==============================

#[test]
fn find_last_ai_message_without_tool_call_finds_correct_index() {
    let msgs = vec![
        user_msg("hi"),
        assistant_msg("hello"),
        user_msg("question"),
        assistant_msg("answer"),
    ];
    let result =
        openjiuwen_core::context_engine::context_utils::find_last_ai_message_without_tool_call(&msgs);
    assert_eq!(result, Some(3));
}

#[test]
fn find_last_ai_message_without_tool_call_empty_when_all_have_tool_calls() {
    let msgs = vec![user_msg("hi"), assistant_with_tool_call("1", "test")];
    let result =
        openjiuwen_core::context_engine::context_utils::find_last_ai_message_without_tool_call(&msgs);
    assert!(result.is_none());
}

#[test]
fn replace_messages_replaces_range() {
    let msgs = vec![user_msg("a"), user_msg("b"), user_msg("c"), user_msg("d")];
    let replacements = vec![user_msg("X")];
    let result = openjiuwen_core::context_engine::context_utils::replace_messages(&msgs, &replacements, 1, 2);
    assert_eq!(
        contents(&result),
        vec!["a".to_string(), "X".to_string(), "d".to_string()]
    );
}

#[test]
fn find_all_dialogue_round_identifies_two_rounds() {
    let msgs = vec![
        user_msg("q1"),
        assistant_msg("a1"),
        user_msg("q2"),
        assistant_msg("a2"),
    ];
    let rounds = openjiuwen_core::context_engine::context_utils::find_all_dialogue_round(&msgs);
    assert_eq!(rounds.len(), 2);
}

#[test]
fn find_all_dialogue_round_merges_contiguous_user_blocks() {
    let msgs = vec![
        user_msg("q1"),
        user_msg("q1-1"),
        assistant_msg("a1"),
        user_msg("q2"),
        user_msg("q2-1"),
    ];
    let rounds = openjiuwen_core::context_engine::context_utils::find_all_dialogue_round(&msgs);
    // 反向遍历：最后一轮在前，助手指标为 -1 表示不完整轮。
    assert_eq!(rounds.len(), 2);
    assert_eq!(rounds[0], [3, -1]);
    assert_eq!(rounds[1], [0, 2]);
}

#[test]
fn find_last_n_dialogue_round_returns_correct_start_index() {
    let msgs = vec![
        user_msg("q1"),
        assistant_msg("a1"),
        user_msg("q2"),
        assistant_msg("a2"),
        user_msg("q3"),
        assistant_msg("a3"),
    ];
    let idx = openjiuwen_core::context_engine::context_utils::find_last_n_dialogue_round(&msgs, 2);
    assert_eq!(idx, 2);
}

#[test]
fn resolve_tool_call_and_name_from_message() {
    let msgs = vec![
        assistant_with_tool_call("tc-1", "grep"),
        tool_msg("tc-1", "result"),
    ];
    let resolved =
        openjiuwen_core::context_engine::context_utils::resolve_tool_call_from_message(1, &msgs);
    assert!(resolved.is_some());
    assert_eq!(resolved.unwrap().name, "grep");
    let name = openjiuwen_core::context_engine::context_utils::resolve_tool_name_from_message(1, &msgs);
    assert_eq!(name.as_deref(), Some("grep"));
}

#[test]
fn resolve_context_max_prefers_explicit_fallback_then_mapping() {
    use openjiuwen_core::context_engine::context_utils::{DEFAULT_CONTEXT_MAX_TOKENS, resolve_context_max};
    let mut map = HashMap::new();
    map.insert("mapped-model".to_string(), 456);
    // 显式 fallback 优先。
    assert_eq!(
        resolve_context_max(Some("mapped-model"), Some(123), Some(&map)),
        123
    );
    // fallback 为 None → 用映射。
    assert_eq!(resolve_context_max(Some("mapped-model"), None, Some(&map)), 456);
    // 内置模型表。
    assert!(resolve_context_max(Some("gpt-4o"), None, None) > 0);
    // 默认值。
    assert_eq!(resolve_context_max(None, None, None), DEFAULT_CONTEXT_MAX_TOKENS);
}

#[test]
fn is_compression_processor_detects_compressor_types() {
    use openjiuwen_core::context_engine::context_utils::is_compression_processor;
    assert!(is_compression_processor(
        "RoundLevelCompressor",
        "com.openjiuwen.core.context.processor.compressor"
    ));
    assert!(is_compression_processor("MicroCompactProcessor", ""));
    assert!(!is_compression_processor(
        "MessageOffloader",
        "com.openjiuwen.core.context.processor.offloader"
    ));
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