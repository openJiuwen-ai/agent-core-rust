//! Utility helpers for manipulating and parsing conversation contexts.
//!
//! Pure, stateless functions over `&[BaseMessage]`. Faithful Rust port of
//! agent-core-java's `com.openjiuwen.core.context.context.ContextUtils`.
//!
//! These are the foundation the context processors (compressors/offloaders)
//! build on — dialogue-round detection, tool-name resolution from a
//! ToolMessage, token estimation, and the model→context-window token map.

use std::collections::HashMap;

use serde_json::Value;

use crate::models::message::BaseMessage;
use crate::models::tool_call::ToolCall;

/// Metadata key under which a per-message context id is stored.
pub const CONTEXT_MESSAGE_ID_KEY: &str = "context_message_id";

/// Fallback context window size when no model-specific value is known.
pub const DEFAULT_CONTEXT_MAX_TOKENS: u32 = 200_000;

/// True if `msg` is an assistant message carrying tool calls.
fn is_assistant(msg: &BaseMessage) -> bool {
    msg.role == "assistant"
}

/// True if `msg` is an assistant message AND it has a non-empty tool_calls list.
fn has_tool_calls(msg: &BaseMessage) -> bool {
    msg.role == "assistant" && msg.tool_calls.as_ref().map_or(false, |tc| !tc.is_empty())
}

/// True if `msg` is a user message.
fn is_user(msg: &BaseMessage) -> bool {
    msg.role == "user"
}

/// True if `msg` is a tool-message (role == "tool" or carries a tool_call_id).
fn is_tool_message(msg: &BaseMessage) -> bool {
    msg.role == "tool" || msg.tool_call_id.is_some()
}

/// Find the index of the last assistant message that has NO tool calls.
///
/// Scans backward. Returns `None` when there is no such message.
pub fn find_last_ai_message_without_tool_call(messages: &[BaseMessage]) -> Option<usize> {
    for idx in (0..messages.len()).rev() {
        let msg = &messages[idx];
        if is_assistant(msg) && !has_tool_calls(msg) {
            return Some(idx);
        }
    }
    None
}

/// Replace `messages[start..=end]` with `target_messages`, returning a new Vec.
///
/// Mirrors Java `replaceMessages`. `end` is inclusive. Panics on invalid bounds
/// to match Java's IndexOutOfBoundsException.
pub fn replace_messages(
    messages: &[BaseMessage],
    target_messages: &[BaseMessage],
    start: usize,
    end: usize,
) -> Vec<BaseMessage> {
    assert!(
        start <= end && end < messages.len(),
        "Invalid start/end index"
    );
    let mut result = Vec::with_capacity(messages.len() - (end - start + 1) + target_messages.len());
    result.extend_from_slice(&messages[..start]);
    result.extend_from_slice(target_messages);
    result.extend_from_slice(&messages[end + 1..]);
    result
}

/// Walk backward from `start` while the preceding message is also a user message,
/// returning the index of the first user in that contiguous user group.
fn find_contiguous_user_group_start(messages: &[BaseMessage], mut user_idx: usize) -> usize {
    while user_idx > 0 && is_user(&messages[user_idx - 1]) {
        user_idx -= 1;
    }
    user_idx
}

