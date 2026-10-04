//! `HandoffSignal` — agent 发出的转手指令（M15）。
//!
//! 移植 Python `openjiuwen.core.multi_agent.teams.handoff.handoff_signal`
//! （`handoff_signal.py`，118 行）：`HandoffTool.invoke()` 写下的三个哨兵键、
//! 冻结的 [`HandoffSignal`]，以及两个提取入口——
//!
//! * [`extract_handoff_signal`]：先看 agent 的返回值，再（可选）回查 agent
//!   会话的消息历史；
//! * [`find_handoff_from_session`] / [`find_handoff_in_context`]：会话回查
//!   本体（Rust 拆成"取状态"+"搜状态"两半，见差异 2）。
//!
//! | Python | Rust | 说明 |
//! |---|---|---|
//! | `HANDOFF_TARGET_KEY` / `_MESSAGE_` / `_REASON_` | 同名 `&str` 常量 | 逐字一致 |
//! | `HandoffSignal` | [`HandoffSignal`] | 冻结 dataclass → 不可变结构体 |
//! | `extract_handoff_signal(result, agent_session=None)` | [`extract_handoff_signal`] | 参数 `&Value` + `Option<&Session>` |
//! | `_find_handoff_payload` | [`find_handoff_payload`]（私有） | 逐条对齐 |
//! | `_find_handoff_from_session` | [`find_handoff_from_session`] + [`find_handoff_in_context`] | 见差异 2 |
//! | （M18 新增，Python 无对应） | [`extract_handoff_signal_from_state`] | 状态手柄形态，见差异 5 |
//!
//! # 与 Python 的差异
//!
//! 1. **可选字符串字段收窄为 `Option<String>`**：Python 的 `message` / `reason`
//!    取 `payload.get(KEY) or None`——只挡假值，不挡类型，塞进去一个整数也照收。
//!    Rust 的字段是 `Option<String>`，故**非字符串**取值落回 `None`
//!    （缺键 / `""` / `null` 三者与 Python 一致）。用例覆盖了这三种。
//! 2. **会话回查拆成两半**：Python 的 `_find_handoff_from_session(session)` 内部
//!    做三件事（取 `context` 状态 → 取 `default_context_id.messages` → 倒序找
//!    tool 消息）。Rust 拆成 [`find_handoff_from_session`]（取状态，会话层）
//!    与 [`find_handoff_in_context`]（在状态 JSON 里搜，纯函数），后者的用例直接
//!    喂 JSON 夹具，不必造会话。
//! 3. **`ast.literal_eval` 兜底 → 复用 `normalize_python_like_json`**：Python 在
//!    `json.loads` 失败后会用 `ast.literal_eval` 再解析一次 **Python repr** 形式的
//!    字典字面量（历史消息可能是 Python 侧写下的）；Rust 侧按方案 §7 项 11 的
//!    既定策略，直接用 `single_agent::ability::normalize_python_like_json` 归一
//!    单引号与 `True/False/None` 后重试 `serde_json`，不新写解析器。
//! 4. **冻结 → 不可变**：`test_frozen_prevents_target_mutation` **不移植**
//!    （Rust 无运行时字段写保护，不可变由编译期保证）。
//! 5. **`extract_handoff_signal_from_state` / `find_handoff_from_state` 是
//!    M18 新增的旁路（Python 无对应）**：Python 的容器把会话对象递给目标 agent
//!    后还能拿它回查；Rust 的 `BaseAgent::invoke` **按值**收 `Option<Session>`，
//!    交接后会话值就没了，故先取 [`SessionState`] 手柄再回查。两条路径共用一个
//!    尾部，输出逐字段一致。
//!
//! 层位：第 4 层（随 `multi_agent`）；只依赖低层的 `session` 与 `common`。

use serde::{Deserialize, Serialize};
use serde_json::{Map, Value};

use crate::session::state::SessionState;
use crate::session::Session;

/// `HandoffTool.invoke()` 写入、`extract_handoff_signal` 读出的三个键。
pub const HANDOFF_TARGET_KEY: &str = "__handoff_to__";
pub const HANDOFF_MESSAGE_KEY: &str = "__handoff_message__";
pub const HANDOFF_REASON_KEY: &str = "__handoff_reason__";

