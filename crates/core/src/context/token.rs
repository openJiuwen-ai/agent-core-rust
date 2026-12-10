//! Token counting for the context engine.
//!
//! Rust port of agent-core-java's `com.openjiuwen.core.context.token`:
//! - `TokenCounter` (abstract base → Rust trait)
//! - `SimpleTokenCounter` (heuristic estimator, no tiktoken dependency)
//!
//! These estimate token counts from character length (≈4 chars/token, CJK
//! weighted ×8). For model-specific counts, supply an implementation of
//! `TokenCounter` that includes the provider framing and tool schemas.

use crate::models::message::BaseMessage;
use crate::tools::tool_info::ToolInfo;

/// Unified token-counting contract. Mirrors Java `TokenCounter`.
pub trait TokenCounter: Send + Sync {
    /// Count tokens in a plain text string. `model` is optional and may select
    /// model-specific tokenisation.
    fn count(&self, text: &str, model: &str) -> u32;

    /// Count tokens in a plain text string with default model.
    fn count_default(&self, text: &str) -> u32 {
        self.count(text, "")
    }

    /// Total tokens across a list of messages.
    fn count_messages(&self, messages: &[BaseMessage], model: &str) -> u32;

    /// Total tokens across a list of messages with default model.
    fn count_messages_default(&self, messages: &[BaseMessage]) -> u32 {
        self.count_messages(messages, "")
    }

    /// Total tokens across a list of tool definitions.
    fn count_tools(&self, tools: &[ToolInfo], model: &str) -> u32;

    /// Total tokens across a list of tool definitions with default model.
    fn count_tools_default(&self, tools: &[ToolInfo]) -> u32 {
        self.count_tools(tools, "")
    }
}

/// Approximate chars per token — tuned towards cl100k_base behaviour.
const CHARS_PER_TOKEN: u32 = 4;
/// Extra overhead tokens per message (role, framing, separators).
/// (Java's `SimpleTokenCounter` declares this constant but doesn't fold it
/// into the count; kept for parity/future use.)
#[allow(dead_code)]
const MESSAGE_OVERHEAD: u32 = 4;
/// Extra overhead at the end of a message list.
const REPLY_OVERHEAD: u32 = 3;

/// A simple token counter that estimates token count from character length.
///
/// Mirrors Java `SimpleTokenCounter` (which mirrors Python's `TiktokenCounter`
/// but without a tiktoken binding). CJK characters are weighted ×8; everything
/// else ×1, then divided by `CHARS_PER_TOKEN` (4).
pub struct SimpleTokenCounter {
    model: String,
}

impl Default for SimpleTokenCounter {
    fn default() -> Self {
        Self::new("gpt-4")
    }
}

impl SimpleTokenCounter {
    pub fn new(model: &str) -> Self {
        Self {
            model: model.to_string(),
        }
    }

    pub fn model(&self) -> &str {
        &self.model
    }
}

/// True if `c` is a CJK ideograph (basic plane). Mirrors Java's
/// `Character.UnicodeBlock.of(c) == CJK_UNIFIED_IDEOGRAPHS` check.
fn is_cjk(c: char) -> bool {
    let code = c as u32;
    // CJK Unified Ideographs: U+4E00 .. U+9FFF
    (0x4E00..=0x9FFF).contains(&code)
}

impl TokenCounter for SimpleTokenCounter {
    fn count(&self, text: &str, _model: &str) -> u32 {
        if text.is_empty() {
            return 0;
        }
        let mut chinese_count = 0u32;
        let mut other_count = 0u32;
        for c in text.chars() {
            if is_cjk(c) {
                chinese_count += 1;
            } else {
                other_count += 1;
            }
        }
        let weighted = chinese_count * 8 + other_count;
        std::cmp::max(weighted / CHARS_PER_TOKEN, 1)
    }

    fn count_messages(&self, messages: &[BaseMessage], model: &str) -> u32 {
        if messages.is_empty() {
            return 0;
        }
        let mut total = 0u32;
        for msg in messages {
            let mut piece = String::from("<|start|>");
            piece.push_str(&msg.role);
            piece.push('\n');
            piece.push_str(&msg.content_str());
            piece.push_str("<|end|>");
            total += self.count(&piece, model);

            // AssistantMessage tool_calls add tokens.
            if msg.role == "assistant" {
                if let Some(tool_calls) = &msg.tool_calls {
                    if !tool_calls.is_empty() {
                        let json = serde_json::to_string(tool_calls).unwrap_or_default();
                        total += self.count(&json, model);
                    }
                }
            }
        }
        total + REPLY_OVERHEAD
    }

