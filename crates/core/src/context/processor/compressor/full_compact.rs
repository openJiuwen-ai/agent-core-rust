//! Full-context compactor: compresses context via an LLM call with a no-LLM
//! fallback path. Mirrors Java's
//! `com.openjiuwen.core.context.processor.compressor.FullCompactProcessor` and
//! its `FullCompactProcessorConfig` / `FullCompactProcessorUtil` companions.
//!
//! The processor splits the message list at the last compaction boundary,
//! optionally tries a session-memory candidate, then asks the LLM (or the
//! fallback summariser) to summarise the active prefix. The summary is
//! re-injected with a boundary marker, the recent messages are retained, and
//! state snapshots (skills / task_status / plan_mode) are re-injected.
//!
//! Runtime/product snapshots are read through ProcessorContext::session_state.
//! Session-memory anchor mutation still has separate SESSION-TODO integration
//! points; it does not prevent deterministic state reinjection.

// Several utility functions are faithfully ported from Java's
// FullCompactProcessorUtil even though they are not called from the active
// code path (some are dead code in Java too). They are kept for API parity.
#![allow(dead_code)]

use std::collections::{HashMap, HashSet};
use std::path::PathBuf;
use std::sync::Arc;

use async_trait::async_trait;
use serde_json::Value;

use crate::context::context_utils::{estimate_message_tokens, CONTEXT_MESSAGE_ID_KEY};
use crate::context::processor::base::{ProcessResult, ProcessorContext};
use crate::context::processor::{ContextEvent, ContextProcessor};
use crate::context::session_memory::{
    find_last_completed_api_round_end, group_completed_api_rounds,
};
use crate::models::message::{AssistantMessage, BaseMessage};
use crate::models::model::Model;
use crate::models::model_request_config::{ModelClientConfig, ModelRequestConfig};

// ---------------------------------------------------------------------------
// Markers and prompt constants (mirror Java static fields).
// ---------------------------------------------------------------------------

pub const FULL_COMPACT_BOUNDARY_MARKER: &str = "[FULL_COMPACT_BOUNDARY]";
pub const FULL_COMPACT_STATE_MARKER: &str = "[FULL_COMPACT_STATE]";
pub const SESSION_MEMORY_BOUNDARY_MARKER: &str = "[SESSION_MEMORY_BOUNDARY]";
pub const FULL_COMPACT_SYNTHETIC_USER_MARKER: &str =
    "[earlier conversation truncated for compaction retry]";
pub const FULL_COMPACT_SUMMARY_INTRO: &str =
    "This session is being continued from a previous conversation that \
     ran out of context. The summary below covers the earlier portion \
     of the conversation.";
pub const FULL_COMPACT_RECENT_MESSAGES_NOTICE: &str = "Recent messages are preserved verbatim.";
pub const SESSION_MEMORY_SUMMARY_INTRO: &str =
    "Earlier conversation has been replaced with the session memory file. \
     Use it as the canonical summary of prior work.";

const BASE_COMPACT_PROMPT: &str = "CRITICAL: Respond with TEXT ONLY. Do NOT call any tools.\n\n\
            - Do NOT use Read, Bash, Grep, Glob, Edit, Write, or ANY other tool.\n\
            - You already have all the context you need in the conversation above.\n\
            - Tool calls will be REJECTED and will waste your only turn - you will fail the task.\n\
            - Your entire response must be plain text: an <analysis> block followed by a <summary> block.\n\n\
            Your task is to create a detailed summary of the conversation so far, \n\
                paying close attention to the user's explicit requests and your previous actions.\n\
            This summary should be thorough in capturing technical details, code patterns, \n\
            and architectural decisions that would be essential for continuing development work without losing context.\n\n\
            Before providing your final summary, wrap your analysis in <analysis> \n\
            tags to organize your thoughts and ensure you've covered all necessary points.\n            ";

// ---------------------------------------------------------------------------
// 手写文本扫描器（原 5 个 lazy regex 退役；语义对齐说明见各函数文档）。
// 通用约定：`\s*` 按 Unicode 语义（regex 的 `\s` 含全角空格等）；键字面量
// 带引号搜索（`"content"`），与 `"my_content"` 天然区分；某次键出现处后续
// 失配（无冒号 / 值形不符）时从其后继续找下一个出现处（对齐正则引擎
// 按起点推进的搜索语义）。与正则的唯一已知分歧：失配后跳过整个键字面
// 量而非逐字符推进，`"key"key":"v"` 类**重叠出现**（失败出现的闭引号即
// 成功出现的开引号）会漏配——正常 JSON/工具文本不会出现该畸形序列。
// ---------------------------------------------------------------------------

/// 数字字符判定：regex `\d`（Unicode Nd）的现实子集——ASCII + 全角数字。
fn is_digit_char(c: char) -> bool {
    c.is_ascii_digit() || ('０'..='９').contains(&c)
}

/// `"key"\s*:\s*` 之后的位置；无冒号返回 `None`。
fn after_json_key(text: &str, pos: usize) -> Option<usize> {
    let ws1 = text[pos..]
        .find(|c: char| !c.is_whitespace())
        .unwrap_or(text.len() - pos);
    let colon = pos + ws1;
    if !text[colon..].starts_with(':') {
        return None;
    }
    let ws2 = text[colon + 1..]
        .find(|c: char| !c.is_whitespace())
        .unwrap_or(text.len() - colon - 1);
    Some(colon + 1 + ws2)
}

/// `(?s)<analysis>.*?</analysis>` 的 replace_all("") 等价：逐段删除
/// 「`<analysis>` 至其后首个 `</analysis>`（含两端）」。无闭合标签的
/// 起点不匹配（懒惰匹配要求闭合存在），越过该开标签继续找下一个。
fn strip_analysis_blocks(content: &str) -> String {
    let mut out = String::with_capacity(content.len());
    let mut rest = content;
    while let Some(open) = rest.find("<analysis>") {
        out.push_str(&rest[..open]);
        let after = &rest[open + "<analysis>".len()..];
        match after.find("</analysis>") {
            Some(close) => rest = &after[close + "</analysis>".len()..],
            None => {
                out.push_str("<analysis>");
                rest = after;
            }
        }
    }
    out.push_str(rest);
    out
}

/// `(?s)<summary>(.*?)</summary>` 首个匹配的组 1：首个 `<summary>` 到其
/// 后首个 `</summary>` 之间（无闭合返回 `None`）。
fn first_summary_inner(text: &str) -> Option<&str> {
    let open = text.find("<summary>")?;
    let after = &text[open + "<summary>".len()..];
    let close = after.find("</summary>")?;
    Some(&after[..close])
}

/// `(?s)"key"\s*:\s*"((?:[^"\\]|\\.)*)"` 首个匹配的组 1（带转义处理的
/// JSON 串体，可为空）。`\\.` 的 `.` 在 `(?s)` 下含换行 ⇒ 遇 `\` 连同
/// 下一个完整 UTF-8 字符一起跳过。
fn first_json_string_field<'a>(text: &'a str, key: &str) -> Option<&'a str> {
    let needle = format!("\"{key}\"");
    let mut search = 0;
    while let Some(offset) = text[search..].find(needle.as_str()) {
        let at = search + offset;
        let value_at = match after_json_key(text, at + needle.len()) {
            Some(value_at) => value_at,
            None => {
                search = at + needle.len();
                continue;
            }
        };
        let Some(body) = text[value_at..].strip_prefix('"') else {
            search = at + needle.len();
            continue;
        };
        let mut chars = body.char_indices();
        while let Some((i, c)) = chars.next() {
            match c {
                '"' => return Some(&body[..i]),
                '\\' => {
                    chars.next();
                }
                _ => {}
            }
        }
        // 无闭引号：该出现处失配，从其后继续。
        search = at + needle.len();
    }
    None
}

/// `"key"\s*:\s*"([^"]+)"` 首个匹配的组 1（无转义处理；捕获非空，空串
/// 视为该出现处失配）。
fn first_plain_string_field<'a>(text: &'a str, key: &str) -> Option<&'a str> {
    let needle = format!("\"{key}\"");
    let mut search = 0;
    while let Some(offset) = text[search..].find(needle.as_str()) {
        let at = search + offset;
        let value_at = match after_json_key(text, at + needle.len()) {
            Some(value_at) => value_at,
            None => {
                search = at + needle.len();
                continue;
            }
        };
        let Some(body) = text[value_at..].strip_prefix('"') else {
            search = at + needle.len();
            continue;
        };
        if let Some(end) = body.find('"') {
            if end > 0 {
                return Some(&body[..end]);
            }
        }
        search = at + needle.len();
    }
    None
}

/// `"key"\s*:\s*(\d+)` 首个匹配的组 1（数字串非空）。
fn first_number_field<'a>(text: &'a str, key: &str) -> Option<&'a str> {
    let needle = format!("\"{key}\"");
    let mut search = 0;
    while let Some(offset) = text[search..].find(needle.as_str()) {
        let at = search + offset;
        let value_at = match after_json_key(text, at + needle.len()) {
            Some(value_at) => value_at,
            None => {
                search = at + needle.len();
                continue;
            }
        };
        let d = text[value_at..]
            .find(|c: char| !is_digit_char(c))
            .unwrap_or(text.len() - value_at);
        if d > 0 {
            return Some(&text[value_at..value_at + d]);
        }
        search = at + needle.len();
    }
    None
}

// ---------------------------------------------------------------------------
// Config (mirror FullCompactProcessorConfig).
// ---------------------------------------------------------------------------

/// Configuration for [`FullCompactProcessor`]. Mirrors Java
/// `FullCompactProcessorConfig`.
#[derive(Debug, Clone, serde::Deserialize)]
pub struct FullCompactProcessorConfig {
    pub trigger_total_tokens: u32,
    pub compression_call_max_tokens: u32,
    pub messages_to_keep: u32,
    pub session_memory_enabled: bool,
    pub model: Option<ModelRequestConfig>,
    pub model_client: Option<ModelClientConfig>,
    pub is_keep_tool_message_pairs: bool,
    pub state_snapshot_max_chars: u32,
    pub reinject_recent_skills: u32,
    pub reinject_file_tool_names: Vec<String>,
    pub reinject_tool_result_hint_names: Vec<String>,
    pub marker: String,
    pub state_marker: String,
    pub synthetic_user_marker: String,
    pub summary_intro: String,
    pub recent_messages_notice: String,
    pub session_memory_marker: String,
    pub session_memory_intro: String,
}

impl Default for FullCompactProcessorConfig {
    fn default() -> Self {
        Self {
            trigger_total_tokens: 180_000,
            compression_call_max_tokens: 200_000,
            messages_to_keep: 10,
            session_memory_enabled: true,
            model: None,
            model_client: None,
            is_keep_tool_message_pairs: true,
            state_snapshot_max_chars: 4_000,
            reinject_recent_skills: 3,
            reinject_file_tool_names: vec![
                "read_file".into(),
                "write_file".into(),
                "edit_file".into(),
                "glob".into(),
                "grep".into(),
            ],
            reinject_tool_result_hint_names: vec![
                "read_file".into(),
                "write_file".into(),
                "edit_file".into(),
                "glob".into(),
                "grep".into(),
            ],
            marker: FULL_COMPACT_BOUNDARY_MARKER.to_string(),
            state_marker: FULL_COMPACT_STATE_MARKER.to_string(),
            synthetic_user_marker: FULL_COMPACT_SYNTHETIC_USER_MARKER.to_string(),
            summary_intro: FULL_COMPACT_SUMMARY_INTRO.to_string(),
            recent_messages_notice: FULL_COMPACT_RECENT_MESSAGES_NOTICE.to_string(),
            session_memory_marker: SESSION_MEMORY_BOUNDARY_MARKER.to_string(),
            session_memory_intro: SESSION_MEMORY_SUMMARY_INTRO.to_string(),
        }
    }
}

