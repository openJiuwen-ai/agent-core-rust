//! token 模块测试迁移。
//!
//! 迁移自 Java `token/SimpleTokenCounterTest.java` → Rust `SimpleTokenCounter`
//! （`openjiuwen_core::context_engine::token`）。
//!
//! ## 迁移说明 / 差异
//! - Java `count(null)` 返回 0：Rust `count(&str)` 不接受 `null`，空串 `""` 等价
//!   返回 0，据此断言。
//! - Java 构造器为无参/默认 model；Rust `SimpleTokenCounter::new(model)` /
//!   `Default`（model = `"gpt-4"`）。
//! - `countMessages`/`countTools` 的"大于纯文本计数"断言按 Rust 实现（含框架开销）
//!   保留。

use openjiuwen_core::context_engine::token::{SimpleTokenCounter, TokenCounter};
use openjiuwen_core::foundation::llm::message::BaseMessage;
use openjiuwen_core::foundation::tool::tool_info::ToolInfo;

fn msg(role: &str, content: &str) -> BaseMessage {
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

#[test]
fn count_returns_positive_for_non_empty_text() {
    let counter = SimpleTokenCounter::default();
    let tokens = counter.count("Hello, how are you today?", "");
    assert!(tokens > 0, "Token count should be positive for non-empty text");
}

#[test]
fn count_returns_zero_for_empty_text() {
    // Java `count(null)` 与 `count("")` 均返回 0；Rust 无 null，空串等价。
    let counter = SimpleTokenCounter::default();
    assert_eq!(counter.count("", ""), 0);
}

#[test]
fn count_messages_includes_framing_overhead() {
    let counter = SimpleTokenCounter::default();
    let m = msg("user", "Hello world");
    let tokens = counter.count_messages(&[m], "");
    // 应大于纯文本计数（含 framing/sana 开销）。
    assert!(tokens > counter.count("Hello world", ""));
}

#[test]
fn count_multiple_messages_is_positive() {
    let counter = SimpleTokenCounter::default();
    let m1 = msg("user", "Hello");
    let m2 = msg("assistant", "Hi there");
    let tokens = counter.count_messages(&[m1, m2], "");
    assert!(tokens > 0);
}

#[test]
fn count_tools_returns_positive_for_tools() {
    let counter = SimpleTokenCounter::default();
    let tool = ToolInfo::new("test_tool", "A test tool", serde_json::json!({"type": "object"}));
    let tokens = counter.count_tools(&[tool], "");
    assert!(tokens > 0);
}

#[test]
fn count_tools_returns_zero_for_empty_list() {
    let counter = SimpleTokenCounter::default();
    assert_eq!(counter.count_tools(&[], ""), 0);
}

#[test]
fn default_model_is_gpt4() {
    let counter = SimpleTokenCounter::default();
    assert_eq!(counter.model(), "gpt-4");
}

#[test]
fn count_messages_empty_returns_zero() {
    let counter = SimpleTokenCounter::default();
    assert_eq!(counter.count_messages(&[], ""), 0);
}