/// 会话状态里存上下文快照的键（Python 字面量 `"context"`）。
pub(crate) const CONTEXT_STATE_KEY: &str = "context";

/// 上下文状态里共享缓冲区的哨兵 id（Python `_DEFAULT_CONTEXT_ID`）。
pub(crate) const DEFAULT_CONTEXT_ID: &str = "default_context_id";

/// 冻结的转手指令（Python `HandoffSignal`）。
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct HandoffSignal {
    /// 目标 agent 的 id。
    pub target: String,
    /// 可选地转给目标 agent 的上下文消息。
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub message: Option<String>,
    /// 可选的人类可读转手理由。
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub reason: Option<String>,
}

impl HandoffSignal {
    pub fn new(target: impl Into<String>) -> Self {
        Self {
            target: target.into(),
            message: None,
            reason: None,
        }
    }

    pub fn with_message(mut self, message: impl Into<String>) -> Self {
        self.message = Some(message.into());
        self
    }

    pub fn with_reason(mut self, reason: impl Into<String>) -> Self {
        self.reason = Some(reason.into());
        self
    }
}

/// Python `extract_handoff_signal(result, agent_session=None)`：返回值里有转手
/// 指令就给出 [`HandoffSignal`]，否则 `None`。
///
/// 先查返回值的顶层字典；没找到且给了 `agent_session` 时，再到会话的消息历史里
/// 找被后续 LLM 输出盖掉的转手工具结果。Python 的 `result=None` 在 Rust 侧写
/// `&Value::Null`。
pub fn extract_handoff_signal(
    result: &Value,
    agent_session: Option<&Session>,
) -> Option<HandoffSignal> {
    let payload = find_handoff_payload(result)
        .cloned()
        .or_else(|| agent_session.and_then(find_handoff_from_session))?;
    signal_from_payload(&payload)
}

/// [`extract_handoff_signal`] 的"状态手柄"形态（M18 新增，Python 无对应）：
/// `ContainerAgent` 把会话**按值**递给目标 agent 的 `invoke`，交接后会话值已经
/// 不在了，它只能事先取一个 [`SessionState`] 手柄回来读（见
/// `session/session.rs` 的 `state_handle`）。
pub fn extract_handoff_signal_from_state(
    result: &Value,
    state: Option<&SessionState>,
) -> Option<HandoffSignal> {
    let payload = find_handoff_payload(result)
        .cloned()
        .or_else(|| state.and_then(find_handoff_from_state))?;
    signal_from_payload(&payload)
}

/// 两个 [`extract_handoff_signal`] 形态共用的尾部：从载荷里取出目标/消息/理由。
fn signal_from_payload(payload: &Map<String, Value>) -> Option<HandoffSignal> {
    // Python `if not target or not isinstance(target, str): return None`。
    let target = payload
        .get(HANDOFF_TARGET_KEY)
        .and_then(Value::as_str)
        .filter(|target| !target.is_empty())?;
    Some(HandoffSignal {
        target: target.to_string(),
        message: optional_string(payload, HANDOFF_MESSAGE_KEY),
        reason: optional_string(payload, HANDOFF_REASON_KEY),
    })
}

/// Python `_find_handoff_payload`：在 *result* 里找一个带
/// [`HANDOFF_TARGET_KEY`] 的字典——顶层优先，其次 `output` / `result` /
/// `content` 三个键下的子字典。
pub(crate) fn find_handoff_payload(result: &Value) -> Option<&Map<String, Value>> {
    let map = result.as_object()?;
    if map.contains_key(HANDOFF_TARGET_KEY) {
        return Some(map);
    }
    for key in ["output", "result", "content"] {
        if let Some(sub) = map.get(key).and_then(Value::as_object) {
            if sub.contains_key(HANDOFF_TARGET_KEY) {
                return Some(sub);
            }
        }
    }
    None
}