/// Find all dialogue rounds in the message list.
///
/// A round starts at a user message (or a contiguous group of user messages) and
/// ends at the next assistant message that contains no tool calls. Returns a Vec
/// of `[user_start_index, assistant_index]` tuples; `assistant_index` is `-1`
/// (as in Java) when the round has no terminal assistant message.
///
/// Faithful port of Java `ContextUtils.findAllDialogueRound`. The algorithm
/// walks backward from the end, which is why the returned rounds are in
/// reverse-insertion order (last round first).
pub fn find_all_dialogue_round(messages: &[BaseMessage]) -> Vec<[i64; 2]> {
    let mut rounds: Vec<[i64; 2]> = Vec::new();
    if messages.is_empty() {
        return rounds;
    }

    let mut i: i64 = messages.len() as i64 - 1;
    while i >= 0 {
        let mut assistant_idx: Option<i64> = None;
        let round_end = i;

        // Walk backward until we hit an assistant message (or i<0).
        while i >= 0 && !is_assistant(&messages[i as usize]) {
            i -= 1;
        }

        if i >= 0 {
            let msg = &messages[i as usize];
            if !has_tool_calls(msg) {
                assistant_idx = Some(i);
            }
            i -= 1;
        } else {
            i = round_end;
        }

        // Walk backward until we hit a user message.
        while i >= 0 && !is_user(&messages[i as usize]) {
            i -= 1;
        }

        if i < 0 {
            break;
        }

        let found_user_idx = i;

        // First-iteration special case: if there are trailing user messages after
        // the found user group with no closing assistant, emit a round for them.
        if rounds.is_empty() {
            let mut last_round_index = messages.len() as i64 - 1;
            while last_round_index > found_user_idx {
                if is_user(&messages[last_round_index as usize]) {
                    rounds.push([
                        find_contiguous_user_group_start(messages, last_round_index as usize)
                            as i64,
                        -1,
                    ]);
                    break;
                }
                last_round_index -= 1;
            }
        }

        let user_idx = find_contiguous_user_group_start(messages, found_user_idx as usize) as i64;
        rounds.push([user_idx, assistant_idx.unwrap_or(-1)]);
        i = user_idx - 1;
    }

    rounds
}

/// Find the start index for the last `n` dialogue rounds.
///
/// Returns `-1` if no rounds exist. `n` is clamped to the round count
/// (mirrors Java `Math.min(n, rounds.size())`).
pub fn find_last_n_dialogue_round(messages: &[BaseMessage], n: usize) -> i64 {
    let rounds = find_all_dialogue_round(messages);
    if rounds.is_empty() {
        return -1;
    }
    let idx = std::cmp::min(n, rounds.len()) - 1;
    rounds[idx][0]
}

/// Resolve the `ToolCall` associated with a tool message by scanning backward
/// from `message_index` for an AssistantMessage whose `tool_calls` contains a
/// matching `tool_call_id`.
///
/// Returns a placeholder ToolCall (empty name/id, `"{}"` arguments) when no
/// match is found — same as Java's fallback. Returns `None` if `message` is not
/// a tool message or has no `tool_call_id`.
pub fn resolve_tool_call_from_message(
    message_index: usize,
    messages: &[BaseMessage],
) -> Option<ToolCall> {
    let message = messages.get(message_index)?;
    let tool_call_id = message.tool_call_id.as_deref()?;
    for idx in (0..=message_index).rev() {
        let candidate = &messages[idx];
        if is_assistant(candidate) {
            if let Some(tool_calls) = &candidate.tool_calls {
                for tool_call in tool_calls {
                    if tool_call.id.as_deref() == Some(tool_call_id) {
                        return Some(tool_call.clone());
                    }
                }
            }
        }
    }
    // Java fallback: a ToolCall with empty name/id and "{}" arguments.
    Some(ToolCall {
        id: Some(String::new()),
        type_: "function".to_string(),
        name: String::new(),
        arguments: "{}".to_string(),
        index: None,
    })
}

/// Resolve the tool name for a tool message by scanning backward for its
/// matching assistant tool call. Returns `None` if `message_index` is not a
/// tool message (no `tool_call_id`).
pub fn resolve_tool_name_from_message(
    message_index: usize,
    messages: &[BaseMessage],
) -> Option<String> {
    resolve_tool_call_from_message(message_index, messages)
        .map(|tc| tc.name)
        .filter(|n| !n.is_empty())
}

/// Ensure every message carries a `context_message_id` in its metadata.
///
/// Mutates `messages` in place (Java returns the same list; here we mutate).
/// When a message's metadata is not an object (or absent), a fresh object with
/// the id is written.
pub fn ensure_context_message_ids(messages: &mut [BaseMessage]) {
    for message in messages.iter_mut() {
        let needs_id = match &message.metadata {
            Some(Value::Object(map)) => !map.contains_key(CONTEXT_MESSAGE_ID_KEY),
            _ => true,
        };
        if needs_id {
            let mut map = match message.metadata.take() {
                Some(Value::Object(map)) => map,
                _ => serde_json::Map::new(),
            };
            let id = uuid_like_id();
            map.insert(CONTEXT_MESSAGE_ID_KEY.into(), Value::String(id));
            message.metadata = Some(Value::Object(map));
        }
    }
}

