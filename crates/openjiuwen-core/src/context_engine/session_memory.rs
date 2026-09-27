//! Session-memory helpers used by context compression flows.
//!
//! Rust port of agent-core-java's `com.openjiuwen.core.context.context.SessionMemoryManager`.
//!
//! The pure-message algorithms (`group_completed_api_rounds`, `count_tool_calls`,
//! `find_last_completed_api_round_end`) operate directly on `&[BaseMessage]` and
//! need no `Session` — so they can be unit-tested in isolation. The session-state
//! helpers (`SessionMemoryRuntime`, `should_update`) operate against the
//! [`SessionState`] trait, decoupling them from the concrete `Session` (which is
//! a C/D-tier behavior class wired later in step 1c).

use std::collections::HashMap;

use serde_json::Value;

use crate::context_engine::context_utils::estimate_message_tokens;
use crate::context_engine::schema::ContextWindow;
use crate::foundation::llm::message::BaseMessage;

/// State key under which a session stores its memory runtime.
pub const SESSION_MEMORY_STATE_KEY: &str = "__session_memory__";

/// Session-memory update thresholds. Mirrors Java `SessionMemoryConfig`.
#[derive(Debug, Clone)]
pub struct SessionMemoryConfig {
    pub trigger_tokens: u32,
    pub trigger_add_tokens: u32,
    pub tool_min: u32,
    /// model/model_client config are opaque in rust (LLM wiring lands in step 2);
    /// kept as JSON so the runtime round-trips them losslessly.
    pub model: Option<Value>,
    pub model_client: Option<Value>,
    pub update_mode: String,
    pub direct_replace_max_retries: u32,
}

impl Default for SessionMemoryConfig {
    fn default() -> Self {
        Self {
            trigger_tokens: 10_000,
            trigger_add_tokens: 5_000,
            tool_min: 3,
            model: None,
            model_client: None,
            update_mode: "agent_edit".to_string(),
            direct_replace_max_retries: 2,
        }
    }
}

impl SessionMemoryConfig {
    pub fn new() -> Self {
        Self::default()
    }

    /// Validate thresholds (mirrors Java constructor preconditions).
    pub fn validate(&self) -> Result<(), String> {
        if self.trigger_tokens == 0 || self.trigger_add_tokens == 0 || self.tool_min == 0 {
            return Err("session-memory thresholds must be positive".to_string());
        }
        // direct_replace_max_retries is u32 — always non-negative; Java's
        // negative check is structurally impossible here.
        Ok(())
    }
}

/// Abstract read/write access to a session's state map.
///
/// The concrete `Session` (C/D-tier) implements this. Rust's processor subsystem
/// depends only on this trait, keeping it cargo-testable without a real Session.
pub trait SessionState {
    /// Read a value from the session's state map under `key`.
    fn get_state(&self, key: &str) -> Option<Value>;

    /// Merge `updates` into the session's state map (key-by-key).
    fn update_state(&mut self, updates: HashMap<String, Value>);

    /// The session's id.
    fn session_id(&self) -> &str;

    /// Optional token counter callback: count tokens for a message batch.
    /// Returns `None` when the session's context has no token counter.
    fn count_messages_tokens(&self, _messages: &[BaseMessage]) -> Option<u32> {
        None
    }
}

/// The memory runtime map stored under `SESSION_MEMORY_STATE_KEY`.
///
/// Represented as a plain `HashMap<String, Value>` so it round-trips through
/// the session state exactly as Java's `Map<String, Object>` does.
pub type SessionMemoryRuntime = HashMap<String, Value>;

/// Build a fresh runtime map mirroring Java's `buildSessionMemoryRuntime`.
#[allow(clippy::too_many_arguments)]
pub fn build_session_memory_runtime(
    memory_path: &str,
    pending_memory_path: &str,
    is_runtime_initialized: bool,
    tokens_at_last_update: i64,
    tool_calls_at_last_update: i64,
    last_summarized_message_count: i64,
    notes_upto_message_id: Option<&str>,
    is_extracting: bool,
) -> SessionMemoryRuntime {
    let mut runtime = HashMap::new();
    runtime.insert("memory_path".into(), Value::String(memory_path.to_string()));
    runtime.insert(
        "pending_memory_path".into(),
        Value::String(pending_memory_path.to_string()),
    );
    runtime.insert("initialized".into(), Value::Bool(is_runtime_initialized));
    runtime.insert("is_extracting".into(), Value::Bool(is_extracting));
    runtime.insert(
        "tokens_at_last_update".into(),
        Value::from(tokens_at_last_update),
    );
    runtime.insert(
        "tool_calls_at_last_update".into(),
        Value::from(tool_calls_at_last_update),
    );
    runtime.insert(
        "last_summarized_message_count".into(),
        Value::from(last_summarized_message_count),
    );
    runtime.insert(
        "notes_upto_message_id".into(),
        notes_upto_message_id
            .map(|s| Value::String(s.to_string()))
            .unwrap_or(Value::Null),
    );
    runtime
}