/// Python `_find_handoff_from_session`：从 agent 会话的上下文状态里找回转手载荷。
pub(crate) fn find_handoff_from_session(agent_session: &Session) -> Option<Map<String, Value>> {
    find_handoff_from_state(&agent_session.state_handle())
}

/// [`find_handoff_from_session`] 的状态手柄形态（M18 新增）：取 `context` 那一栏
/// 交给 [`find_handoff_in_context`]。
pub(crate) fn find_handoff_from_state(state: &SessionState) -> Option<Map<String, Value>> {
    let context = state.get_global(CONTEXT_STATE_KEY)?;
    find_handoff_in_context(&context)
}

/// 在上下文状态 JSON 里倒序找第一条带转手载荷的 `tool` 消息（差异 2）。
pub(crate) fn find_handoff_in_context(context: &Value) -> Option<Map<String, Value>> {
    let messages = context
        .get(DEFAULT_CONTEXT_ID)?
        .get("messages")?
        .as_array()?;
    for message in messages.iter().rev() {
        if message.get("role").and_then(Value::as_str) != Some("tool") {
            continue;
        }
        let Some(content) = message
            .get("content")
            .and_then(Value::as_str)
            .filter(|content| !content.is_empty())
        else {
            continue;
        };
        if let Some(map) = parse_tool_content(content) {
            if map.contains_key(HANDOFF_TARGET_KEY) {
                return Some(map);
            }
        }
    }
    None
}

/// Python `json.loads(content)` 加 `ast.literal_eval(content)` 兜底：先按严格
/// JSON 解析，失败再用既有的 Python 字面量归一（§7 项 11 指定的复用点）重试。
fn parse_tool_content(content: &str) -> Option<Map<String, Value>> {
    if let Ok(parsed) = serde_json::from_str::<Value>(content) {
        return parsed.as_object().cloned();
    }
    let normalized = crate::single_agent::ability::normalize_python_like_json(content);
    serde_json::from_str::<Value>(&normalized)
        .ok()?
        .as_object()
        .cloned()
}