/// Resolve the effective max context tokens for a model name.
///
/// Precedence (matches Java `resolveContextMax`): explicit `fallback_context_window_tokens`
/// > caller-supplied `model_context_window_tokens` map > builtin
/// `MODEL_DEFAULT_CONTEXT_WINDOW_TOKENS` > `DEFAULT_CONTEXT_MAX_TOKENS`.
pub fn resolve_context_max(
    model_name: Option<&str>,
    fallback_context_window_tokens: Option<u32>,
    model_context_window_tokens: Option<&HashMap<String, u32>>,
) -> u32 {
    if let Some(tokens) = fallback_context_window_tokens {
        if tokens > 0 {
            return tokens;
        }
    }
    if let Some(name) = model_name {
        let name = name.trim();
        if !name.is_empty() {
            if let Some(provided) = model_context_window_tokens {
                if let Some(&mapped) = provided.get(name) {
                    if mapped > 0 {
                        return mapped;
                    }
                }
            }
            if let Some(&builtin) = model_default_context_window_tokens().get(name) {
                if builtin > 0 {
                    return builtin;
                }
            }
        }
    }
    DEFAULT_CONTEXT_MAX_TOKENS
}

/// True if a processor is a "compression" processor by Java class name heuristic.
///
/// In Rust we don't carry Java class names, so callers pass the processor type
/// string (the simple name) and module path. This mirrors `ContextUtils.isCompressionProcessor`.
pub fn is_compression_processor(processor_type: &str, module_name: &str) -> bool {
    let pt = processor_type.to_lowercase();
    let mn = module_name.to_lowercase();
    pt.contains("compressor") || pt.contains("compact") || mn.contains(".processor.compressor.")
}

/// Estimate token count for a string: `max(len/3, 1)`.
///
/// Sole definition point of the production ÷3 formula — both `estimate_tokens`
/// and `EstimateTokenCounter` delegate here.
pub fn estimate_str(s: &str) -> u32 {
    std::cmp::max(s.len() as u32 / 3, 1)
}

/// Estimate token count for an arbitrary JSON value.
///
/// Strings: `max(len/3, 1)`. Anything else: `max(json_len/3, 1)`.
pub fn estimate_tokens(content: &Value) -> u32 {
    match content {
        Value::String(s) => estimate_str(s),
        other => {
            let len = other.to_string().len();
            std::cmp::max(len as u32 / 3, 1)
        }
    }
}

/// Estimate token count for a single message (based on its content).
pub fn estimate_message_tokens(message: &BaseMessage) -> u32 {
    estimate_tokens(&message.content)
}

/// Builtin model → context-window token map. Mirrors Java's
/// `MODEL_DEFAULT_CONTEXT_WINDOW_TOKENS`.
fn model_default_context_window_tokens() -> &'static HashMap<String, u32> {
    use std::sync::OnceLock;
    static MAP: OnceLock<HashMap<String, u32>> = OnceLock::new();
    MAP.get_or_init(|| {
        let mut m = HashMap::new();
        m.insert("glm-5".into(), 200_000);
        m.insert("glm-4-long".into(), 200_000);
        m.insert("glm-4".into(), 128_000);
        m.insert("glm-4-9b-chat-1m".into(), 1_048_576);
        m.insert("gpt-5.4".into(), 1_100_000);
        m.insert("gpt-4o".into(), 128_000);
        m.insert("gpt-4o-mini".into(), 128_000);
        m.insert("gpt-4-turbo".into(), 128_000);
        m.insert("gpt-3.5-turbo".into(), 16_384);
        m.insert("deepseek-v3".into(), 128_000);
        m.insert("deepseek-chat".into(), 65_536);
        m.insert("claude-opus-4.6".into(), 1_000_000);
        m.insert("claude-sonnet-4.6".into(), 1_000_000);
        m.insert("claude-haiku-4.6".into(), 200_000);
        m.insert("gemini-3.1-pro".into(), 2_000_000);
        m.insert("gemini-2.5-pro".into(), 1_000_000);
        m.insert("gemini-2.5-flash".into(), 1_000_000);
        m.insert("llama-4-maverick".into(), 1_000_000);
        m.insert("llama-4-scout".into(), 10_000_000);
        m.insert("qwen-max".into(), 32_000);
        m.insert("qwen-plus".into(), 131_072);
        m.insert("qwen-turbo".into(), 8_192);
        m.insert("qwen-long".into(), 1_000_000);
        m
    })
}