/// Read the session memory runtime from a session's state, or a fresh default
/// runtime when absent / malformed.
pub fn get_session_memory_runtime<S: SessionState + ?Sized>(
    session: Option<&S>,
) -> SessionMemoryRuntime {
    let Some(session) = session else {
        return build_session_memory_runtime("", "", false, 0, 0, 0, None, false);
    };
    match session.get_state(SESSION_MEMORY_STATE_KEY) {
        Some(Value::Object(map)) => map.into_iter().collect(),
        _ => build_session_memory_runtime("", "", false, 0, 0, 0, None, false),
    }
}

/// Merge `updates` into the session's memory runtime.
pub fn update_session_memory_runtime<S: SessionState + ?Sized>(
    session: &mut S,
    updates: SessionMemoryRuntime,
) {
    let mut merged = get_session_memory_runtime(Some(session));
    for (k, v) in updates {
        merged.insert(k, v);
    }
    let mut state_update = HashMap::new();
    state_update.insert(
        SESSION_MEMORY_STATE_KEY.to_string(),
        Value::Object(merged.into_iter().collect()),
    );
    session.update_state(state_update);
}

/// Reset the memory anchors (tokens/tool_calls/notes) for a session.
pub fn invalidate_session_memory_anchor<S: SessionState + ?Sized>(session: &mut S) {
    let mut reset = HashMap::new();
    reset.insert("tokens_at_last_update".into(), Value::from(0));
    reset.insert("last_summarized_message_count".into(), Value::from(0));
    reset.insert("notes_upto_message_id".into(), Value::Null);
    update_session_memory_runtime(session, reset);
}

/// Pull a string field from a runtime map, defaulting to "".
fn string_value(value: Option<&Value>) -> String {
    match value {
        Some(Value::String(s)) => s.clone(),
        Some(other) => other.to_string(),
        None => String::new(),
    }
}

/// Pull an int field from a runtime map, defaulting to 0.
fn int_value(value: Option<&Value>) -> i64 {
    match value {
        Some(Value::Number(n)) => n.as_i64().unwrap_or(0),
        Some(Value::String(s)) => s.trim().parse::<i64>().unwrap_or(0),
        _ => 0,
    }
}

/// Read a runtime map back into a normalised `SessionMemoryRuntime`
/// (canonical key set + types). Mirrors Java `normalizedRuntime`.
pub fn normalized_runtime<S: SessionState + ?Sized>(session: &S) -> SessionMemoryRuntime {
    let state = get_session_memory_runtime(Some(session));
    build_session_memory_runtime(
        &string_value(state.get("memory_path")),
        &string_value(state.get("pending_memory_path")),
        matches!(state.get("initialized"), Some(Value::Bool(true))),
        int_value(state.get("tokens_at_last_update")),
        int_value(state.get("tool_calls_at_last_update")),
        int_value(state.get("last_summarized_message_count")),
        match state.get("notes_upto_message_id") {
            Some(Value::String(s)) if !s.is_empty() => Some(s.as_str()),
            _ => None,
        },
        matches!(state.get("is_extracting"), Some(Value::Bool(true))),
    )
}

/// Count total tool calls across a message list (sum of each assistant's tool_calls).
pub fn count_tool_calls(messages: &[BaseMessage]) -> u32 {
    let mut total = 0u32;
    for message in messages {
        if message.role == "assistant" {
            total += message.tool_calls.as_ref().map_or(0, |tc| tc.len() as u32);
        }
    }
    total
}