impl FullCompactProcessorConfig {
    pub fn validate(&self) -> Result<(), String> {
        if self.trigger_total_tokens == 0 {
            return Err("triggerTotalTokens must be > 0".to_string());
        }
        if self.compression_call_max_tokens == 0 {
            return Err("compressionCallMaxTokens must be > 0".to_string());
        }
        // messages_to_keep is u32 - always >= 0; Java's negative check is structurally impossible.
        if self.state_snapshot_max_chars == 0 {
            return Err("stateSnapshotMaxChars must be > 0".to_string());
        }
        // reinject_recent_skills is u32 - always >= 0; Java's negative check is structurally impossible.
        Ok(())
    }
}

// ---------------------------------------------------------------------------
// Util: state-reinjector types (mirror FullCompactStateReinjector).
// ---------------------------------------------------------------------------

/// Output of a reinjected-state builder: either a text snapshot or a batch of
/// messages. Mirrors Java's `Object` return (either `List<UserMessage>` or a
/// non-blank `String`).
enum ReinjectedContent {
    Text(String),
    Messages(Vec<BaseMessage>),
}

/// Builder function pointer. Mirrors Java's `StateBuilder` functional
/// interface. Takes the processor (for config/state access), the context, the
/// candidate message list, and the messages-to-keep list.
type StateBuilderFn = fn(
    processor: &FullCompactProcessor,
    context: &dyn ProcessorContext,
    messages: &[BaseMessage],
    messages_to_keep: &[BaseMessage],
) -> ReinjectedContent;

#[derive(Clone)]
struct ReinjectedStateBuilderSpec {
    name: String,
    label: String,
    builder: StateBuilderFn,
}

/// Registry of state-reinjection builders. Mirrors Java's
/// `FullCompactStateReinjector`. Builders are registered once at processor
/// construction and iterated (filtered by active name set) per compaction.
#[derive(Clone, Default)]
struct FullCompactStateReinjector {
    builders: Vec<ReinjectedStateBuilderSpec>,
}

impl FullCompactStateReinjector {
    fn register_builder(&mut self, name: &str, label: &str, builder: StateBuilderFn) {
        let spec = ReinjectedStateBuilderSpec {
            name: name.to_string(),
            label: label.to_string(),
            builder,
        };
        if let Some(slot) = self.builders.iter_mut().find(|b| b.name == spec.name) {
            *slot = spec;
        } else {
            self.builders.push(spec);
        }
    }

    fn iter_builders(&self) -> &[ReinjectedStateBuilderSpec] {
        &self.builders
    }
}

// ---------------------------------------------------------------------------
// Util: free helper functions (mirror FullCompactProcessorUtil static methods).
// ---------------------------------------------------------------------------

/// Best-effort scan for a message whose `context_message_id` metadata field
/// matches `message_id`. Mirrors Java's
/// `SessionMemoryManager.findMessageIndexByContextMessageId`.
///
/// HELPER-TODO(find_message_index_by_context_message_id): the integrator should
/// expose `fn find_message_index_by_context_message_id(messages: &[BaseMessage], message_id: Option<&str>) -> Option<usize>`
/// on `session_memory` (or a context trait) so all processors share one
/// canonical implementation. This private copy scans metadata only.
fn find_message_index_by_context_message_id(
    messages: &[BaseMessage],
    message_id: Option<&str>,
) -> Option<usize> {
    let id = match message_id {
        Some(s) if !s.trim().is_empty() => s,
        _ => return None,
    };
    for (idx, msg) in messages.iter().enumerate() {
        if let Some(Value::Object(map)) = &msg.metadata {
            if let Some(Value::String(s)) = map.get(CONTEXT_MESSAGE_ID_KEY) {
                if s == id {
                    return Some(idx);
                }
            }
        }
    }
    None
}

/// Read the run-local snapshot supplied by the runtime/product adapter.
fn get_session_state_best_effort(context: &dyn ProcessorContext) -> HashMap<String, Value> {
    context.session_state()
}

/// Render a `Value` the way Java's `String.valueOf(Object)` would: `Value::Null`
/// -> `"null"`, `Value::String(s)` -> `s`, other -> serde JSON string.
fn value_to_string(v: &Value) -> String {
    match v {
        Value::Null => "null".to_string(),
        Value::String(s) => s.clone(),
        other => other.to_string(),
    }
}

/// Java's `asInt`: numbers -> int, numeric strings -> parsed, else 0.
fn as_int(value: &Value) -> i64 {
    match value {
        Value::Number(n) => n.as_i64().unwrap_or(0),
        Value::String(s) => s.trim().parse::<i64>().unwrap_or(0),
        _ => 0,
    }
}

/// Java's `messageToText`: String content -> the string; other -> JSON string.
fn message_to_text(message: &BaseMessage) -> String {
    message.content_str()
}

/// Java's `ContextUtils.estimateMessageTokens` alias.
fn estimate_tokens_for(message: &BaseMessage) -> u32 {
    estimate_message_tokens(message)
}

/// Java's `FullCompactProcessorUtil.messageSignature`:
/// `role|content|tool_call_ids joined by |`.
fn message_signature(message: &BaseMessage) -> String {
    let mut tool_call_ids: Vec<String> = Vec::new();
    if message.role == "assistant" {
        if let Some(tool_calls) = &message.tool_calls {
            for tc in tool_calls {
                tool_call_ids.push(tc.id.clone().unwrap_or_default());
            }
        }
    }
    format!(
        "{}|{}|{}",
        message.role,
        message_to_text(message),
        tool_call_ids.join("|")
    )
}

/// Java's `FullCompactProcessorUtil.groupCompletedApiRounds` (the
/// message-list-returning variant).
fn group_completed_api_rounds_as_messages(messages: &[BaseMessage]) -> Vec<Vec<BaseMessage>> {
    group_completed_api_rounds(messages)
        .iter()
        .map(|[start, end]| messages[*start..*end].to_vec())
        .collect()
}

/// Java's `FullCompactProcessorUtil.copyMessages`: deep-clone each message.
/// Rust's `BaseMessage: Clone` already deep-clones every field (including
/// `metadata: Option<Value>`), so this is a thin wrapper.
fn copy_messages(messages: &[BaseMessage]) -> Vec<BaseMessage> {
    messages.to_vec()
}

/// Java's `FullCompactProcessorUtil.isSkillFilePath`.
fn is_skill_file_path(file_path: &str) -> bool {
    if file_path.trim().is_empty() {
        return false;
    }
    let normalized = file_path.replace('\\', "/").to_lowercase();
    normalized.ends_with("/skill.md") || normalized.ends_with("skill.md")
}

/// Java's `FullCompactProcessorUtil.extractSkillNameFromPath`.
fn extract_skill_name_from_path(file_path: &str) -> String {
    if file_path.trim().is_empty() {
        return String::new();
    }
    let normalized = file_path.replace('\\', "/");
    let trimmed = normalized.trim_end_matches('/');
    let parts: Vec<&str> = trimmed.split('/').collect();
    if parts.len() >= 2 && parts[parts.len() - 1].eq_ignore_ascii_case("skill.md") {
        return parts[parts.len() - 2].to_string();
    }
    String::new()
}

/// Java's `FullCompactProcessorUtil.parseToolArguments`.
fn parse_tool_arguments(arguments_text: &str) -> HashMap<String, Value> {
    if arguments_text.trim().is_empty() {
        return HashMap::new();
    }
    match serde_json::from_str::<Value>(arguments_text) {
        Ok(Value::Object(map)) => map.into_iter().collect(),
        _ => HashMap::new(),
    }
}

/// Java's `FullCompactProcessorUtil.extractArgumentValue`.
fn extract_argument_value(
    parsed: &HashMap<String, Value>,
    arguments_text: &str,
    keys: &[&str],
) -> String {
    for key in keys {
        if let Some(Value::String(text)) = parsed.get(*key) {
            let trimmed = text.trim();
            if !trimmed.is_empty() {
                return trimmed.to_string();
            }
        }
    }
    for key in keys {
        if let Some(value) = first_plain_string_field(arguments_text, key) {
            return value.trim().to_string();
        }
    }
    String::new()
}

/// Java's `FullCompactProcessorUtil.roundContainsSkillRead`.
fn round_contains_skill_read(messages: &[BaseMessage]) -> bool {
    for message in messages {
        if message.role != "assistant" {
            continue;
        }
        let tool_calls = message.tool_calls.as_deref().unwrap_or(&[]);
        for tc in tool_calls {
            if tc.name != "read_file" {
                continue;
            }
            let parsed = parse_tool_arguments(&tc.arguments);
            let file_path = extract_argument_value(&parsed, &tc.arguments, &["file_path"]);
            if is_skill_file_path(&file_path) {
                return true;
            }
        }
    }
    false
}

/// Java's `FullCompactProcessorUtil.extractSkillFileContent`.
fn extract_skill_file_content(processor: &FullCompactProcessor, result_text: &str) -> String {
    if result_text.trim().is_empty() {
        return String::new();
    }
    let content = if let Some(raw) = first_json_string_field(result_text, "content") {
        let json_str = format!("\"{}\"", raw);
        match serde_json::from_str::<String>(&json_str) {
            Ok(s) => s,
            Err(_) => raw.replace("\\\"", "\"").replace("\\n", "\n"),
        }
    } else {
        result_text.to_string()
    };
    let content = content.trim().to_string();
    if content.is_empty() {
        return String::new();
    }
    processor.truncate_state_text(&content)
}

/// Java's `FullCompactProcessorUtil.describeToolCall`.
fn describe_tool_call(tool_name: &str, arguments_text: &str) -> String {
    let parsed = parse_tool_arguments(arguments_text);
    match tool_name {
        "read_file" | "write_file" | "edit_file" => {
            let file_path = extract_argument_value(&parsed, arguments_text, &["file_path"]);
            format!(
                "{} path={}",
                tool_name,
                if file_path.trim().is_empty() {
                    "[unknown]"
                } else {
                    &file_path
                }
            )
        }
        "glob" => {
            let pattern = extract_argument_value(&parsed, arguments_text, &["pattern"]);
            let path = extract_argument_value(&parsed, arguments_text, &["path"]);
            format!(
                "glob pattern={} path={}",
                if pattern.trim().is_empty() {
                    "[unknown]"
                } else {
                    &pattern
                },
                if path.trim().is_empty() { "." } else { &path }
            )
        }
        "grep" => {
            let pattern = extract_argument_value(&parsed, arguments_text, &["pattern"]);
            let path = extract_argument_value(&parsed, arguments_text, &["path", "file_path"]);
            format!(
                "grep pattern={} path={}",
                if pattern.trim().is_empty() {
                    "[unknown]"
                } else {
                    &pattern
                },
                if path.trim().is_empty() {
                    "[unknown]"
                } else {
                    &path
                }
            )
        }
        _ => format!("{} args={}", tool_name, arguments_text),
    }
}

/// Java's `FullCompactProcessorUtil.findToolResultText`.
fn find_tool_result_text(messages: &[BaseMessage], tool_call_id: &str) -> String {
    if tool_call_id.trim().is_empty() {
        return String::new();
    }
    for message in messages.iter().rev() {
        if message.role == "tool" && message.tool_call_id.as_deref() == Some(tool_call_id) {
            return message_to_text(message);
        }
    }
    String::new()
}