/// Python `payload.get(KEY) or None`（差异 1：非字符串落回 `None`）。
fn optional_string(payload: &Map<String, Value>, key: &str) -> Option<String> {
    payload
        .get(key)
        .and_then(Value::as_str)
        .filter(|value| !value.is_empty())
        .map(str::to_string)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::HashMap;

    use serde_json::json;

    use crate::session::SessionApi;

    /// 造一个 agent 会话并把 `context` 状态写进去（Python 用例里的 `_FakeSession`
    /// 在 Rust 侧用真 `Session` 的全局状态位替代）。
    fn session_with_context(context: Value) -> Session {
        let session = Session::new(None);
        let mut state = HashMap::new();
        state.insert("context".to_string(), context);
        session.update_state(&state).expect("update_state");
        session
    }

    /// `context` 状态里一条 `messages` 记录的形态（Python 的 `_FakeMsg`）。
    fn messages(messages: Value) -> Value {
        json!({ DEFAULT_CONTEXT_ID: { "messages": messages, "offload_messages": {} } })
    }

    // ---- 1. HandoffSignal（Python `TestHandoffSignal`）----

    /// Python `test_target_stored`.
    #[test]
    fn signal_stores_target() {
        assert_eq!(HandoffSignal::new("agent_b").target, "agent_b");
    }

    /// Python `test_message_defaults_to_none`.
    #[test]
    fn signal_message_defaults_to_none() {
        assert_eq!(HandoffSignal::new("b").message, None);
    }

    /// Python `test_reason_defaults_to_none`.
    #[test]
    fn signal_reason_defaults_to_none() {
        assert_eq!(HandoffSignal::new("b").reason, None);
    }

    /// Python `test_custom_message`.
    #[test]
    fn signal_keeps_a_custom_message() {
        assert_eq!(
            HandoffSignal::new("b").with_message("context").message,
            Some("context".to_string())
        );
    }

    /// Python `test_custom_reason`.
    #[test]
    fn signal_keeps_a_custom_reason() {
        assert_eq!(
            HandoffSignal::new("b").with_reason("needs billing").reason,
            Some("needs billing".to_string())
        );
    }

    /// Python `test_equality_based_on_values`.
    #[test]
    fn signals_with_equal_values_are_equal() {
        let left = HandoffSignal::new("b").with_message("m").with_reason("r");
        let right = HandoffSignal::new("b").with_message("m").with_reason("r");
        assert_eq!(left, right);
    }

    /// Python `test_inequality_different_target`.
    #[test]
    fn signals_differing_in_target_are_not_equal() {
        assert_ne!(HandoffSignal::new("a"), HandoffSignal::new("b"));
    }

    // Python `test_frozen_prevents_target_mutation`：**不移植**（差异 4）。

    // ---- 2. extract_handoff_signal（Python `TestExtractHandoffSignal`）----

    /// Python `test_direct_dict_with_target`.
    #[test]
    fn direct_dict_with_target_yields_a_signal() {
        let signal =
            extract_handoff_signal(&json!({ HANDOFF_TARGET_KEY: "b" }), None).expect("signal");
        assert_eq!(signal.target, "b");
    }

    /// Python `test_direct_dict_with_reason`.
    #[test]
    fn direct_dict_carries_the_reason() {
        let result = json!({ HANDOFF_TARGET_KEY: "b", HANDOFF_REASON_KEY: "needs billing" });
        assert_eq!(
            extract_handoff_signal(&result, None)
                .expect("signal")
                .reason,
            Some("needs billing".to_string())
        );
    }

    /// Python `test_direct_dict_with_message`.
    #[test]
    fn direct_dict_carries_the_message() {
        let result = json!({ HANDOFF_TARGET_KEY: "b", HANDOFF_MESSAGE_KEY: "carry this" });
        assert_eq!(
            extract_handoff_signal(&result, None)
                .expect("signal")
                .message,
            Some("carry this".to_string())
        );
    }

    /// Python `test_nested_under_output_key`.
    #[test]
    fn nested_under_output_is_found() {
        let result = json!({ "output": { HANDOFF_TARGET_KEY: "c", HANDOFF_MESSAGE_KEY: "ctx" } });
        let signal = extract_handoff_signal(&result, None).expect("signal");
        assert_eq!(signal.target, "c");
        assert_eq!(signal.message, Some("ctx".to_string()));
    }

    /// Python `test_nested_under_result_key`.
    #[test]
    fn nested_under_result_is_found() {
        let result = json!({ "result": { HANDOFF_TARGET_KEY: "d" } });
        assert_eq!(
            extract_handoff_signal(&result, None)
                .expect("signal")
                .target,
            "d"
        );
    }

    /// Python `test_nested_under_content_key`.
    #[test]
    fn nested_under_content_is_found() {
        let result = json!({ "content": { HANDOFF_TARGET_KEY: "e" } });
        assert_eq!(
            extract_handoff_signal(&result, None)
                .expect("signal")
                .target,
            "e"
        );
    }

    /// Python `test_no_handoff_key_returns_none`.
    #[test]
    fn result_without_handoff_key_returns_none() {
        assert!(extract_handoff_signal(&json!({ "result_type": "answer" }), None).is_none());
    }

    /// Python `test_empty_dict_returns_none`.
    #[test]
    fn empty_dict_returns_none() {
        assert!(extract_handoff_signal(&json!({}), None).is_none());
    }

    /// Python `test_none_input_returns_none`（Python `None` → `Value::Null`）。
    #[test]
    fn null_input_returns_none() {
        assert!(extract_handoff_signal(&Value::Null, None).is_none());
    }

    /// Python `test_string_input_returns_none`.
    #[test]
    fn string_input_returns_none() {
        assert!(extract_handoff_signal(&json!("plain string"), None).is_none());
    }

    /// Python `test_list_input_returns_none`.
    #[test]
    fn list_input_returns_none() {
        assert!(extract_handoff_signal(&json!([{ HANDOFF_TARGET_KEY: "b" }]), None).is_none());
    }

    /// Python `test_int_input_returns_none`.
    #[test]
    fn int_input_returns_none() {
        assert!(extract_handoff_signal(&json!(42), None).is_none());
    }

    /// Python `test_empty_target_string_returns_none`.
    #[test]
    fn empty_target_returns_none() {
        assert!(extract_handoff_signal(&json!({ HANDOFF_TARGET_KEY: "" }), None).is_none());
    }

    /// Python `test_non_string_target_int_returns_none`.
    #[test]
    fn integer_target_returns_none() {
        assert!(extract_handoff_signal(&json!({ HANDOFF_TARGET_KEY: 123 }), None).is_none());
    }

    /// Python `test_non_string_target_none_returns_none`.
    #[test]
    fn null_target_returns_none() {
        assert!(extract_handoff_signal(&json!({ HANDOFF_TARGET_KEY: null }), None).is_none());
    }

    /// Python `test_non_string_target_list_returns_none`.
    #[test]
    fn list_target_returns_none() {
        assert!(extract_handoff_signal(&json!({ HANDOFF_TARGET_KEY: ["agent"] }), None).is_none());
    }

    /// Python `test_message_none_when_key_absent`.
    #[test]
    fn message_is_none_when_key_absent() {
        let signal =
            extract_handoff_signal(&json!({ HANDOFF_TARGET_KEY: "b" }), None).expect("signal");
        assert_eq!(signal.message, None);
    }

    /// Python `test_reason_none_when_key_absent`.
    #[test]
    fn reason_is_none_when_key_absent() {
        let signal =
            extract_handoff_signal(&json!({ HANDOFF_TARGET_KEY: "b" }), None).expect("signal");
        assert_eq!(signal.reason, None);
    }

    /// Python `test_message_none_when_empty_string`.
    #[test]
    fn message_is_none_when_empty_string() {
        let result = json!({ HANDOFF_TARGET_KEY: "b", HANDOFF_MESSAGE_KEY: "" });
        assert_eq!(
            extract_handoff_signal(&result, None)
                .expect("signal")
                .message,
            None
        );
    }

    /// Python `test_reason_none_when_empty_string`.
    #[test]
    fn reason_is_none_when_empty_string() {
        let result = json!({ HANDOFF_TARGET_KEY: "b", HANDOFF_REASON_KEY: "" });
        assert_eq!(
            extract_handoff_signal(&result, None)
                .expect("signal")
                .reason,
            None
        );
    }

    /// Python `test_all_fields_populated`.
    #[test]
    fn all_fields_are_populated() {
        let result = json!({
            HANDOFF_TARGET_KEY: "agent_x",
            HANDOFF_MESSAGE_KEY: "context data",
            HANDOFF_REASON_KEY: "specialist needed",
        });
        let signal = extract_handoff_signal(&result, None).expect("signal");
        assert_eq!(signal.target, "agent_x");
        assert_eq!(signal.message, Some("context data".to_string()));
        assert_eq!(signal.reason, Some("specialist needed".to_string()));
    }

    /// Python `test_direct_key_takes_priority_over_nested`.
    #[test]
    fn direct_key_takes_priority_over_nested() {
        let result = json!({
            HANDOFF_TARGET_KEY: "direct_agent",
            "output": { HANDOFF_TARGET_KEY: "nested_agent" },
        });
        assert_eq!(
            extract_handoff_signal(&result, None)
                .expect("signal")
                .target,
            "direct_agent"
        );
    }

    /// Python `test_nested_output_non_dict_ignored`.
    #[test]
    fn non_dict_output_is_ignored() {
        assert!(extract_handoff_signal(&json!({ "output": "not a dict" }), None).is_none());
    }

    /// Python `test_nested_result_non_dict_ignored`.
    #[test]
    fn non_dict_result_is_ignored() {
        assert!(extract_handoff_signal(&json!({ "result": 42 }), None).is_none());
    }

    /// Python `test_nested_content_non_dict_ignored`.
    #[test]
    fn non_dict_content_is_ignored() {
        assert!(extract_handoff_signal(&json!({ "content": ["list"] }), None).is_none());
    }

    /// Python `test_constant_target_key_value`.
    #[test]
    fn target_key_is_the_sentinel() {
        assert_eq!(HANDOFF_TARGET_KEY, "__handoff_to__");
    }

    /// Python `test_constant_message_key_value`.
    #[test]
    fn message_key_is_the_sentinel() {
        assert_eq!(HANDOFF_MESSAGE_KEY, "__handoff_message__");
    }

    /// Python `test_constant_reason_key_value`.
    #[test]
    fn reason_key_is_the_sentinel() {
        assert_eq!(HANDOFF_REASON_KEY, "__handoff_reason__");
    }

    // ---- 3. 会话回查（Python `TestFindHandoffFromSession`）----

    /// Python `test_finds_json_handoff_from_tool_message`.
    #[test]
    fn finds_json_handoff_from_a_tool_message() {
        let context = messages(json!([
            { "role": "user", "content": "I need help" },
            {
                "role": "tool",
                "content": "{\"__handoff_to__\": \"billing_agent\", \
                            \"__handoff_reason__\": \"billing question\"}",
            },
        ]));
        let payload = find_handoff_in_context(&context).expect("payload");
        assert_eq!(payload[HANDOFF_TARGET_KEY], json!("billing_agent"));
        assert_eq!(payload[HANDOFF_REASON_KEY], json!("billing question"));
    }

    /// Python `test_finds_handoff_from_python_dict_repr`：`json.loads` 失败后的
    /// `ast.literal_eval` 兜底路径（差异 3，复用 `normalize_python_like_json`）。
    #[test]
    fn finds_handoff_from_a_python_dict_repr() {
        let context = messages(json!([{
            "role": "tool",
            "content": "{'__handoff_to__': 'tech_agent', '__handoff_message__': 'escalate'}",
        }]));
        let payload = find_handoff_in_context(&context).expect("payload");
        assert_eq!(payload[HANDOFF_TARGET_KEY], json!("tech_agent"));
        assert_eq!(payload[HANDOFF_MESSAGE_KEY], json!("escalate"));
    }

    /// Python `test_reversed_search_returns_last_handoff`.
    #[test]
    fn reversed_search_returns_the_last_handoff() {
        let context = messages(json!([
            { "role": "tool", "content": "{\"__handoff_to__\": \"first_agent\"}" },
            { "role": "tool", "content": "{\"__handoff_to__\": \"second_agent\"}" },
        ]));
        let payload = find_handoff_in_context(&context).expect("payload");
        assert_eq!(payload[HANDOFF_TARGET_KEY], json!("second_agent"));
    }

    /// Python `test_non_tool_messages_ignored`.
    #[test]
    fn non_tool_messages_are_ignored() {
        let context = messages(json!([
            { "role": "assistant", "content": "{\"__handoff_to__\": \"billing_agent\"}" },
        ]));
        assert!(find_handoff_in_context(&context).is_none());
    }

    /// Python `test_returns_none_when_no_handoff_key`.
    #[test]
    fn tool_message_without_target_key_is_ignored() {
        let context = messages(json!([
            { "role": "tool", "content": "{\"result_type\": \"answer\"}" },
        ]));
        assert!(find_handoff_in_context(&context).is_none());
    }

    /// Python `test_returns_none_for_unparseable_content`.
    #[test]
    fn unparseable_content_is_ignored() {
        let context = messages(json!([{ "role": "tool", "content": "not valid json or python" }]));
        assert!(find_handoff_in_context(&context).is_none());
    }

    /// Python `test_returns_none_when_agent_session_is_none`：Rust 侧是
    /// `Option<&Session>` 的 `None` 分支（见
    /// `session_recovery_is_skipped_without_a_session`）。
    #[test]
    fn session_recovery_is_skipped_without_a_session() {
        let result = json!({ "output": "plain answer" });
        assert!(extract_handoff_signal(&result, None).is_none());
    }

    /// Python `test_returns_none_when_context_state_missing`.
    #[test]
    fn missing_context_state_returns_none() {
        let session = Session::new(None);
        assert!(find_handoff_from_session(&session).is_none());
    }

    /// Python `test_returns_none_when_context_state_not_dict`.
    #[test]
    fn non_dict_context_state_returns_none() {
        let session = session_with_context(json!("not a dict"));
        assert!(find_handoff_from_session(&session).is_none());
    }

    /// Python `test_returns_none_when_no_messages`.
    #[test]
    fn empty_messages_return_none() {
        let context = json!({ DEFAULT_CONTEXT_ID: { "messages": [], "offload_messages": {} } });
        assert!(find_handoff_in_context(&context).is_none());
    }

    /// Python `test_returns_none_when_default_context_key_missing`.
    #[test]
    fn missing_default_context_key_returns_none() {
        assert!(find_handoff_in_context(&json!({})).is_none());
    }

    /// Python `test_empty_tool_content_ignored`.
    #[test]
    fn empty_tool_content_is_ignored() {
        let context = messages(json!([{ "role": "tool", "content": "" }]));
        assert!(find_handoff_in_context(&context).is_none());
    }

    // ---- 4. 带会话的 extract_handoff_signal
    //         （Python `TestExtractHandoffSignalWithSession`）----

    /// Python `test_result_without_handoff_recovered_from_session`.
    #[test]
    fn result_without_handoff_is_recovered_from_the_session() {
        let session = session_with_context(messages(json!([
            { "role": "tool", "content": "{\"__handoff_to__\": \"recovered_agent\"}" },
        ])));
        let signal = extract_handoff_signal(&json!({ "output": "plain answer" }), Some(&session))
            .expect("signal");
        assert_eq!(signal.target, "recovered_agent");
    }

    /// Python `test_result_handoff_takes_priority_over_session`.
    #[test]
    fn result_handoff_takes_priority_over_the_session() {
        let session = session_with_context(messages(json!([
            { "role": "tool", "content": "{\"__handoff_to__\": \"session_agent\"}" },
        ])));
        let signal = extract_handoff_signal(
            &json!({ HANDOFF_TARGET_KEY: "result_agent" }),
            Some(&session),
        )
        .expect("signal");
        assert_eq!(signal.target, "result_agent");
    }

    /// Python `test_no_handoff_in_result_or_session_returns_none`.
    #[test]
    fn no_handoff_in_result_or_session_returns_none() {
        let session = session_with_context(messages(json!([
            { "role": "tool", "content": "{\"result_type\": \"answer\"}" },
        ])));
        assert!(extract_handoff_signal(&json!({ "output": "hello" }), Some(&session)).is_none());
    }

    /// Python `test_none_agent_session_falls_back_to_result_only`.
    #[test]
    fn without_a_session_only_the_result_is_searched() {
        let signal = extract_handoff_signal(&json!({ HANDOFF_TARGET_KEY: "direct_agent" }), None)
            .expect("signal");
        assert_eq!(signal.target, "direct_agent");
    }

    /// Python `test_session_recovery_supplies_optional_fields`.
    #[test]
    fn session_recovery_supplies_optional_fields() {
        let session = session_with_context(messages(json!([{
            "role": "tool",
            "content": "{\"__handoff_to__\": \"specialist\", \
                        \"__handoff_message__\": \"urgent\", \
                        \"__handoff_reason__\": \"complex issue\"}",
        }])));
        let signal = extract_handoff_signal(&json!({ "output": "ignored" }), Some(&session))
            .expect("signal");
        assert_eq!(signal.target, "specialist");
        assert_eq!(signal.message, Some("urgent".to_string()));
        assert_eq!(signal.reason, Some("complex issue".to_string()));
    }

    /// Rust 原生（差异 1 的旁证）：非字符串的 `message` / `reason` 落回 `None`，
    /// Python 会原样塞进字段。
    #[test]
    fn non_string_optional_fields_fall_back_to_none() {
        let result = json!({
            HANDOFF_TARGET_KEY: "b",
            HANDOFF_MESSAGE_KEY: 42,
            HANDOFF_REASON_KEY: ["list"],
        });
        let signal = extract_handoff_signal(&result, None).expect("signal");
        assert_eq!(signal.message, None);
        assert_eq!(signal.reason, None);
    }
}