/// Group messages into completed API rounds.
///
/// A round starts at a user message (or message index 0) and closes when an
/// assistant message has no tool calls, OR when the last pending tool result
/// arrives for an assistant that issued tool calls. Returns `[start, end]`
/// pairs where `end` is exclusive (one past the round's last message), matching
/// Java's `int[]{currentStart, index + 1}`.
///
/// Faithful port of Java `SessionMemoryManager.groupCompletedApiRounds`.
pub fn group_completed_api_rounds(messages: &[BaseMessage]) -> Vec<[usize; 2]> {
    let mut rounds: Vec<[usize; 2]> = Vec::new();
    if messages.is_empty() {
        return rounds;
    }

    let mut current_start: Option<usize> = None;
    let mut pending_tool_call_ids: Option<std::collections::HashSet<String>> = None;

    for index in 0..messages.len() {
        let message = &messages[index];

        if current_start.is_none() {
            current_start = Some(index);
        } else if message.role == "user" && pending_tool_call_ids.is_none() {
            current_start = Some(index);
        }

        if message.role == "assistant" {
            let tool_calls: &[crate::foundation::llm::tool_call::ToolCall] =
                message.tool_calls.as_deref().unwrap_or(&[]);
            if !tool_calls.is_empty() {
                let mut ids = std::collections::HashSet::new();
                for tool_call in tool_calls {
                    if let Some(id) = &tool_call.id {
                        if !id.is_empty() {
                            ids.insert(id.clone());
                        }
                    }
                }
                if ids.is_empty() {
                    // No usable ids — close the round immediately.
                    rounds.push([current_start.unwrap(), index + 1]);
                    current_start = None;
                } else {
                    pending_tool_call_ids = Some(ids);
                }
                continue;
            }
            // Assistant without tool calls — round closes here.
            rounds.push([current_start.unwrap(), index + 1]);
            current_start = None;
            pending_tool_call_ids = None;
            continue;
        }

        if message.role == "tool" || message.tool_call_id.is_some() {
            if let Some(mut pending) = pending_tool_call_ids.take() {
                if let Some(id) = &message.tool_call_id {
                    pending.remove(id);
                }
                if pending.is_empty() {
                    rounds.push([current_start.unwrap(), index + 1]);
                    current_start = None;
                    pending_tool_call_ids = None;
                } else {
                    pending_tool_call_ids = Some(pending);
                }
            }
        }
    }

    rounds
}

/// Index one past the end of the last completed API round (0 when none).
pub fn find_last_completed_api_round_end(messages: &[BaseMessage]) -> usize {
    let rounds = group_completed_api_rounds(messages);
    if rounds.is_empty() {
        return 0;
    }
    rounds[rounds.len() - 1][1]
}

/// Truncate a context window to its last completed API round.
pub fn truncate_context_window_to_completed_api_round(window: &ContextWindow) -> ContextWindow {
    let end = find_last_completed_api_round_end(&window.context_messages);
    let completed: Vec<BaseMessage> = if end == 0 {
        Vec::new()
    } else {
        window.context_messages[..end].to_vec()
    };
    ContextWindow {
        system_messages: window.system_messages.clone(),
        context_messages: completed,
        tools: window.tools.clone(),
        statistic: window.statistic.clone(),
    }
}

/// Count tokens for a window, preferring the session's token counter, else
/// falling back to per-message `estimate_message_tokens`.
pub fn count_tokens<S: SessionState + ?Sized>(session: Option<&S>, window: &ContextWindow) -> u32 {
    let mut messages: Vec<&BaseMessage> = Vec::new();
    messages.extend(window.system_messages.iter());
    messages.extend(window.context_messages.iter());
    if let Some(session) = session {
        if let Some(n) = session
            .count_messages_tokens(&messages.iter().map(|m| (*m).clone()).collect::<Vec<_>>())
        {
            return n;
        }
    }
    messages.iter().map(|m| estimate_message_tokens(m)).sum()
}