/// Java's `FullCompactProcessorUtil.extractNumericHint`.
fn extract_numeric_hint(tool_name: &str, result_text: &str) -> String {
    let (key, label) = match tool_name {
        "glob" => ("count", "matches"),
        "grep" => ("count", "hits"),
        "edit_file" => ("replacements", "replacements"),
        "write_file" => ("bytes_written", "bytes_written"),
        _ => return String::new(),
    };
    if let Some(number) = first_number_field(result_text, key) {
        return format!("{label}={number}");
    }
    String::new()
}

/// Java's `FullCompactProcessorUtil.extractToolResultHint`.
fn extract_tool_result_hint(
    tool_name: &str,
    result_text: &str,
    allowed_tool_names: &[String],
) -> String {
    if result_text.trim().is_empty() {
        return String::new();
    }
    if !allowed_tool_names.iter().any(|n| n == tool_name) {
        return String::new();
    }
    if tool_name == "read_file" {
        let mut parts = Vec::new();
        if let Some(path) = first_plain_string_field(result_text, "file_path") {
            parts.push(format!("result_path={path}"));
        }
        if let Some(lines) = first_number_field(result_text, "line_count") {
            parts.push(format!("lines={lines}"));
        }
        return parts.join(" ");
    }
    extract_numeric_hint(tool_name, result_text)
}

/// Java's `FullCompactProcessorUtil.buildPlanReinjectedContent` (returns "").
#[allow(dead_code)]
fn build_plan_reinjected_content(
    _processor: &FullCompactProcessor,
    _context: &dyn ProcessorContext,
    _messages: &[BaseMessage],
    _messages_to_keep: &[BaseMessage],
) -> ReinjectedContent {
    ReinjectedContent::Text(String::new())
}

/// Java's `FullCompactProcessorUtil.buildFileReinjectedContent` (returns "").
#[allow(dead_code)]
fn build_file_reinjected_content(
    _processor: &FullCompactProcessor,
    _context: &dyn ProcessorContext,
    _messages: &[BaseMessage],
    _messages_to_keep: &[BaseMessage],
) -> ReinjectedContent {
    ReinjectedContent::Text(String::new())
}

/// Java's `FullCompactProcessorUtil.buildSkillReinjectedContent`.
fn build_skill_reinjected_content(
    processor: &FullCompactProcessor,
    _context: &dyn ProcessorContext,
    messages: &[BaseMessage],
    messages_to_keep: &[BaseMessage],
) -> ReinjectedContent {
    let keep_signatures: HashSet<String> = messages_to_keep.iter().map(message_signature).collect();
    let mut selected_rounds: Vec<Vec<BaseMessage>> = Vec::new();
    let mut seen_round_signatures: HashSet<Vec<String>> = HashSet::new();
    let rounds = group_completed_api_rounds_as_messages(messages);
    for index in (0..rounds.len()).rev() {
        let round_messages = &rounds[index];
        let round_signatures: Vec<String> = round_messages.iter().map(message_signature).collect();
        if seen_round_signatures.contains(&round_signatures) {
            continue;
        }
        if round_signatures.iter().any(|s| keep_signatures.contains(s)) {
            continue;
        }
        if !round_contains_skill_read(round_messages) {
            continue;
        }
        selected_rounds.push(copy_messages(round_messages));
        seen_round_signatures.insert(round_signatures);
        if selected_rounds.len() >= processor.config().reinject_recent_skills as usize {
            break;
        }
    }
    let mut reinjected: Vec<BaseMessage> = Vec::new();
    for index in (0..selected_rounds.len()).rev() {
        let round_messages = &selected_rounds[index];
        let serialized: Vec<String> = round_messages
            .iter()
            .map(|m| format!("role={}, content={}", m.role, message_to_text(m)))
            .collect();
        let serialized_round = serialized.join("\n");
        reinjected.push(user_msg(&format!(
            "{}\n[SKILLS]\n{}",
            processor.state_marker(),
            processor.truncate_state_text(&serialized_round)
        )));
    }
    ReinjectedContent::Messages(reinjected)
}

/// Java's `FullCompactProcessorUtil.buildTaskStatusReinjectedContent`.
fn build_task_status_reinjected_content(
    processor: &FullCompactProcessor,
    context: &dyn ProcessorContext,
    _messages: &[BaseMessage],
    _messages_to_keep: &[BaseMessage],
) -> ReinjectedContent {
    // SESSION-TODO: Java reads session state via
    // `FullCompactProcessorUtil.getSessionState(context)` -> `session.getState("context")`.
    // Needs `fn as_session_state(&self) -> Option<&dyn SessionState>` on
    // ProcessorContext. Best-effort returns empty map -> "".
    let session_state = get_session_state_best_effort(context);
    let task_state = session_state.get("task_state").and_then(|v| v.as_object());
    let iteration = task_state
        .and_then(|t| t.get("iteration"))
        .map(as_int)
        .unwrap_or(0);
    let pending_follow_ups = task_state
        .and_then(|t| t.get("pending_follow_ups"))
        .and_then(|v| v.as_array())
        .map(|a| a.len())
        .unwrap_or(0);
    let stop_reason = task_state
        .and_then(|t| t.get("stop_condition_state"))
        .and_then(|v| v.as_object())
        .and_then(|s| s.get("stop_reason"))
        .filter(|v| !v.is_null());
    if iteration == 0 && pending_follow_ups == 0 && stop_reason.is_none() {
        return ReinjectedContent::Text(String::new());
    }
    let mut lines = vec![
        "Current task-loop status for this session:".to_string(),
        format!("- Completed outer-loop rounds: {}.", iteration),
        format!("- Pending follow-up queries: {}.", pending_follow_ups),
    ];
    if let Some(reason) = &stop_reason {
        lines.push(format!(
            "- Last recorded stop reason: {}.",
            value_to_string(reason)
        ));
    }
    ReinjectedContent::Text(processor.truncate_state_text(&lines.join("\n")))
}

/// Java's `FullCompactProcessorUtil.buildPlanModeReinjectedContent`.
fn build_plan_mode_reinjected_content(
    processor: &FullCompactProcessor,
    context: &dyn ProcessorContext,
    _messages: &[BaseMessage],
    _messages_to_keep: &[BaseMessage],
) -> ReinjectedContent {
    // SESSION-TODO: same as build_task_status_reinjected_content - needs
    // `fn as_session_state(&self) -> Option<&dyn SessionState>` on ProcessorContext
    // to read `session.getState("context").plan_mode`. Best-effort -> "".
    let session_state = get_session_state_best_effort(context);
    let plan_mode = match session_state.get("plan_mode") {
        Some(Value::Object(m)) => m,
        _ => return ReinjectedContent::Text(String::new()),
    };
    let mode_str = match plan_mode.get("mode") {
        None => "auto".to_string(),
        Some(Value::Null) => "null".to_string(),
        Some(Value::String(s)) => s.clone(),
        Some(other) => other.to_string(),
    };
    let pre_plan_mode = plan_mode.get("pre_plan_mode");
    let pre_is_null = matches!(pre_plan_mode, Some(Value::Null));
    let pre_str = match pre_plan_mode {
        None => String::new(),
        Some(Value::Null) => "null".to_string(),
        Some(Value::String(s)) => s.clone(),
        Some(other) => other.to_string(),
    };
    let plan_slug = plan_mode.get("plan_slug");
    let slug_is_null = matches!(plan_slug, Some(Value::Null));
    let slug_str = match plan_slug {
        None => String::new(),
        Some(Value::Null) => "null".to_string(),
        Some(Value::String(s)) => s.clone(),
        Some(other) => other.to_string(),
    };
    let mut lines = vec![
        "Current plan-mode status for this session:".to_string(),
        format!("- Active mode: {}.", mode_str),
    ];
    // Java: `if (prePlanMode != null && !String.valueOf(prePlanMode).isBlank())`
    if !pre_is_null && !pre_str.trim().is_empty() {
        lines.push(format!(
            "- Previous mode before entering plan mode: {}.",
            pre_str
        ));
    }
    if !slug_is_null && !slug_str.trim().is_empty() {
        lines.push(format!("- Active plan identifier: {}.", slug_str));
    }
    ReinjectedContent::Text(processor.truncate_state_text(&lines.join("\n")))
}

// ---------------------------------------------------------------------------
// Pure helpers (message construction, formatting, truncation).
// ---------------------------------------------------------------------------

fn system_msg(content: &str) -> BaseMessage {
    BaseMessage {
        role: "system".to_string(),
        content: Value::String(content.to_string()),
        name: None,
        tool_call_id: None,
        tool_calls: None,
        reasoning_content: None,
        metadata: None,
    }
}

fn user_msg(content: &str) -> BaseMessage {
    BaseMessage {
        role: "user".to_string(),
        content: Value::String(content.to_string()),
        name: None,
        tool_call_id: None,
        tool_calls: None,
        reasoning_content: None,
        metadata: None,
    }
}

fn content_starts_with(message: &BaseMessage, prefix: &str) -> bool {
    matches!(&message.content, Value::String(s) if s.starts_with(prefix))
}

/// Java's `FullCompactProcessor.formatSummary`.
fn format_summary(content: &str) -> String {
    let stripped = strip_analysis_blocks(content).trim().to_string();
    if let Some(inner) = first_summary_inner(&stripped) {
        return format!("Summary:\n{}", inner.trim());
    }
    stripped
}

/// Java's `FullCompactProcessor.serializeMessages`.
fn serialize_messages(messages: &[BaseMessage]) -> String {
    messages
        .iter()
        .map(serialize_message)
        .collect::<Vec<_>>()
        .join("\n")
}

/// Java's `FullCompactProcessor.serializeMessage`.
fn serialize_message(message: &BaseMessage) -> String {
    let mut parts = vec![format!("role={}", message.role)];
    if message.role == "assistant" {
        if let Some(tool_calls) = &message.tool_calls {
            if !tool_calls.is_empty() {
                let serialized: Vec<Value> = tool_calls
                    .iter()
                    .map(|tc| {
                        serde_json::json!({
                            "id": tc.id.as_deref().unwrap_or(""),
                            "name": tc.name,
                            "arguments": tc.arguments,
                            "type": tc.type_,
                        })
                    })
                    .collect();
                let json = serde_json::to_string(&serialized)
                    .unwrap_or_else(|_| format!("{:?}", serialized));
                parts.push(format!("tool_calls={}", json));
            }
        }
    }
    if message.role == "tool" {
        let id_str = message.tool_call_id.as_deref().unwrap_or("null");
        parts.push(format!("tool_call_id={}", id_str));
    }
    parts.push(format!("content={}", message_to_text(message)));
    parts.join(" | ")
}

/// Java's `FullCompactProcessor.buildHeadTailTruncatedText`.
fn build_head_tail_truncated_text(text: &str, kept_chars: usize) -> String {
    if kept_chars == 0 {
        return "...[TRUNCATED]...".to_string();
    }
    let head_chars = ((kept_chars as f64) * 0.2) as usize;
    let tail_chars = kept_chars.saturating_sub(head_chars);
    let head = safe_slice_to(text, head_chars);
    let tail = if tail_chars > 0 && text.len() > tail_chars {
        safe_slice_from(text, text.len() - tail_chars)
    } else {
        String::new()
    };
    if !head.is_empty() && !tail.is_empty() {
        format!("{}\n...[TRUNCATED]...\n{}", head, tail)
    } else if !head.is_empty() {
        head
    } else if !tail.is_empty() {
        tail
    } else {
        "...[TRUNCATED]...".to_string()
    }
}

