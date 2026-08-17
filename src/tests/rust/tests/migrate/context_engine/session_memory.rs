//! session_memory 模块测试迁移。
//!
//! 迁移自 Java `context/context/SessionMemoryManagerTest.java` →
//! Rust `openjiuwen_core::context_engine::session_memory`。
//!
//! ## 迁移说明 / 差异
//! - Java 的 `Session` 接口在 Rust 抽象为 `SessionState` trait（纯内存 mock 即可
//!   测试），`get_session_memory_runtime`/`update_session_memory_runtime`/
//!   `invalidate_session_memory_anchor` 均以该 trait 为参数。
//! - `group_completed_api_rounds` 在 Rust 返回 `Vec<[usize;2]>`（`end` 为开区间），
//!   与 Java `int[]{start, index+1}` 一致。
//! - `shouldUpdate`/`should_update` 为纯决策函数（不持久化 `initialized`），断言
//!   按 Rust 语义调整。
//! - `findMessageIndexByContextMessageId`、`maybeScheduleUpdate` 无 Rust 对应
//!   （`maybeScheduleUpdate` 依赖 workspace 解析与抽取流程），跳过。

use std::collections::HashMap;

use serde_json::Value;

use openjiuwen_core::context_engine::schema::ContextWindow;
use openjiuwen_core::context_engine::session_memory::{
    SessionMemoryConfig, SessionState, get_session_memory_runtime, group_completed_api_rounds,
    invalidate_session_memory_anchor, normalized_runtime, should_update,
    truncate_context_window_to_completed_api_round, update_session_memory_runtime,
};
use openjiuwen_core::foundation::llm::message::BaseMessage;
use openjiuwen_core::foundation::llm::tool_call::ToolCall;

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