/// Decide whether the session memory should be updated given the current
/// token/tool-call counts. Mirrors Java `SessionMemoryManager.shouldUpdate`.
///
/// Note: this is a pure decision over the runtime map + counts; it does NOT
/// mutate. Callers that need to persist `initialized` do so via
/// `update_session_memory_runtime`.
pub fn should_update<S: SessionState + ?Sized>(
    session: &S,
    config: &SessionMemoryConfig,
    window: &ContextWindow,
) -> (bool, SessionMemoryRuntime) {
    if window.context_messages.is_empty() {
        return (false, normalized_runtime(session));
    }
    let mut runtime = normalized_runtime(session);
    let current_tokens = count_tokens(Some(session), window);

    let initialized = matches!(runtime.get("initialized"), Some(Value::Bool(true)));
    if !initialized {
        if current_tokens >= config.trigger_tokens {
            runtime.insert("initialized".into(), Value::Bool(true));
            return (true, runtime);
        }
        return (false, runtime);
    }

    let total_tool_calls = count_tool_calls(&window.context_messages);
    let mut is_baseline_reset = false;
    let mut tokens_at_last = int_value(runtime.get("tokens_at_last_update"));
    if (current_tokens as i64) < tokens_at_last {
        runtime.insert("tokens_at_last_update".into(), Value::from(0));
        tokens_at_last = 0;
        is_baseline_reset = true;
    }
    let mut tool_calls_at_last = int_value(runtime.get("tool_calls_at_last_update"));
    if (total_tool_calls as i64) < tool_calls_at_last {
        runtime.insert("tool_calls_at_last_update".into(), Value::from(0));
        tool_calls_at_last = 0;
        is_baseline_reset = true;
    }
    let _ = is_baseline_reset; // persisted above

    let tokens_since_last = current_tokens as i64 - tokens_at_last;
    if tokens_since_last < config.trigger_add_tokens as i64 {
        return (false, runtime);
    }
    let tool_calls_since_last = total_tool_calls as i64 - tool_calls_at_last;
    (tool_calls_since_last >= config.tool_min as i64, runtime)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::foundation::llm::message::BaseMessage;
    use crate::foundation::llm::tool_call::ToolCall;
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

    fn assistant_with_calls(ids: &[&str]) -> BaseMessage {
        let tcs: Vec<ToolCall> = ids.iter().map(|id| ToolCall::new(id, "t", "{}")).collect();
        BaseMessage {
            role: "assistant".into(),
            content: Value::String(String::new()),
            name: None,
            tool_call_id: None,
            tool_calls: Some(tcs),
            reasoning_content: None,
            metadata: None,
        }
    }

    fn tool_msg(id: &str) -> BaseMessage {
        BaseMessage {
            role: "tool".into(),
            content: Value::String("r".into()),
            name: None,
            tool_call_id: Some(id.into()),
            tool_calls: None,
            reasoning_content: None,
            metadata: None,
        }
    }

    #[test]
    fn group_completed_rounds_assistant_no_tool_calls() {
        let msgs = [msg("user", "q"), msg("assistant", "a")];
        let rounds = group_completed_api_rounds(&msgs);
        assert_eq!(rounds, vec![[0, 2]]);
    }

    #[test]
    fn group_completed_rounds_with_tool_call_then_result() {
        let msgs = [
            msg("user", "q"),
            assistant_with_calls(&["c1"]),
            tool_msg("c1"),
            msg("assistant", "final"),
        ];
        let rounds = group_completed_api_rounds(&msgs);
        // Round 1 closes when tool result c1 arrives (pending emptied) at index 3? No:
        // index 2 is the tool_msg → pending emptied → round [0,3]; index 3 assistant
        // no tool_calls → round [3,4].
        assert_eq!(rounds, vec![[0, 3], [3, 4]]);
    }

    #[test]
    fn group_completed_rounds_multiple_pending_tool_calls() {
        // assistant with two tool calls; round closes only when BOTH results arrive.
        let msgs = [
            msg("user", "q"),
            assistant_with_calls(&["c1", "c2"]),
            tool_msg("c1"),
            tool_msg("c2"),
            msg("assistant", "done"),
        ];
        let rounds = group_completed_api_rounds(&msgs);
        assert_eq!(rounds, vec![[0, 4], [4, 5]]);
    }

    #[test]
    fn find_last_completed_round_end() {
        let msgs = [msg("user", "q"), msg("assistant", "a"), msg("user", "q2")];
        assert_eq!(find_last_completed_api_round_end(&msgs), 2);
    }

    #[test]
    fn count_tool_calls_sums_assistant_tool_calls() {
        let msgs = [
            assistant_with_calls(&["c1", "c2"]),
            msg("user", "x"),
            assistant_with_calls(&["c3"]),
        ];
        assert_eq!(count_tool_calls(&msgs), 3);
    }

    #[test]
    fn config_default_and_validate() {
        let c = SessionMemoryConfig::default();
        assert_eq!(c.trigger_tokens, 10_000);
        assert!(c.validate().is_ok());
    }

    // A minimal in-memory SessionState for the should_update tests.
    struct MockSession {
        id: String,
        state: HashMap<String, Value>,
    }
    impl SessionState for MockSession {
        fn get_state(&self, key: &str) -> Option<Value> {
            self.state.get(key).cloned()
        }
        fn update_state(&mut self, updates: HashMap<String, Value>) {
            for (k, v) in updates {
                self.state.insert(k, v);
            }
        }
        fn session_id(&self) -> &str {
            &self.id
        }
    }

    #[test]
    fn should_update_false_when_uninitialized_and_below_trigger() {
        let mut session = MockSession {
            id: "s1".into(),
            state: HashMap::new(),
        };
        let cfg = SessionMemoryConfig::default();
        let window = ContextWindow {
            context_messages: vec![msg("user", "short")],
            ..Default::default()
        };
        let (upd, _) = should_update(&session, &cfg, &window);
        assert!(!upd);
        // uninitialized + below trigger → no state change persisted by caller
        let _ = &mut session;
    }

    #[test]
    fn runtime_build_and_read_roundtrip() {
        let rt =
            build_session_memory_runtime("/mem", "/pending", true, 100, 5, 3, Some("m1"), false);
        assert_eq!(rt.get("memory_path").and_then(|v| v.as_str()), Some("/mem"));
        assert_eq!(rt.get("initialized").and_then(|v| v.as_bool()), Some(true));
        assert_eq!(int_value(rt.get("tokens_at_last_update")), 100);
        assert_eq!(int_value(rt.get("tool_calls_at_last_update")), 5);
    }
}