fn safe_slice_to(text: &str, max_bytes: usize) -> String {
    if text.len() <= max_bytes {
        return text.to_string();
    }
    let mut end = max_bytes;
    while end > 0 && !text.is_char_boundary(end) {
        end -= 1;
    }
    text[..end].to_string()
}

fn safe_slice_from(text: &str, start: usize) -> String {
    if start >= text.len() {
        return String::new();
    }
    let mut s = start;
    while s < text.len() && !text.is_char_boundary(s) {
        s += 1;
    }
    text[s..].to_string()
}

/// Java's `FullCompactProcessor.apiRound`.
fn api_round(messages: &[BaseMessage]) -> bool {
    if messages.is_empty() {
        return false;
    }
    let rounds = group_completed_api_rounds(messages);
    if rounds.is_empty() {
        return false;
    }
    rounds[rounds.len() - 1][1] == messages.len()
}

// ---------------------------------------------------------------------------
// Processor (mirror FullCompactProcessor).
// ---------------------------------------------------------------------------

/// Fallback compactor aligned with Python's full compact flow. Compresses the
/// active message prefix (everything after the last compaction boundary) into a
/// summary via an LLM call, with a no-LLM fallback path when the model is
/// absent or the call fails.
pub struct FullCompactProcessor {
    config: FullCompactProcessorConfig,
    trigger_total_tokens: u32,
    compression_call_max_tokens: u32,
    messages_to_keep: u32,
    is_keep_tool_message_pairs: bool,
    state_snapshot_max_chars: u32,
    marker: String,
    state_marker: String,
    synthetic_user_marker: String,
    summary_intro: String,
    recent_messages_notice: String,
    is_session_memory_enabled: bool,
    session_memory_marker: String,
    session_memory_intro: String,
    state_reinjector: FullCompactStateReinjector,
    model: Option<Arc<Model>>,
    require_model_summary: bool,
    model_name: String,
}

/// Replacement plan built by `build_replacement_messages`.
struct Replacement {
    event: Option<ContextEvent>,
    new_context_messages: Option<Vec<BaseMessage>>,
    session_memory_message: Option<BaseMessage>,
}

/// Session-memory build result.
struct SessionMemoryBuild {
    candidate_messages: Option<Vec<BaseMessage>>,
    session_memory_message: Option<BaseMessage>,
}

impl FullCompactProcessor {
    pub fn new(config: FullCompactProcessorConfig) -> Result<Self, String> {
        config.validate()?;

        let trigger_total_tokens = config.trigger_total_tokens;
        let compression_call_max_tokens = config.compression_call_max_tokens;
        let messages_to_keep = config.messages_to_keep;
        let is_keep_tool_message_pairs = config.is_keep_tool_message_pairs;
        let state_snapshot_max_chars = config.state_snapshot_max_chars;
        let marker = config.marker.clone();
        let state_marker = config.state_marker.clone();
        let synthetic_user_marker = config.synthetic_user_marker.clone();
        let summary_intro = config.summary_intro.clone();
        let recent_messages_notice = config.recent_messages_notice.clone();
        let is_session_memory_enabled = config.session_memory_enabled;
        let session_memory_marker = config.session_memory_marker.clone();
        let session_memory_intro = config.session_memory_intro.clone();

        // Java: `new Model(config.getModelClient(), config.getModel())` when both
        // are non-null; else null. Model::new does I/O (creates a client) and can
        // fail; Java propagates the exception, so we return Err.
        let (model, model_name) = match (&config.model, &config.model_client) {
            (Some(mcfg), Some(ccfg)) => {
                let model_name = mcfg.model_name.clone();
                let m = Model::new(ccfg.clone(), Some(mcfg.clone()))
                    .map_err(|e| format!("FullCompactProcessor model init failed: {}", e))?;
                (Some(Arc::new(m)), model_name)
            }
            _ => (None, String::new()),
        };

        let mut state_reinjector = FullCompactStateReinjector::default();
        state_reinjector.register_builder("skills", "SKILLS", build_skill_reinjected_content);
        state_reinjector.register_builder(
            "task_status",
            "TASK_STATUS",
            build_task_status_reinjected_content,
        );
        state_reinjector.register_builder(
            "plan_mode",
            "PLAN_MODE",
            build_plan_mode_reinjected_content,
        );

        Ok(Self {
            config,
            trigger_total_tokens,
            compression_call_max_tokens,
            messages_to_keep,
            is_keep_tool_message_pairs,
            state_snapshot_max_chars,
            marker,
            state_marker,
            synthetic_user_marker,
            summary_intro,
            recent_messages_notice,
            is_session_memory_enabled,
            session_memory_marker,
            session_memory_intro,
            state_reinjector,
            require_model_summary: false,
            model,
            model_name,
        })
    }

    /// Explicit compression reports provider failure instead of a fallback transcript.
    pub(crate) fn require_model_summary(&mut self) {
        self.require_model_summary = true;
    }

    pub fn config(&self) -> &FullCompactProcessorConfig {
        &self.config
    }

    pub fn state_marker(&self) -> &str {
        &self.state_marker
    }

    /// Java's `truncateStateText`.
    pub fn truncate_state_text(&self, text: &str) -> String {
        if text.len() <= self.state_snapshot_max_chars as usize {
            return text.to_string();
        }
        build_head_tail_truncated_text(text, self.state_snapshot_max_chars as usize)
    }

    fn make_event(&self, all_messages_len: usize) -> ContextEvent {
        ContextEvent {
            event_type: Some(self.processor_type().to_string()),
            messages_to_modify: (0..all_messages_len as i32).collect(),
        }
    }

    // ----- boundary / state detection -----

    fn is_boundary_message(&self, message: &BaseMessage) -> bool {
        message.role == "system" && content_starts_with(message, &self.marker)
    }

    fn is_state_message(&self, message: &BaseMessage) -> bool {
        message.role == "user" && content_starts_with(message, &self.state_marker)
    }

    fn is_session_memory_boundary_message(&self, message: &BaseMessage) -> bool {
        message.role == "system" && content_starts_with(message, &self.session_memory_marker)
    }

    fn is_session_memory_summary_message(&self, message: &BaseMessage) -> bool {
        message.role == "user" && content_starts_with(message, &self.session_memory_intro)
    }

    fn is_synthetic_marker_message(&self, message: &BaseMessage) -> bool {
        message.role == "user"
            && matches!(&message.content, Value::String(s) if *s == self.synthetic_user_marker)
    }

    fn find_last_compaction_boundary_index(&self, messages: &[BaseMessage]) -> Option<usize> {
        for (idx, m) in messages.iter().enumerate().rev() {
            if self.is_boundary_message(m) || self.is_session_memory_boundary_message(m) {
                return Some(idx);
            }
        }
        None
    }

    fn split_messages_at_compaction_boundary(
        &self,
        messages: &[BaseMessage],
        boundary_index: Option<usize>,
    ) -> (Vec<BaseMessage>, Vec<BaseMessage>) {
        let effective =
            boundary_index.or_else(|| self.find_last_compaction_boundary_index(messages));
        match effective {
            None => (Vec::new(), messages.to_vec()),
            Some(idx) => {
                let prefix = if idx > 0 {
                    messages[..idx].to_vec()
                } else {
                    Vec::new()
                };
                let active = messages[idx + 1..].to_vec();
                (prefix, active)
            }
        }
    }

    fn prepare_messages_for_prompt(&self, messages: &[BaseMessage]) -> Vec<BaseMessage> {
        messages
            .iter()
            .filter(|m| {
                !self.is_boundary_message(m)
                    && !self.is_state_message(m)
                    && !self.is_session_memory_boundary_message(m)
            })
            .cloned()
            .collect()
    }