    fn count_tools(&self, tools: &[ToolInfo], model: &str) -> u32 {
        if tools.is_empty() {
            return 0;
        }
        let mut total = 0u32;
        for (idx, tool) in tools.iter().enumerate() {
            let function_obj = serde_json::json!({
                "name": tool.name,
                "description": tool.description,
                "parameters": tool.parameters,
            });
            let json_str = serde_json::to_string(&function_obj).unwrap_or_default();
            let piece = format!(
                "<|start|>functions.{}:{}\n{}<|end|>",
                tool.name, idx, json_str
            );
            total += self.count(&piece, model);
        }
        total + REPLY_OVERHEAD
    }
}

/// ÷3 estimate counter — the production default. Measurement scope mirrors
/// the byte counter in `react_agent::runtime::budget` (full JSON serialization
/// of messages/tools); only the divisor changes (1 → 3), delegating to
/// [`crate::context::context_utils::estimate_str`] so the whole crate shares
/// one formula definition point.
pub struct EstimateTokenCounter;
impl TokenCounter for EstimateTokenCounter {
    fn count(&self, text: &str, _: &str) -> u32 {
        crate::context::context_utils::estimate_str(text)
    }
    fn count_messages(&self, messages: &[BaseMessage], model: &str) -> u32 {
        self.count(&serde_json::to_string(messages).unwrap_or_default(), model)
    }
    fn count_tools(&self, tools: &[ToolInfo], model: &str) -> u32 {
        self.count(
            &serde_json::to_string(
                &tools
                    .iter()
                    .map(ToolInfo::to_openai_tool)
                    .collect::<Vec<_>>(),
            )
            .unwrap_or_default(),
            model,
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::Value;

    fn msg(role: &str, content: &str) -> BaseMessage {
        BaseMessage {
            role: role.into(),
            content: Value::String(content.into()),
            name: None,
            tool_call_id: None,
            tool_calls: None,
            reasoning_content: None,
            metadata: None,
        }
    }

    #[test]
    fn count_empty_is_zero() {
        let c = SimpleTokenCounter::default();
        assert_eq!(c.count("", ""), 0);
        assert_eq!(c.count_messages(&[], ""), 0);
    }

    #[test]
    fn count_ascii_text() {
        let c = SimpleTokenCounter::default();
        // 8 ascii chars → weighted 8, /4 = 2
        assert_eq!(c.count("abcdefgh", ""), 2);
        // 4 ascii → weighted 4, /4 = 1
        assert_eq!(c.count("abcd", ""), 1);
    }

    #[test]
    fn count_cjk_weighted() {
        let c = SimpleTokenCounter::default();
        // 1 CJK char → weighted 8, /4 = 2
        assert_eq!(c.count("中", ""), 2);
        // 4 CJK → weighted 32, /4 = 8
        assert_eq!(c.count("中文测试", ""), 8);
    }

    #[test]
    fn count_messages_overhead() {
        let c = SimpleTokenCounter::default();
        let msgs = vec![msg("user", "hi")];
        let n = c.count_messages(&msgs, "");
        // at least reply overhead
        assert!(n >= REPLY_OVERHEAD);
    }

    #[test]
    fn count_tools_includes_reply_overhead() {
        let c = SimpleTokenCounter::default();
        let tools = vec![ToolInfo::new(
            "search",
            "search tool",
            serde_json::json!({"type": "object"}),
        )];
        let n = c.count_tools(&tools, "");
        assert!(n >= REPLY_OVERHEAD);
    }

    #[test]
    fn default_model_is_gpt4() {
        let c = SimpleTokenCounter::default();
        assert_eq!(c.model(), "gpt-4");
    }
}

// —— migrate_tests：原 src/tests/rust/tests/migrate/context_engine/token.rs 整体挪入
// （context_engine 收私有化，外部无生产消费方；迁移自 Java SimpleTokenCounterTest）——
#[cfg(test)]
mod migrate_tests {
    use super::*;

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
}