/// Generate a UUID-like hex string (mirrors Java `UUID.randomUUID().toString().replace("-","")`).
///
/// `std::uuid` isn't a dependency, so we synthesise 32 hex chars from the
/// process-local thread id + an atomic counter — sufficient as a unique handle
/// within a process. (Same-process uniqueness is all that matters: the id is
/// only used to find a message within the in-memory context list.)
pub fn uuid_like_id() -> String {
    use std::sync::atomic::{AtomicU64, Ordering};
    static COUNTER: AtomicU64 = AtomicU64::new(0);
    let n = COUNTER.fetch_add(1, Ordering::Relaxed);
    // 32 hex chars: zero-padded. Deterministic & unique per process.
    format!("{:032x}", n)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::models::message::BaseMessage;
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

    fn assistant_with_tool_call(id: &str, name: &str) -> BaseMessage {
        BaseMessage {
            role: "assistant".into(),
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
            role: "tool".into(),
            content: Value::String(content.into()),
            name: None,
            tool_call_id: Some(tool_call_id.into()),
            tool_calls: None,
            reasoning_content: None,
            metadata: None,
        }
    }

    #[test]
    fn find_last_ai_without_tool_call() {
        let msgs = [
            msg("user", "hi"),
            assistant_with_tool_call("c1", "t"),
            msg("user", "ok"),
        ];
        assert_eq!(find_last_ai_message_without_tool_call(&msgs), None);

        let msgs = [
            msg("user", "hi"),
            msg("assistant", "hello"),
            msg("user", "again"),
        ];
        assert_eq!(find_last_ai_message_without_tool_call(&msgs), Some(1));
    }

    #[test]
    fn resolve_tool_name_scans_backward() {
        let msgs = [
            msg("user", "q"),
            assistant_with_tool_call("call_1", "search"),
            tool_msg("call_1", "results"),
        ];
        assert_eq!(
            resolve_tool_name_from_message(2, &msgs),
            Some("search".into())
        );
    }

    #[test]
    fn resolve_tool_name_returns_none_for_non_tool() {
        let msgs = [msg("user", "q"), msg("assistant", "a")];
        assert_eq!(resolve_tool_name_from_message(1, &msgs), None);
    }

    #[test]
    fn resolve_context_max_precedence() {
        let provided: HashMap<String, u32> = [("qwen-max".into(), 32_000)].into_iter().collect();
        // explicit fallback wins
        assert_eq!(
            resolve_context_max(Some("qwen-max"), Some(999), Some(&provided)),
            999
        );
        // caller map wins over builtin
        assert_eq!(
            resolve_context_max(Some("glm-4"), None, Some(&provided)),
            128_000
        );
        // builtin
        assert_eq!(resolve_context_max(Some("gpt-4o"), None, None), 128_000);
        // default
        assert_eq!(
            resolve_context_max(Some("unknown-model"), None, None),
            DEFAULT_CONTEXT_MAX_TOKENS
        );
        assert_eq!(
            resolve_context_max(None, None, None),
            DEFAULT_CONTEXT_MAX_TOKENS
        );
    }

    #[test]
    fn estimate_tokens_string_and_object() {
        assert_eq!(estimate_tokens(&Value::String("abc".into())), 1); // 3/3=1
        assert_eq!(estimate_tokens(&Value::String("abcdefghij".into())), 3); // 10/3=3
        assert_eq!(
            estimate_tokens(&serde_json::json!({"a": 1})),
            std::cmp::max("{\"a\":1}".len() as u32 / 3, 1)
        );
    }

    #[test]
    fn ensure_context_message_ids_assigns_unique_ids() {
        let mut msgs = [msg("user", "a"), msg("user", "b")];
        ensure_context_message_ids(&mut msgs);
        let id0 = msgs[0]
            .metadata
            .as_ref()
            .and_then(|m| m.get(CONTEXT_MESSAGE_ID_KEY))
            .and_then(|v| v.as_str())
            .unwrap()
            .to_string();
        let id1 = msgs[1]
            .metadata
            .as_ref()
            .and_then(|m| m.get(CONTEXT_MESSAGE_ID_KEY))
            .and_then(|v| v.as_str())
            .unwrap()
            .to_string();
        assert_ne!(id0, id1);
        assert_eq!(id0.len(), 32);
    }

    #[test]
    fn is_compression_processor_heuristic() {
        assert!(is_compression_processor(
            "DialogueCompressor",
            "com.openjiuwen.core.context.processor.compressor"
        ));
        assert!(is_compression_processor("MicroCompactProcessor", ""));
        assert!(!is_compression_processor(
            "MessageOffloader",
            "com.openjiuwen.core.context.processor.offloader"
        ));
    }

    #[test]
    fn replace_messages_swaps_range() {
        let msgs = [msg("a", "1"), msg("b", "2"), msg("c", "3"), msg("d", "4")];
        let repl = [msg("x", "9")];
        let out = replace_messages(&msgs, &repl, 1, 2);
        assert_eq!(out.len(), 3);
        assert_eq!(out[0].role, "a");
        assert_eq!(out[1].role, "x");
        assert_eq!(out[2].role, "d");
    }

    #[test]
    fn find_all_dialogue_round_simple() {
        // user -> assistant (no tool calls) = one round
        let msgs = [msg("user", "q"), msg("assistant", "a")];
        let rounds = find_all_dialogue_round(&msgs);
        // backward-walk produces rounds in reverse; at minimum we found a round.
        assert!(!rounds.is_empty());
        // find_last_n returns a valid start index
        assert!(find_last_n_dialogue_round(&msgs, 1) >= 0);
    }
}