    /// Java's `stripMediaMessages` (a no-op in Java).
    fn strip_media_messages<'a>(&self, messages: &'a [BaseMessage]) -> &'a [BaseMessage] {
        messages
    }

    // ----- message selection -----

    fn select_messages_to_keep(&self, messages: &[BaseMessage]) -> Vec<BaseMessage> {
        if self.messages_to_keep == 0 || messages.is_empty() {
            return Vec::new();
        }
        let mut start_index = messages
            .len()
            .saturating_sub(self.messages_to_keep as usize);
        if self.is_keep_tool_message_pairs {
            start_index = self.adjust_start_index_for_tool_pairs(messages, start_index);
        }
        messages[start_index..].to_vec()
    }

    fn adjust_start_index_for_tool_pairs(
        &self,
        messages: &[BaseMessage],
        start_index: usize,
    ) -> usize {
        if start_index == 0 || start_index >= messages.len() {
            return start_index;
        }
        let mut adjusted = start_index;
        let mut needed_tool_ids: Vec<String> = Vec::new();
        for message in &messages[start_index..] {
            if message.role == "tool" {
                if let Some(id) = &message.tool_call_id {
                    if !needed_tool_ids.contains(id) {
                        needed_tool_ids.push(id.clone());
                    }
                }
            }
        }
        if needed_tool_ids.is_empty() {
            return adjusted;
        }
        let mut present_tool_calls: Vec<String> = Vec::new();
        for message in &messages[start_index..] {
            if message.role == "assistant" {
                if let Some(tool_calls) = &message.tool_calls {
                    for tc in tool_calls {
                        if let Some(id) = &tc.id {
                            if !present_tool_calls.contains(id) {
                                present_tool_calls.push(id.clone());
                            }
                        }
                    }
                }
            }
        }
        let mut missing: Vec<String> = needed_tool_ids
            .iter()
            .filter(|id| !present_tool_calls.contains(id))
            .cloned()
            .collect();
        if missing.is_empty() {
            return adjusted;
        }
        for index in (0..start_index).rev() {
            let message = &messages[index];
            if message.role != "assistant" {
                continue;
            }
            let tool_calls = message.tool_calls.as_deref().unwrap_or(&[]);
            if tool_calls.is_empty() {
                continue;
            }
            let mut matched = false;
            for tc in tool_calls {
                if let Some(id) = &tc.id {
                    if let Some(pos) = missing.iter().position(|m| m == id) {
                        missing.remove(pos);
                        matched = true;
                    }
                }
            }
            if matched {
                adjusted = index;
            }
            if missing.is_empty() {
                break;
            }
        }
        adjusted
    }

    fn build_minimal_compact_input(&self, messages: &[BaseMessage]) -> Vec<BaseMessage> {
        if messages.is_empty() {
            return Vec::new();
        }
        let tail = messages.last().unwrap();
        if tail.role == "assistant" {
            vec![user_msg(&self.synthetic_user_marker), tail.clone()]
        } else {
            vec![tail.clone()]
        }
    }

    // ----- token counting -----

    fn count_prompt_tokens(&self, messages: &[BaseMessage], context: &dyn ProcessorContext) -> u32 {
        let prompt_messages = vec![
            system_msg(BASE_COMPACT_PROMPT),
            user_msg(&serialize_messages(messages)),
        ];
        if let Some(n) = context.count_messages_tokens(&prompt_messages) {
            return n;
        }
        prompt_messages.iter().map(estimate_tokens_for).sum()
    }

    fn count_context_window_tokens(
        &self,
        system_messages: &[BaseMessage],
        context_messages: &[BaseMessage],
        context: &dyn ProcessorContext,
    ) -> u32 {
        let mut all = Vec::with_capacity(system_messages.len() + context_messages.len());
        all.extend_from_slice(system_messages);
        all.extend_from_slice(context_messages);
        if let Some(n) = context.count_messages_tokens(&all) {
            return n;
        }
        all.iter().map(estimate_tokens_for).sum()
    }

    /// Java's `countToolCalls` (defined but unused in Java).
    #[allow(dead_code)]
    fn count_tool_calls(&self, messages: &[BaseMessage]) -> u32 {
        crate::context::session_memory::count_tool_calls(messages)
    }

    // ----- summary generation (LLM + fallback) -----

    /// Java's `generateSummary`. The no-LLM fallback path runs when `model` is
    /// None OR when the LLM call fails OR when the LLM returns empty content.
    /// Java's `generateSummary`. The no-LLM fallback path runs when `model` is
    /// None OR when the LLM call fails OR when the LLM returns empty content.
    ///
    /// Note: unlike Java, this takes no `ProcessorContext` - the context was
    /// only used for Java's token-counter hook, which the LLM call path doesn't
    /// need (the no-LLM fallback uses `build_fallback_summary` which is
    /// context-free). Dropping the param avoids holding a non-Send `&dyn
    /// ProcessorContext` across the `model.invoke().await` point.
    async fn generate_summary(&self, messages: &[BaseMessage]) -> String {
        let model = match self.model.as_ref() {
            Some(m) => m,
            None => {
                return if self.require_model_summary {
                    String::new()
                } else {
                    self.build_fallback_summary(messages)
                }
            }
        };
        let prompt_messages = vec![
            system_msg(BASE_COMPACT_PROMPT),
            user_msg(&serialize_messages(messages)),
        ];
        let assistant: Result<AssistantMessage, _> =
            model.invoke(&self.model_name, &prompt_messages, None).await;
        match assistant {
            Ok(a) => {
                let content = a.content_str().trim().to_string();
                if content.is_empty() {
                    log::warn!("[FullCompact] LLM returned empty summary, falling back");
                    return if self.require_model_summary {
                        String::new()
                    } else {
                        self.build_fallback_summary(messages)
                    };
                }
                format_summary(&content)
            }
            Err(e) => {
                log::warn!("[FullCompact] LLM summary generation failed: {}", e);
                if self.require_model_summary {
                    String::new()
                } else {
                    self.build_fallback_summary(messages)
                }
            }
        }
    }

    /// Java's `buildFallbackSummary`: numbered list of the last 20 messages.
    fn build_fallback_summary(&self, messages: &[BaseMessage]) -> String {
        let mut lines = Vec::new();
        let size = messages.len() as i64;
        let start = std::cmp::max(size - 19, 1) as usize;
        let tail_start = std::cmp::max(size - 20, 0) as usize;
        let tail = &messages[tail_start..];
        for (offset, message) in tail.iter().enumerate() {
            lines.push(format!(
                "[{}] {}: {}",
                start + offset,
                message.role,
                message_to_text(message)
            ));
        }
        format!("Summary:\n{}", lines.join("\n"))
    }

    /// Java's `buildSummaryMessage`.
    fn build_summary_message(&self, summary: &str, has_preserved: bool) -> String {
        let mut parts: Vec<String> = vec![
            self.summary_intro.clone(),
            String::new(),
            summary.to_string(),
        ];
        if has_preserved {
            parts.push(String::new());
            parts.push(self.recent_messages_notice.clone());
        }
        parts.join("\n")
    }

    /// Java's `buildSessionMemoryMessage`.
    fn build_session_memory_message(
        &self,
        session_memory_text: &str,
        has_preserved: bool,
    ) -> String {
        let mut parts: Vec<String> = vec![
            self.session_memory_intro.clone(),
            String::new(),
            session_memory_text.trim().to_string(),
        ];
        if has_preserved {
            parts.push(String::new());
            parts.push(self.recent_messages_notice.clone());
        }
        parts.join("\n")
    }

    fn make_state_message(&self, label: &str, content: &str) -> BaseMessage {
        user_msg(&format!(
            "{}\n[{}]\n{}",
            self.state_marker,
            label,
            self.truncate_state_text(content)
        ))
    }

    // ----- prompt budget truncation -----

    /// Java's `truncateForPromptBudget`.
    fn truncate_for_prompt_budget(
        &self,
        messages: &[BaseMessage],
        context: &dyn ProcessorContext,
    ) -> Vec<BaseMessage> {
        let mut groups: Vec<Vec<BaseMessage>> = group_completed_api_rounds_as_messages(messages);
        while !groups.is_empty() {
            let candidate: Vec<BaseMessage> = groups.iter().flatten().cloned().collect();
            if self.count_prompt_tokens(&candidate, context) <= self.compression_call_max_tokens {
                return candidate;
            }
            if groups.len() == 1 {
                return self.truncate_messages_from_head(&candidate, context);
            }
            groups = groups[1..].to_vec();
            if !groups.is_empty() && !groups[0].is_empty() && groups[0][0].role == "assistant" {
                let mut first = vec![user_msg(&self.synthetic_user_marker)];
                first.extend(groups[0].drain(..));
                groups[0] = first;
            }
        }
        self.build_minimal_compact_input(messages)
    }

    /// Java's `truncateMessagesFromHead`.
    fn truncate_messages_from_head(
        &self,
        messages: &[BaseMessage],
        context: &dyn ProcessorContext,
    ) -> Vec<BaseMessage> {
        let mut candidate: Vec<BaseMessage> = messages.to_vec();
        while !candidate.is_empty() {
            if self.count_prompt_tokens(&candidate, context) <= self.compression_call_max_tokens {
                return candidate;
            }
            if self.is_synthetic_marker_message(&candidate[0]) {
                if candidate.len() == 1 {
                    return self.build_minimal_compact_input(messages);
                }
                let cut = std::cmp::min(2, candidate.len());
                candidate = candidate[cut..].to_vec();
            } else {
                candidate = candidate[1..].to_vec();
            }
            if !candidate.is_empty() && candidate[0].role == "assistant" {
                let mut with_marker = vec![user_msg(&self.synthetic_user_marker)];
                with_marker.extend(candidate.drain(..));
                candidate = with_marker;
            }
        }
        self.build_minimal_compact_input(messages)
    }

    // ----- full-compact message assembly -----

    /// Java's `buildFullCompactMessages`.
    async fn build_full_compact_messages(
        &self,
        context: &mut dyn ProcessorContext,
        prefix: &[BaseMessage],
        active_messages: &[BaseMessage],
    ) -> Option<Vec<BaseMessage>> {
        let compact_source =
            self.prepare_messages_for_prompt(self.strip_media_messages(active_messages));
        if compact_source.is_empty() {
            return None;
        }
        let compact_input = self.truncate_for_prompt_budget(&compact_source, context);
        if compact_input.is_empty() {
            return None;
        }
        let summary = self.generate_summary(&compact_input).await;
        if summary.trim().is_empty() {
            log::warn!("[FullCompact] full_compact summary generation returned empty content");
            return None;
        }
        let retained = self.select_messages_to_keep(active_messages);
        let summary_message = user_msg(&self.build_summary_message(&summary, !retained.is_empty()));
        let boundary = system_msg(&format!("{}\nConversation compacted", self.marker));
        let mut new_context_messages = prefix.to_vec();
        new_context_messages.push(boundary);
        new_context_messages.push(summary_message.clone());
        new_context_messages.extend(retained.clone());
        new_context_messages.extend(self.build_reinjected_state_messages(
            context,
            active_messages,
            &retained,
            &summary_message,
            None,
            &["plan", "plan_mode", "skills", "task_status"],
        ));
        Some(new_context_messages)
    }

    // ----- session-memory path -----

    /// Java's `buildSessionMemoryMessages`.
    fn build_session_memory_messages(
        &self,
        context: &dyn ProcessorContext,
        prefix: &[BaseMessage],
        active_messages: &[BaseMessage],
        has_compaction_boundary: bool,
    ) -> SessionMemoryBuild {
        if !self.is_session_memory_enabled {
            log::info!("[FullCompact] session_memory disabled");
            return SessionMemoryBuild {
                candidate_messages: None,
                session_memory_message: None,
            };
        }
        let runtime = self.load_session_memory_runtime(context);
        if matches!(runtime.get("is_extracting"), Some(Value::Bool(true))) {
            log::info!(
                "[FullCompact] session_memory extraction in progress, using latest committed notes"
            );
        }
        let session_memory_text = self.load_session_memory_text(context, &runtime);
        if session_memory_text.trim().is_empty() {
            log::info!(
                "[FullCompact] session_memory unavailable: empty notes content or unresolved path"
            );
            return SessionMemoryBuild {
                candidate_messages: None,
                session_memory_message: None,
            };
        }
        let preserved = match self.select_messages_after_session_memory(
            active_messages,
            &runtime,
            has_compaction_boundary,
        ) {
            Some(p) => p,
            None => {
                log::info!("[FullCompact] session_memory skipped: no valid active anchor");
                return SessionMemoryBuild {
                    candidate_messages: None,
                    session_memory_message: None,
                };
            }
        };
        let boundary = system_msg(&format!(
            "{}\nEarlier conversation replaced with session memory",
            self.session_memory_marker
        ));
        let session_memory_message = user_msg(
            &self.build_session_memory_message(&session_memory_text, !preserved.is_empty()),
        );
        let mut candidate = prefix.to_vec();
        candidate.push(boundary);
        candidate.push(session_memory_message.clone());
        candidate.extend(preserved.clone());
        candidate.extend(self.build_reinjected_state_messages(
            context,
            active_messages,
            &preserved,
            &session_memory_message,
            None,
            &["plan"],
        ));
        SessionMemoryBuild {
            candidate_messages: Some(candidate),
            session_memory_message: Some(session_memory_message),
        }
    }

    /// Java's `loadSessionMemoryRuntime`.
    fn load_session_memory_runtime(
        &self,
        _context: &dyn ProcessorContext,
    ) -> HashMap<String, Value> {
        // SESSION-TODO: Java reads session.getState(SESSION_MEMORY_STATE_KEY) via
        // FullCompactProcessorUtil.getSessionRef(context). ProcessorContext does
        // not yet expose SessionState. Integrator should add:
        //   fn as_session_state(&self) -> Option<&dyn SessionState>
        // to ProcessorContext, then:
        //   if let Some(s) = context.as_session_state() {
        //       if let Some(Value::Object(map)) = s.get_state(SESSION_MEMORY_STATE_KEY) {
        //           return map.into_iter().collect();
        //       }
        //   }
        HashMap::new()
    }

    /// Java's `loadSessionMemoryText`.
    fn load_session_memory_text(
        &self,
        context: &dyn ProcessorContext,
        runtime: &HashMap<String, Value>,
    ) -> String {
        let path = match self.resolve_session_memory_path(context, Some(runtime)) {
            Some(p) => p,
            None => return String::new(),
        };
        match std::fs::read_to_string(&path) {
            Ok(content) => {
                let trimmed = content.trim().to_string();
                if trimmed.is_empty() {
                    String::new()
                } else {
                    trimmed
                }
            }
            Err(_) => String::new(),
        }
    }

    /// Java's `resolveSessionMemoryPath`.
    fn resolve_session_memory_path(
        &self,
        context: &dyn ProcessorContext,
        runtime: Option<&HashMap<String, Value>>,
    ) -> Option<PathBuf> {
        let owned: HashMap<String, Value>;
        let rt = match runtime {
            Some(r) => r,
            None => {
                owned = self.load_session_memory_runtime(context);
                &owned
            }
        };
        let path_str = match rt.get("memory_path") {
            None => return None,
            Some(Value::Null) => return None,
            Some(Value::String(s)) if s.trim().is_empty() => return None,
            Some(Value::String(s)) => s.clone(),
            Some(other) => other.to_string(),
        };
        Some(PathBuf::from(path_str))
    }

    /// Java's `selectMessagesAfterSessionMemory`.
    fn select_messages_after_session_memory(
        &self,
        active_messages: &[BaseMessage],
        runtime: &HashMap<String, Value>,
        _has_compaction_boundary: bool,
    ) -> Option<Vec<BaseMessage>> {
        let notes_upto_message_id: Option<String> = match runtime.get("notes_upto_message_id") {
            None | Some(Value::Null) => None,
            Some(Value::String(s)) => Some(s.clone()),
            Some(other) => Some(other.to_string()),
        };
        let summarized_idx = find_message_index_by_context_message_id(
            active_messages,
            notes_upto_message_id.as_deref(),
        );
        if let Some(idx) = summarized_idx {
            if self.is_session_memory_summary_message(&active_messages[idx]) {
                return Some(active_messages[idx + 1..].to_vec());
            }
            let sub = &active_messages[..idx + 1];
            let completed_end = find_last_completed_api_round_end(sub);
            if completed_end == 0 {
                return None;
            }
            return Some(active_messages[completed_end..].to_vec());
        }
        // Java: both branches (hasCompactionBoundary true/false) return null here.
        None
    }

    /// Java's `invalidateSessionMemoryAnchor`.
    fn invalidate_session_memory_anchor(&self, _context: &mut dyn ProcessorContext) {
        // SESSION-TODO: Java calls
        // SessionMemoryManager.invalidateSessionMemoryAnchor(getSessionRef(context))
        // which mutates the session's memory-runtime anchors
        // (tokens_at_last_update=0, last_summarized_message_count=0,
        // notes_upto_message_id=null). Needs &mut dyn SessionState from
        // ProcessorContext. Integrator should add:
        //   fn as_session_state_mut(&mut self) -> Option<&mut dyn SessionState>
        // to ProcessorContext, then:
        //   if let Some(s) = context.as_session_state_mut() {
        //       crate::context::session_memory::invalidate_session_memory_anchor(s);
        //   }
    }

    // ----- state reinjection -----

    /// Java's `buildReinjectedStateMessages`.
    fn build_reinjected_state_messages(
        &self,
        context: &dyn ProcessorContext,
        source_messages: &[BaseMessage],
        messages_to_keep: &[BaseMessage],
        _summary_message: &BaseMessage,
        _boundary_message: Option<&BaseMessage>,
        builder_names: &[&str],
    ) -> Vec<BaseMessage> {
        let candidate_messages = self.prepare_messages_for_prompt(source_messages);
        if candidate_messages.is_empty() {
            return Vec::new();
        }
        let active: HashSet<&str> = builder_names.iter().copied().collect();
        let mut state_messages = Vec::new();
        // Deterministic constraints must not depend on semantic recall. Keep
        // their complete values rather than silently truncating a permission.
        let state = context.session_state();
        for key in ["project_rules", "todo", "pending_interrupts", "child_runs"] {
            if let Some(value) = state.get(key) {
                state_messages.push(self.make_state_message(key, &value.to_string()));
            }
        }
        for spec in self.state_reinjector.iter_builders() {
            if !active.contains(spec.name.as_str()) {
                continue;
            }
            let content = (spec.builder)(self, context, &candidate_messages, messages_to_keep);
            match content {
                ReinjectedContent::Messages(msgs) => state_messages.extend(msgs),
                ReinjectedContent::Text(text) => {
                    if !text.trim().is_empty() {
                        state_messages.push(self.make_state_message(&spec.label, &text));
                    }
                }
            }
        }
        state_messages
    }

    // ----- replacement entry point -----

    /// Java's `buildReplacementMessages`.
    async fn build_replacement_messages(
        &self,
        context: &mut dyn ProcessorContext,
        all_messages: &[BaseMessage],
    ) -> Replacement {
        let boundary_index = self.find_last_compaction_boundary_index(all_messages);
        let (prefix, active) =
            self.split_messages_at_compaction_boundary(all_messages, boundary_index);
        if active.is_empty() {
            log::info!("[FullCompact] replacement skipped: no active messages after boundary");
            return Replacement {
                event: None,
                new_context_messages: None,
                session_memory_message: None,
            };
        }

        let session_memory_build =
            self.build_session_memory_messages(context, &prefix, &active, boundary_index.is_some());
        if let Some(candidate) = session_memory_build.candidate_messages {
            let tokens = self.count_context_window_tokens(&[], &candidate, context);
            if tokens <= self.trigger_total_tokens {
                return Replacement {
                    event: Some(self.make_event(all_messages.len())),
                    new_context_messages: Some(candidate),
                    session_memory_message: session_memory_build.session_memory_message,
                };
            }
            log::info!("[FullCompact] session_memory candidate rejected: token budget exceeded");
        } else {
            log::info!(
                "[FullCompact] session_memory candidate unavailable, fallback to full_compact"
            );
        }

        let new_context_messages = self
            .build_full_compact_messages(context, &prefix, &active)
            .await;
        match new_context_messages {
            None => {
                log::warn!("[FullCompact] full_compact candidate build failed");
                Replacement {
                    event: None,
                    new_context_messages: None,
                    session_memory_message: None,
                }
            }
            Some(msgs) => Replacement {
                event: Some(self.make_event(all_messages.len())),
                new_context_messages: Some(msgs),
                session_memory_message: None,
            },
        }
    }
}