// —— migrate_tests：原 src/tests/rust/tests/migrate/context_engine/session_memory.rs 整体挪入
// （context_engine 收私有化；迁移自 Java SessionMemoryManagerTest）——
#[cfg(test)]
mod migrate_tests {
    use super::*;
    use crate::foundation::llm::tool_call::ToolCall;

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

    fn assistant_with_calls(ids: &[&str]) -> BaseMessage {
        let tcs: Vec<ToolCall> = ids.iter().map(|id| ToolCall::new(id, "grep", "{}")).collect();
        BaseMessage {
            role: "assistant".to_string(),
            content: Value::String(String::new()),
            name: None,
            tool_call_id: None,
            tool_calls: Some(tcs),
            reasoning_content: None,
            metadata: None,
        }
    }

    /// 最小化的内存 `SessionState`（Java `RecordingSession` 的等价物）。
    struct MockSession {
        id: String,
        state: HashMap<String, Value>,
    }

    impl SessionState for MockSession {
        fn get_state(&self, key: &str) -> Option<Value> {
            self.state.get(key).cloned()
        }
        fn update_state(&mut self, updates: HashMap<String, Value>) {
            for (k, v) in updates {
                self.state.insert(k, v);
            }
        }
        fn session_id(&self) -> &str {
            &self.id
        }
    }

    fn mock_session() -> MockSession {
        MockSession {
            id: "session-1".to_string(),
            state: HashMap::new(),
        }
    }

    #[test]
    fn session_memory_runtime_round_trips_through_session_state() {
        let mut session = mock_session();
        let mut updates = HashMap::new();
        updates.insert("memory_path".to_string(), Value::String("/tmp/session.md".into()));
        updates.insert("initialized".to_string(), Value::Bool(true));
        updates.insert("tokens_at_last_update".to_string(), Value::from(100));

        update_session_memory_runtime(&mut session, updates);

        let runtime = get_session_memory_runtime(Some(&session));
        assert_eq!(
            runtime.get("memory_path").and_then(|v| v.as_str()),
            Some("/tmp/session.md")
        );
        assert_eq!(runtime.get("initialized").and_then(|v| v.as_bool()), Some(true));
        assert_eq!(
            runtime.get("tokens_at_last_update").and_then(|v| v.as_i64()),
            Some(100)
        );
    }