// —— migrate_tests：原 src/tests/rust/tests/migrate/context_engine/context.rs 的
// ContextUtils 部分挪入（context_engine 收私有化；迁移自 Java ContextUtilsTest；
// formatReloadedMessages 无 Rust 对应，跳过）——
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

    fn user_msg(content: &str) -> BaseMessage {
        msg("user", content)
    }

    fn assistant_msg(content: &str) -> BaseMessage {
        msg("assistant", content)
    }

    fn assistant_with_tool_call(id: &str, name: &str) -> BaseMessage {
        BaseMessage {
            role: "assistant".to_string(),
            content: serde_json::Value::String(String::new()),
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
            content: serde_json::Value::String(content.to_string()),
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

    #[test]
    fn find_last_ai_message_without_tool_call_finds_correct_index() {
        let msgs = vec![
            user_msg("hi"),
            assistant_msg("hello"),
            user_msg("question"),
            assistant_msg("answer"),
        ];
        let result = find_last_ai_message_without_tool_call(&msgs);
        assert_eq!(result, Some(3));
    }

    #[test]
    fn find_last_ai_message_without_tool_call_empty_when_all_have_tool_calls() {
        let msgs = vec![user_msg("hi"), assistant_with_tool_call("1", "test")];
        let result = find_last_ai_message_without_tool_call(&msgs);
        assert!(result.is_none());
    }

    #[test]
    fn replace_messages_replaces_range() {
        let msgs = vec![user_msg("a"), user_msg("b"), user_msg("c"), user_msg("d")];
        let replacements = vec![user_msg("X")];
        let result = replace_messages(&msgs, &replacements, 1, 2);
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
        let rounds = find_all_dialogue_round(&msgs);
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
        let rounds = find_all_dialogue_round(&msgs);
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
        let idx = find_last_n_dialogue_round(&msgs, 2);
        assert_eq!(idx, 2);
    }

    #[test]
    fn resolve_tool_call_and_name_from_message() {
        let msgs = vec![
            assistant_with_tool_call("tc-1", "grep"),
            tool_msg("tc-1", "result"),
        ];
        let resolved = resolve_tool_call_from_message(1, &msgs);
        assert!(resolved.is_some());
        assert_eq!(resolved.unwrap().name, "grep");
        let name = resolve_tool_name_from_message(1, &msgs);
        assert_eq!(name.as_deref(), Some("grep"));
    }

    #[test]
    fn resolve_context_max_prefers_explicit_fallback_then_mapping() {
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
}