#[async_trait]
impl ContextProcessor for FullCompactProcessor {
    fn processor_type(&self) -> &str {
        "FullCompactProcessor"
    }

    fn trigger_add_messages(
        &mut self,
        context: &dyn ProcessorContext,
        messages_to_add: &[BaseMessage],
    ) -> bool {
        let mut candidate: Vec<BaseMessage> = context.messages().to_vec();
        candidate.extend_from_slice(messages_to_add);
        if !api_round(&candidate) {
            return false;
        }
        let tokens = self.count_context_window_tokens(&[], &candidate, context);
        tokens > self.trigger_total_tokens
    }

    async fn on_add_messages(
        &mut self,
        context: &mut dyn ProcessorContext,
        messages_to_add: Vec<BaseMessage>,
    ) -> ProcessResult {
        let mut all_messages: Vec<BaseMessage> = context.messages().to_vec();
        all_messages.extend_from_slice(&messages_to_add);
        let replacement = self
            .build_replacement_messages(context, &all_messages)
            .await;
        match replacement.new_context_messages {
            None => ProcessResult::of_messages(None, messages_to_add),
            Some(new_msgs) => {
                context.set_messages(new_msgs);
                if replacement.session_memory_message.is_none() {
                    self.invalidate_session_memory_anchor(context);
                }
                ProcessResult::of_messages(replacement.event, Vec::new())
            }
        }
    }
}

// ---------------------------------------------------------------------------
// Tests
// ---------------------------------------------------------------------------

#[cfg(test)]
mod tests {
    use super::*;
    use crate::context::processor::base::ProcessorContext;
    use crate::models::tool_call::ToolCall;

    struct MockCtx {
        messages: Vec<BaseMessage>,
    }
    impl ProcessorContext for MockCtx {
        fn messages(&self) -> &[BaseMessage] {
            &self.messages
        }
        fn set_messages(&mut self, messages: Vec<BaseMessage>) {
            self.messages = messages;
        }
        fn session_id(&self) -> &str {
            "s1"
        }
        fn workspace_dir(&self) -> &str {
            ""
        }
        fn as_offload_capable(
            &mut self,
        ) -> Option<&mut dyn crate::context::schema::OffloadCapableContext> {
            None
        }
    }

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

    fn assistant_call(call_id: &str, tool: &str, args: &str) -> BaseMessage {
        BaseMessage {
            role: "assistant".into(),
            content: Value::String(String::new()),
            name: None,
            tool_call_id: None,
            tool_calls: Some(vec![ToolCall::new(call_id, tool, args)]),
            reasoning_content: None,
            metadata: None,
        }
    }

    fn tool_result(call_id: &str, content: &str) -> BaseMessage {
        BaseMessage {
            role: "tool".into(),
            content: Value::String(content.into()),
            name: None,
            tool_call_id: Some(call_id.into()),
            tool_calls: None,
            reasoning_content: None,
            metadata: None,
        }
    }

    fn msg_with_ctx_id(role: &str, content: &str, ctx_id: &str) -> BaseMessage {
        let mut metadata = serde_json::Map::new();
        metadata.insert(CONTEXT_MESSAGE_ID_KEY.into(), Value::String(ctx_id.into()));
        BaseMessage {
            role: role.into(),
            content: Value::String(content.into()),
            name: None,
            tool_call_id: None,
            tool_calls: None,
            reasoning_content: None,
            metadata: Some(Value::Object(metadata)),
        }
    }

    fn no_model_config() -> FullCompactProcessorConfig {
        FullCompactProcessorConfig {
            model: None,
            model_client: None,
            session_memory_enabled: false,
            ..Default::default()
        }
    }

    // ----- config -----

    #[test]
    fn config_default_validates() {
        assert!(FullCompactProcessorConfig::default().validate().is_ok());
    }

    #[test]
    fn config_rejects_zero_trigger() {
        let mut c = FullCompactProcessorConfig::default();
        c.trigger_total_tokens = 0;
        assert!(c.validate().is_err());
    }

    #[test]
    fn config_rejects_zero_state_chars() {
        let mut c = FullCompactProcessorConfig::default();
        c.state_snapshot_max_chars = 0;
        assert!(c.validate().is_err());
    }

    // ----- truncate_state_text / build_head_tail -----

    #[test]
    fn truncate_state_text_short_unchanged() {
        let p = FullCompactProcessor::new(no_model_config()).unwrap();
        assert_eq!(p.truncate_state_text("hello"), "hello");
    }

    #[test]
    fn truncate_state_text_long_truncates() {
        let p = FullCompactProcessor::new(FullCompactProcessorConfig {
            state_snapshot_max_chars: 100,
            ..no_model_config()
        })
        .unwrap();
        let long = "a".repeat(500);
        let out = p.truncate_state_text(&long);
        assert!(out.contains("...[TRUNCATED]..."));
        // head (20% of 100 = 20 chars) + marker + tail (80 chars)
        assert!(out.len() < long.len());
    }

    #[test]
    fn build_head_tail_zero_kept() {
        assert_eq!(
            build_head_tail_truncated_text("abc", 0),
            "...[TRUNCATED]..."
        );
    }

    // ----- format_summary -----

    #[test]
    fn format_summary_extracts_summary_block() {
        let content = "<analysis>thinking</analysis>\n<summary>the answer</summary>";
        assert_eq!(format_summary(content), "Summary:\nthe answer");
    }

    #[test]
    fn format_summary_no_summary_block_returns_stripped() {
        let content = "<analysis>thinking</analysis>\nplain text";
        assert_eq!(format_summary(content), "plain text");
    }

    #[test]
    fn format_summary_no_tags_returns_stripped() {
        assert_eq!(format_summary("  just text  "), "just text");
    }

    // ----- boundary / state detection -----

    #[test]
    fn is_boundary_message_detects_marker() {
        let p = FullCompactProcessor::new(no_model_config()).unwrap();
        assert!(p.is_boundary_message(&system_msg(
            "[FULL_COMPACT_BOUNDARY]\nConversation compacted"
        )));
        assert!(!p.is_boundary_message(&system_msg("other system msg")));
    }