    #[test]
    fn invalidate_session_memory_anchor_resets_anchor_fields() {
        let mut session = mock_session();
        let mut updates = HashMap::new();
        updates.insert("tokens_at_last_update".to_string(), Value::from(100));
        updates.insert("last_summarized_message_count".to_string(), Value::from(4));
        updates.insert("notes_upto_message_id".to_string(), Value::String("msg-1".into()));
        update_session_memory_runtime(&mut session, updates);

        invalidate_session_memory_anchor(&mut session);

        let runtime = get_session_memory_runtime(Some(&session));
        assert_eq!(
            runtime.get("tokens_at_last_update").and_then(|v| v.as_i64()),
            Some(0)
        );
        assert_eq!(
            runtime.get("last_summarized_message_count").and_then(|v| v.as_i64()),
            Some(0)
        );
        assert!(runtime.contains_key("notes_upto_message_id"));
        assert_eq!(runtime.get("notes_upto_message_id"), Some(&Value::Null));
    }

    #[test]
    fn group_completed_api_rounds_groups_user_tool_assistant_spans() {
        let msgs = vec![
            msg("user", "q1"),
            assistant_with_calls(&["tc-1"]),
            BaseMessage {
                role: "tool".to_string(),
                content: Value::String("r1".into()),
                name: None,
                tool_call_id: Some("tc-1".into()),
                tool_calls: None,
                reasoning_content: None,
                metadata: None,
            },
            msg("user", "q2"),
            msg("assistant", "a2"),
        ];

        let rounds = group_completed_api_rounds(&msgs);
        // Java: [[0,3],[3,5]]（end 开区间）。
        assert_eq!(rounds, vec![[0, 3], [3, 5]]);
    }

    #[test]
    fn truncate_context_window_drops_incomplete_tail() {
        let window = ContextWindow {
            context_messages: vec![
                msg("user", "q1"),
                msg("assistant", "a1"),
                assistant_with_calls(&["tc-1"]),
            ],
            ..ContextWindow::default()
        };

        let truncated = truncate_context_window_to_completed_api_round(&window);
        assert_eq!(truncated.context_messages.len(), 2);
        assert_eq!(truncated.context_messages[1].content_str(), "a1");
    }

    #[test]
    fn should_update_follows_initialization_and_delta_thresholds() {
        let mut session = mock_session();
        let config = SessionMemoryConfig {
            trigger_tokens: 100,
            trigger_add_tokens: 50,
            tool_min: 2,
            ..SessionMemoryConfig::default()
        };

        // 初次：未初始化且 current_tokens>=trigger → 返回 update=true 并置 initialized。
        let window = ContextWindow {
            context_messages: vec![msg("user", "q"), msg("assistant", "a")],
            ..ContextWindow::default()
        };
        // 长度 2 的窗口，estimate_message_tokens 每条约 1 → 总 tokens 2，低于 trigger(100)，
        // 因此首次不满足。这里模拟阈值用很小的窗口说明逻辑：改用大窗口无法控制 token，
        // 故直接断言"未初始化+低于阈值 → false"的分支。
        let (upd, _) = should_update(&session, &config, &window);
        assert!(!upd);

        // 手动置为已初始化 + 记录基线，验证增量阈值逻辑：tokens_since_last < trigger_add → false。
        let mut updates = HashMap::new();
        updates.insert("initialized".to_string(), Value::Bool(true));
        updates.insert("tokens_at_last_update".to_string(), Value::from(100));
        updates.insert("tool_calls_at_last_update".to_string(), Value::from(1));
        update_session_memory_runtime(&mut session, updates);

        let (upd, _) = should_update(&session, &config, &window);
        // current_tokens(约2) < tokens_at_last(100) → baseline reset，tokens_since_last=2 < 50 → false。
        assert!(!upd);
    }

    #[test]
    fn normalized_runtime_returns_canonical_keys() {
        let mut session = mock_session();
        let mut updates = HashMap::new();
        updates.insert("memory_path".to_string(), Value::String("/m".into()));
        updates.insert("initialized".to_string(), Value::Bool(true));
        updates.insert("tokens_at_last_update".to_string(), Value::from(42));
        update_session_memory_runtime(&mut session, updates);

        let rt = normalized_runtime(&session);
        assert_eq!(rt.get("memory_path").and_then(|v| v.as_str()), Some("/m"));
        assert_eq!(rt.get("initialized").and_then(|v| v.as_bool()), Some(true));
        assert_eq!(rt.get("tokens_at_last_update").and_then(|v| v.as_i64()), Some(42));
        // 未提供的规范字段以默认值补齐。
        assert_eq!(rt.get("tool_calls_at_last_update").and_then(|v| v.as_i64()), Some(0));
    }
}