    #[test]
    fn is_state_message_detects_state_marker() {
        let p = FullCompactProcessor::new(no_model_config()).unwrap();
        assert!(p.is_state_message(&user_msg("[FULL_COMPACT_STATE]\n[SKILLS]\n...")));
        assert!(!p.is_state_message(&user_msg("regular user")));
    }

    #[test]
    fn is_synthetic_marker_message() {
        let p = FullCompactProcessor::new(no_model_config()).unwrap();
        assert!(p.is_synthetic_marker_message(&user_msg(
            "[earlier conversation truncated for compaction retry]"
        )));
        assert!(!p.is_synthetic_marker_message(&user_msg("other")));
    }

    // ----- find_last_compaction_boundary_index -----

    #[test]
    fn find_boundary_finds_last() {
        let p = FullCompactProcessor::new(no_model_config()).unwrap();
        let msgs = vec![
            system_msg("[FULL_COMPACT_BOUNDARY]\nfirst"),
            user_msg("a"),
            system_msg("[SESSION_MEMORY_BOUNDARY]\nsecond"),
            user_msg("b"),
        ];
        // last boundary is index 2
        assert_eq!(p.find_last_compaction_boundary_index(&msgs), Some(2));
    }

    #[test]
    fn split_at_boundary_prefix_active() {
        let p = FullCompactProcessor::new(no_model_config()).unwrap();
        let msgs = vec![
            system_msg("[FULL_COMPACT_BOUNDARY]\nfirst"),
            user_msg("a"),
            user_msg("b"),
        ];
        let (prefix, active) = p.split_messages_at_compaction_boundary(&msgs, Some(0));
        assert!(prefix.is_empty());
        assert_eq!(active.len(), 2);
        assert_eq!(active[0].role, "user");
    }

    // ----- prepare_messages_for_prompt -----

    #[test]
    fn prepare_messages_filters_boundary_and_state() {
        let p = FullCompactProcessor::new(no_model_config()).unwrap();
        let msgs = vec![
            system_msg("[FULL_COMPACT_BOUNDARY]\nx"),
            user_msg("[FULL_COMPACT_STATE]\nx"),
            system_msg("[SESSION_MEMORY_BOUNDARY]\nx"),
            user_msg("keep me"),
        ];
        let prepared = p.prepare_messages_for_prompt(&msgs);
        assert_eq!(prepared.len(), 1);
        assert_eq!(prepared[0].content_str(), "keep me");
    }

    // ----- select_messages_to_keep / adjust_start_index_for_tool_pairs -----

    #[test]
    fn select_messages_to_keep_returns_last_n() {
        let p = FullCompactProcessor::new(FullCompactProcessorConfig {
            messages_to_keep: 2,
            is_keep_tool_message_pairs: false,
            ..no_model_config()
        })
        .unwrap();
        let msgs = vec![
            msg("user", "1"),
            msg("user", "2"),
            msg("user", "3"),
            msg("user", "4"),
        ];
        let kept = p.select_messages_to_keep(&msgs);
        assert_eq!(kept.len(), 2);
        assert_eq!(kept[0].content_str(), "3");
        assert_eq!(kept[1].content_str(), "4");
    }

    #[test]
    fn select_messages_to_keep_zero_returns_empty() {
        let p = FullCompactProcessor::new(FullCompactProcessorConfig {
            messages_to_keep: 0,
            ..no_model_config()
        })
        .unwrap();
        let msgs = vec![msg("user", "1")];
        assert!(p.select_messages_to_keep(&msgs).is_empty());
    }

    #[test]
    fn adjust_start_index_pulls_in_assistant_for_tool_result() {
        let p = FullCompactProcessor::new(FullCompactProcessorConfig {
            messages_to_keep: 1,
            is_keep_tool_message_pairs: true,
            ..no_model_config()
        })
        .unwrap();
        // [assistant(call), tool_result(call), user, assistant(final)]
        // messages_to_keep=1 -> start_index=3 (assistant final). But no tool
        // result in the kept range, so no adjustment needed.
        let msgs = vec![
            assistant_call("c1", "grep", "{}"),
            tool_result("c1", "result"),
            msg("user", "q"),
            msg("assistant", "final"),
        ];
        let kept = p.select_messages_to_keep(&msgs);
        assert_eq!(kept.len(), 1);
        assert_eq!(kept[0].role, "assistant");
    }

    #[test]
    fn adjust_start_index_includes_orphaned_tool_result() {
        let _p = FullCompactProcessor::new(FullCompactProcessorConfig {
            messages_to_keep: 1,
            is_keep_tool_message_pairs: true,
            ..no_model_config()
        })
        .unwrap();
        // [assistant(call), tool_result(call), assistant(final)]
        // messages_to_keep=1 -> start_index=2 (assistant final). No tool in
        // kept range -> no adjustment. Now test the real orphan case:
        // [assistant(call), tool_result(call), user, assistant(final)]
        // messages_to_keep=2 -> start_index=2 (user). tool_result at index 1
        // is outside. Its tool_call_id "c1" needs the assistant at index 0.
        let p2 = FullCompactProcessor::new(FullCompactProcessorConfig {
            messages_to_keep: 2,
            is_keep_tool_message_pairs: true,
            ..no_model_config()
        })
        .unwrap();
        let msgs = vec![
            assistant_call("c1", "grep", "{}"),
            tool_result("c1", "result"),
            msg("user", "q"),
            msg("assistant", "final"),
        ];
        let _kept = p2.select_messages_to_keep(&msgs);
        // The tool result at index 1 is in the kept range (indices 2..4)?
        // No - start_index=2 means kept = [user, assistant]. tool_result at
        // index 1 is NOT in the kept range, so needed_tool_ids is empty ->
        // no adjustment. Let's test the actual orphan: tool result IS in the
        // kept range but its assistant is not.
        let msgs2 = vec![
            msg("user", "old"),
            assistant_call("c1", "grep", "{}"),
            tool_result("c1", "result"),
            msg("user", "q"),
            msg("assistant", "final"),
        ];
        // messages_to_keep=3 -> start_index=2 (tool_result). tool result c1 is
        // in kept range. Its assistant (c1) at index 1 is NOT in kept range.
        // adjust should pull start_index back to 1.
        let p3 = FullCompactProcessor::new(FullCompactProcessorConfig {
            messages_to_keep: 3,
            is_keep_tool_message_pairs: true,
            ..no_model_config()
        })
        .unwrap();
        let kept = p3.select_messages_to_keep(&msgs2);
        assert_eq!(kept.len(), 4); // indices 1..5
        assert_eq!(kept[0].role, "assistant");
        assert_eq!(kept[1].role, "tool");
    }

    // ----- build_minimal_compact_input -----

    #[test]
    fn build_minimal_compact_input_assistant_tail() {
        let p = FullCompactProcessor::new(no_model_config()).unwrap();
        let msgs = vec![msg("user", "q"), msg("assistant", "a")];
        let result = p.build_minimal_compact_input(&msgs);
        assert_eq!(result.len(), 2);
        assert_eq!(result[0].role, "user");
        assert!(p.is_synthetic_marker_message(&result[0]));
        assert_eq!(result[1].role, "assistant");
    }

    #[test]
    fn build_minimal_compact_input_non_assistant_tail() {
        let p = FullCompactProcessor::new(no_model_config()).unwrap();
        let msgs = vec![msg("user", "q")];
        let result = p.build_minimal_compact_input(&msgs);
        assert_eq!(result.len(), 1);
        assert_eq!(result[0].role, "user");
    }

    // ----- api_round -----

    #[test]
    fn api_round_true_when_last_round_closes_at_end() {
        let msgs = vec![msg("user", "q"), msg("assistant", "a")];
        assert!(api_round(&msgs));
    }

    #[test]
    fn api_round_false_when_no_completed_round() {
        let msgs = vec![msg("user", "q")];
        assert!(!api_round(&msgs));
    }

    // ----- serialize_message -----

    #[test]
    fn serialize_message_basic() {
        let m = msg("user", "hello");
        let s = serialize_message(&m);
        assert!(s.starts_with("role=user | "));
        assert!(s.contains("content=hello"));
    }

    #[test]
    fn serialize_message_assistant_with_tool_calls() {
        let m = assistant_call("c1", "grep", r#"{"pattern":"foo"}"#);
        let s = serialize_message(&m);
        assert!(s.contains("tool_calls="));
        assert!(s.contains(r#""name":"grep""#));
    }

    #[test]
    fn serialize_message_tool_includes_tool_call_id() {
        let m = tool_result("c1", "result");
        let s = serialize_message(&m);
        assert!(s.contains("tool_call_id=c1"));
    }

    // ----- skill helpers -----

    #[test]
    fn is_skill_file_path_detects_skill_md() {
        assert!(is_skill_file_path("/home/user/skills/my-skill/skill.md"));
        assert!(is_skill_file_path("skill.md"));
        assert!(!is_skill_file_path("/path/to/other.md"));
        assert!(!is_skill_file_path(""));
    }

    #[test]
    fn extract_skill_name_from_path_works() {
        assert_eq!(
            extract_skill_name_from_path("/skills/my-skill/skill.md"),
            "my-skill"
        );
        assert_eq!(extract_skill_name_from_path("skill.md"), "");
        assert_eq!(extract_skill_name_from_path(""), "");
    }

    #[test]
    fn round_contains_skill_read_detects_read_file_of_skill() {
        let round = vec![
            assistant_call("c1", "read_file", r#"{"file_path":"/skills/foo/skill.md"}"#),
            tool_result("c1", "content"),
            msg("assistant", "done"),
        ];
        assert!(round_contains_skill_read(&round));
    }

    #[test]
    fn round_contains_skill_read_false_for_non_skill() {
        let round = vec![
            assistant_call("c1", "read_file", r#"{"file_path":"/some/file.rs"}"#),
            tool_result("c1", "content"),
        ];
        assert!(!round_contains_skill_read(&round));
    }

    // ----- tool argument helpers -----

    #[test]
    fn parse_tool_arguments_parses_json() {
        let parsed = parse_tool_arguments(r#"{"file_path":"/x/y"}"#);
        assert_eq!(
            parsed.get("file_path").and_then(|v| v.as_str()),
            Some("/x/y")
        );
    }

    #[test]
    fn parse_tool_arguments_empty_for_invalid() {
        assert!(parse_tool_arguments("not json").is_empty());
        assert!(parse_tool_arguments("").is_empty());
    }

    #[test]
    fn extract_argument_value_from_parsed_map() {
        let parsed = parse_tool_arguments(r#"{"file_path":"/x/y"}"#);
        assert_eq!(
            extract_argument_value(&parsed, r#"{"file_path":"/x/y"}"#, &["file_path"]),
            "/x/y"
        );
    }

    #[test]
    fn extract_argument_value_falls_back_to_text_scan() {
        let parsed = HashMap::new();
        let args = r#"not valid json but {"file_path": "/regex/path"}"#;
        assert_eq!(
            extract_argument_value(&parsed, args, &["file_path"]),
            "/regex/path"
        );
    }

    #[test]
    fn first_json_string_field_handles_escapes_and_mismatched_occurrences() {
        // 转义不闭串：`\"` 属串体（`\.` 的 `.` 含任意字符）；捕获可空。
        assert_eq!(
            first_json_string_field(r#"{"content":"a\"b"}"#, "content"),
            Some(r#"a\"b"#)
        );
        assert_eq!(
            first_json_string_field(r#"{"content":""}"#, "content"),
            Some("")
        );
        // 键出现处后续失配（无冒号）→ 从其后继续找下一处。
        assert_eq!(
            first_json_string_field(r#"x "content" y "content":"v"}"#, "content"),
            Some("v")
        );
        assert_eq!(first_json_string_field(r#"{"other":1}"#, "content"), None);
    }

    #[test]
    fn describe_tool_call_read_file() {
        assert_eq!(
            describe_tool_call("read_file", r#"{"file_path":"/a/b"}"#),
            "read_file path=/a/b"
        );
        assert_eq!(
            describe_tool_call("read_file", "{}"),
            "read_file path=[unknown]"
        );
    }

    #[test]
    fn describe_tool_call_unknown() {
        assert_eq!(
            describe_tool_call("custom_tool", r#"{"x":1}"#),
            "custom_tool args={\"x\":1}"
        );
    }

    // ----- find_tool_result_text / extract_tool_result_hint -----

    #[test]
    fn find_tool_result_text_finds_match() {
        let msgs = vec![tool_result("c1", "first"), tool_result("c2", "second")];
        assert_eq!(find_tool_result_text(&msgs, "c2"), "second");
        assert_eq!(find_tool_result_text(&msgs, "c3"), "");
    }

    #[test]
    fn extract_tool_result_hint_read_file() {
        let result = r#"{"file_path":"/a/b","line_count":42}"#;
        let allowed = vec!["read_file".to_string()];
        assert_eq!(
            extract_tool_result_hint("read_file", result, &allowed),
            "result_path=/a/b lines=42"
        );
    }

    #[test]
    fn extract_tool_result_hint_rejected_for_unlisted_tool() {
        let result = r#"{"count":5}"#;
        let allowed = vec!["read_file".to_string()];
        assert_eq!(extract_tool_result_hint("grep", result, &allowed), "");
    }

    #[test]
    fn extract_numeric_hint_glob() {
        assert_eq!(extract_numeric_hint("glob", r#"{"count":7}"#), "matches=7");
        assert_eq!(extract_numeric_hint("grep", r#"{"count":3}"#), "hits=3");
        assert_eq!(extract_numeric_hint("unknown", r#"{"count":3}"#), "");
    }

    // ----- find_message_index_by_context_message_id -----

    #[test]
    fn find_message_index_by_context_message_id_matches() {
        let msgs = vec![
            msg_with_ctx_id("user", "a", "id1"),
            msg_with_ctx_id("user", "b", "id2"),
        ];
        assert_eq!(
            find_message_index_by_context_message_id(&msgs, Some("id2")),
            Some(1)
        );
    }

    #[test]
    fn find_message_index_by_context_message_id_none_for_blank() {
        let msgs = vec![msg_with_ctx_id("user", "a", "id1")];
        assert_eq!(find_message_index_by_context_message_id(&msgs, None), None);
        assert_eq!(
            find_message_index_by_context_message_id(&msgs, Some("")),
            None
        );
        assert_eq!(
            find_message_index_by_context_message_id(&msgs, Some("  ")),
            None
        );
    }

    // ----- message_signature -----

    #[test]
    fn message_signature_includes_role_content_tool_ids() {
        let m = assistant_call("c1", "grep", "{}");
        let sig = message_signature(&m);
        assert!(sig.starts_with("assistant|"));
        assert!(sig.ends_with("|c1"));
    }

    // ----- generate_summary (no-LLM fallback) -----

    #[tokio::test]
    async fn generate_summary_no_model_uses_fallback() {
        let p = FullCompactProcessor::new(no_model_config()).unwrap();
        let msgs = vec![
            msg("user", "q1"),
            msg("assistant", "a1"),
            msg("user", "q2"),
            msg("assistant", "a2"),
        ];
        let summary = p.generate_summary(&msgs).await;
        assert!(summary.starts_with("Summary:\n"));
        assert!(summary.contains("[1] user: q1"));
        assert!(summary.contains("[4] assistant: a2"));
    }

    // ----- build_fallback_summary -----

    #[test]
    fn build_fallback_summary_numbers_from_max_size_minus_19() {
        let p = FullCompactProcessor::new(no_model_config()).unwrap();
        let msgs: Vec<BaseMessage> = (0..25).map(|i| msg("user", &format!("u{}", i))).collect();
        let summary = p.build_fallback_summary(&msgs);
        // size=25, start=max(25-19,1)=6, tail=messages[5..25] (20 msgs)
        assert!(summary.starts_with("Summary:\n"));
        assert!(summary.contains("[6] user: u5"));
        assert!(summary.contains("[25] user: u24"));
    }

    // ----- build_summary_message / build_session_memory_message -----

    #[test]
    fn build_summary_message_with_preserved() {
        let p = FullCompactProcessor::new(no_model_config()).unwrap();
        let out = p.build_summary_message("the summary", true);
        assert!(out.contains(&p.summary_intro));
        assert!(out.contains("the summary"));
        assert!(out.contains(&p.recent_messages_notice));
    }

    #[test]
    fn build_session_memory_message_trims_text() {
        let p = FullCompactProcessor::new(no_model_config()).unwrap();
        let out = p.build_session_memory_message("  notes here  ", false);
        assert!(out.contains("notes here"));
        assert!(!out.contains("  notes here"));
    }

    // ----- trigger_add_messages -----

    #[test]
    fn trigger_add_messages_false_below_threshold() {
        let mut p = FullCompactProcessor::new(FullCompactProcessorConfig {
            trigger_total_tokens: 100_000,
            ..no_model_config()
        })
        .unwrap();
        let msgs = vec![msg("user", "q"), msg("assistant", "a")];
        let ctx = MockCtx { messages: msgs };
        assert!(!p.trigger_add_messages(&ctx, &[]));
    }

    #[test]
    fn trigger_add_messages_true_above_threshold() {
        let mut p = FullCompactProcessor::new(FullCompactProcessorConfig {
            trigger_total_tokens: 1,
            ..no_model_config()
        })
        .unwrap();
        let msgs = vec![msg("user", "q"), msg("assistant", "a")];
        let ctx = MockCtx { messages: msgs };
        assert!(p.trigger_add_messages(&ctx, &[]));
    }

    #[test]
    fn trigger_add_messages_false_when_no_completed_round() {
        let mut p = FullCompactProcessor::new(FullCompactProcessorConfig {
            trigger_total_tokens: 1,
            ..no_model_config()
        })
        .unwrap();
        // Only a user message, no closing assistant -> no completed round.
        let msgs = vec![msg("user", "q")];
        let ctx = MockCtx { messages: msgs };
        assert!(!p.trigger_add_messages(&ctx, &[]));
    }

    // ----- on_add_messages (no-LLM path) -----

    #[tokio::test]
    async fn on_add_messages_no_llm_builds_replacement() {
        let mut p = FullCompactProcessor::new(FullCompactProcessorConfig {
            trigger_total_tokens: 1,
            compression_call_max_tokens: 100_000,
            messages_to_keep: 10,
            session_memory_enabled: false,
            ..no_model_config()
        })
        .unwrap();
        let msgs = vec![
            msg("user", "q1"),
            msg("assistant", "a1"),
            msg("user", "q2"),
            msg("assistant", "a2"),
        ];
        let mut ctx = MockCtx { messages: msgs };
        let result = p.on_add_messages(&mut ctx, Vec::new()).await;

        // Replacement produced: boundary + summary + 4 retained.
        assert_eq!(ctx.messages.len(), 6);
        assert_eq!(ctx.messages[0].role, "system");
        assert!(ctx.messages[0]
            .content_str()
            .starts_with("[FULL_COMPACT_BOUNDARY]"));
        assert_eq!(ctx.messages[1].role, "user");
        assert!(ctx.messages[1].content_str().starts_with(&p.summary_intro));
        assert_eq!(ctx.messages[2].content_str(), "q1");
        assert_eq!(ctx.messages[5].content_str(), "a2");

        // Event records all 4 original indices as modified.
        assert!(result.event.is_some());
        let ev = result.event.unwrap();
        assert_eq!(ev.event_type.as_deref(), Some("FullCompactProcessor"));
        assert_eq!(ev.messages_to_modify, vec![0, 1, 2, 3]);
        // messages_to_add was empty -> result carries empty vec (not the
        // original messages_to_add).
        assert_eq!(result.messages.as_ref().map(|m| m.len()), Some(0));
    }

    #[tokio::test]
    async fn on_add_messages_passes_through_when_active_empty() {
        let mut p = FullCompactProcessor::new(no_model_config()).unwrap();
        // A single boundary message with nothing after it -> active is empty.
        // messages_to_add is also empty so all_messages = [boundary] and
        // active = messages[1..] = [].
        let msgs = vec![system_msg("[FULL_COMPACT_BOUNDARY]\nonly boundary")];
        let mut ctx = MockCtx { messages: msgs };
        let result = p.on_add_messages(&mut ctx, Vec::new()).await;
        // Pass-through: context unchanged, no messages to add.
        assert_eq!(ctx.messages.len(), 1);
        assert!(result.event.is_none());
        assert_eq!(result.messages.as_ref().map(|m| m.len()), Some(0));
    }

    // ----- copy_messages -----

    #[test]
    fn copy_messages_deep_clones() {
        let original = vec![msg("user", "a")];
        let copied = copy_messages(&original);
        assert_eq!(copied.len(), 1);
        assert_eq!(copied[0].content_str(), "a");
    }
}

#[cfg(test)]
mod coding_state_tests {
    use super::*;
    struct RuntimeContext {
        state: HashMap<String, Value>,
        messages: Vec<BaseMessage>,
    }
    impl ProcessorContext for RuntimeContext {
        fn session_state(&self) -> HashMap<String, Value> {
            self.state.clone()
        }
        fn messages(&self) -> &[BaseMessage] {
            &self.messages
        }
        fn set_messages(&mut self, messages: Vec<BaseMessage>) {
            self.messages = messages;
        }
        fn session_id(&self) -> &str {
            "coding"
        }
        fn workspace_dir(&self) -> &str {
            ""
        }
        fn as_offload_capable(
            &mut self,
        ) -> Option<&mut dyn crate::context::schema::OffloadCapableContext> {
            None
        }
    }
    #[test]
    fn coding_state_roundtrip_and_reinjection() {
        let state: HashMap<String, Value> = HashMap::from([
            (
                "project_rules".into(),
                serde_json::json!(["never write outside workspace"]),
            ),
            ("todo".into(), serde_json::json!(["finish pending change"])),
            (
                "pending_interrupts".into(),
                serde_json::json!(["approval-42"]),
            ),
            ("child_runs".into(), serde_json::json!(["child-1"])),
        ]);
        // Runtime state belongs to the durable snapshot, not the legacy public SessionSnapshot.
        let restored = serde_json::from_str(&serde_json::to_string(&state).unwrap()).unwrap();
        let fresh = RuntimeContext {
            state: restored,
            messages: Vec::new(),
        };
        let message: BaseMessage =
            serde_json::from_value(serde_json::json!({"role":"user","content":"continue"}))
                .unwrap();
        let processor = FullCompactProcessor::new(FullCompactProcessorConfig::default()).unwrap();
        let messages = processor.build_reinjected_state_messages(
            &fresh,
            std::slice::from_ref(&message),
            &[],
            &message,
            None,
            &[],
        );
        let text = serde_json::to_string(&messages).unwrap();
        assert!(text.contains("never write outside workspace"));
        assert!(text.contains("finish pending change"));
        assert!(text.contains("approval-42"));
        assert!(text.contains("child-1"));
    }
}
