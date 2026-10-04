//! `HandoffRequest` — 容器 agent 之间投递的内部驱动消息（M15）。
//!
//! 移植 Python `openjiuwen.core.multi_agent.teams.handoff.handoff_request`
//! （`handoff_request.py`，28 行）：`HandoffTeam` 往 `container_{agent_id}` 主题
//! 上投递的驱动消息，外加一个从会话派生的 `session_id` 属性。
//!
//! | Python | Rust | 说明 |
//! |---|---|---|
//! | `HandoffRequest(input_message, history=[], session=None)` | [`HandoffRequest`] | 三字段结构体 |
//! | `input_message: Any` | `Value` | 跨进程边界的通用载荷 |
//! | `history: List[dict]` | `Vec<Map<String, Value>>` | 逐层 dict 对齐 |
//! | `session: Optional[Session]` | `Option<Arc<TeamSession>>` | 见差异 2 |
//! | `session_id` property | [`HandoffRequest::session_id`] | 无会话时 `""` |
//!
//! # 与 Python 的差异
//!
//! 1. **不派生 serde**：Python 的 dataclass 也带不住 `session` 对象（它本身
//!    不可序列化），故两侧都只是**进程内**的载具。跨消息总线的线格式在 M18
//!    （`ContainerAgent`）落地，见下。
//! 2. **`session` 用 `Arc<TeamSession>`**：Python 存的是引用，Rust 用共享所有
//!    权（`Arc`），`test_custom_session_stored` 的 `is` 断言相应改写为
//!    `Arc::ptr_eq`。
//! 3. **mock 观测类断言改写**：Python 用 `MagicMock` 数 `get_session_id` 的调用
//!    次数、断言返回类型（`test_session_id_calls_get_session_id_once` /
//!    `test_session_id_is_string_type`）；Rust 侧前者不可观测、后者是编译期
//!    事实，故分别改写为"每次调用都读穿到会话"与显式类型标注断言。
//! 4. **`Debug` 手写**：`TeamSession` 没有（也不需要）派生 `Debug`，故
//!    [`HandoffRequest`] 的 `Debug` 是手写的——会话那一栏只打 id，不打内部结构。
//!
//! # M18 集成备忘（消息总线只有 `Value`）
//!
//! `MessageBus` 只搬 `Value`，`HandoffRequest` 也带不了 `Arc<TeamSession>`
//! 过线；M18 在投递侧把会话摊成 `session_id` 字符串、在接收侧用
//! `TeamRuntime::get_team_session(Some(sid))` 把它查回来，故 **`session_id`
//! 属性是线格式的锚点**（本里程碑先把它与 Python 逐字对齐）。
//!
//! 层位：第 4 层（随 `multi_agent.teams.handoff`）。

use std::sync::Arc;

use serde_json::{Map, Value};

use crate::session::TeamSession;

/// `HandoffTeam` 投给下一个 agent 的驱动消息（Python `HandoffRequest`）。
#[derive(Clone)]
pub struct HandoffRequest {
    /// 下一跳的输入（用户输入或中间结果）。
    pub input_message: Value,
    /// 跨跳累积的转手历史（每条是一个字典）。
    pub history: Vec<Map<String, Value>>,
    /// 用于流式 I/O 的团队会话；单元测试场景下为 `None`。
    pub session: Option<Arc<TeamSession>>,
}

impl HandoffRequest {
    /// Python `HandoffRequest(input_message=...)`：`history` 空、`session` 无。
    pub fn new(input_message: Value) -> Self {
        Self {
            input_message,
            history: Vec::new(),
            session: None,
        }
    }

    /// 三字段全给（Python 关键字构造的等价形态）。
    pub fn with_parts(
        input_message: Value,
        history: Vec<Map<String, Value>>,
        session: Option<Arc<TeamSession>>,
    ) -> Self {
        Self {
            input_message,
            history,
            session,
        }
    }

    pub fn with_history(mut self, history: Vec<Map<String, Value>>) -> Self {
        self.history = history;
        self
    }

    pub fn with_session(mut self, session: Arc<TeamSession>) -> Self {
        self.session = Some(session);
        self
    }

    /// Python `session_id` 属性：从挂着的会话派生；没有会话时给空串。
    pub fn session_id(&self) -> String {
        match &self.session {
            Some(session) => session.get_session_id().to_string(),
            None => String::new(),
        }
    }
}

/// 差异 4：`TeamSession` 未派生 `Debug`，故手写——会话栏只打 id。
impl std::fmt::Debug for HandoffRequest {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("HandoffRequest")
            .field("input_message", &self.input_message)
            .field("history", &self.history)
            .field(
                "session",
                &self
                    .session
                    .as_ref()
                    .map(|session| session.get_session_id()),
            )
            .finish()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    use crate::multi_agent::schema::TeamCard;
    use crate::multi_agent::teams::utils::make_team_session;

    fn team_session(session_id: &str) -> Arc<TeamSession> {
        let card = TeamCard::new("team_handoff_req", "HandoffReq", "request test team");
        Arc::new(make_team_session(
            &card,
            &json!({ "conversation_id": session_id }),
        ))
    }

    // ---- 1. 构造（Python `TestHandoffRequestConstruction`）----

    /// Python `test_input_message_stored`.
    #[test]
    fn input_message_is_stored() {
        assert_eq!(
            HandoffRequest::new(json!("hello")).input_message,
            json!("hello")
        );
    }

    /// Python `test_dict_input_message_stored`（Python 断言 `is` 同一对象；
    /// Rust 是值类型，按值断言）。
    #[test]
    fn dict_input_message_is_stored() {
        let message = json!({ "query": "what is 2+2" });
        assert_eq!(HandoffRequest::new(message.clone()).input_message, message);
    }

    /// Python `test_default_history_is_empty_list`.
    #[test]
    fn default_history_is_empty() {
        assert!(HandoffRequest::new(json!("x")).history.is_empty());
    }

    /// Python `test_default_session_is_none`.
    #[test]
    fn default_session_is_none() {
        assert!(HandoffRequest::new(json!("x")).session.is_none());
    }

    /// Python `test_custom_history_stored`.
    #[test]
    fn custom_history_is_stored() {
        let history = vec![json!({ "agent": "a", "output": { "ok": true } })
            .as_object()
            .expect("object")
            .clone()];
        let req = HandoffRequest::new(json!("x")).with_history(history.clone());
        assert_eq!(req.history, history);
    }

    /// Python `test_custom_session_stored`（`is` → `Arc::ptr_eq`，差异 2）。
    #[test]
    fn custom_session_is_stored() {
        let session = team_session("req-custom");
        let req = HandoffRequest::new(json!("x")).with_session(session.clone());
        assert!(Arc::ptr_eq(
            req.session.as_ref().expect("session"),
            &session
        ));
    }

    // ---- 2. session_id 属性（Python `TestHandoffRequestSessionId`）----

    /// Python `test_session_id_empty_string_when_no_session`.
    #[test]
    fn session_id_is_empty_without_a_session() {
        assert_eq!(HandoffRequest::new(json!("hello")).session_id(), "");
    }

    /// Python `test_session_id_from_session`.
    #[test]
    fn session_id_comes_from_the_session() {
        let req = HandoffRequest::new(json!("hi")).with_session(team_session("sid-123"));
        assert_eq!(req.session_id(), "sid-123");
    }

    /// Python `test_session_id_calls_get_session_id_once`：观测调用次数在 Rust
    /// 不可行，改写为"两次读到的都是会话当前的 id"（差异 3）。
    #[test]
    fn session_id_reads_through_to_the_session_every_time() {
        let session = team_session("abc");
        let req = HandoffRequest::new(json!("hi")).with_session(session.clone());
        assert_eq!(req.session_id(), session.get_session_id());
        assert_eq!(req.session_id(), session.get_session_id());
    }

    /// Python `test_session_id_is_string_type`（Rust 侧是编译期事实，显式标注
    /// 以留存断言，差异 3）。
    #[test]
    fn session_id_is_a_string() {
        let req = HandoffRequest::new(json!("x"));
        let sid: String = req.session_id();
        assert_eq!(sid, "");
    }

    /// Python `test_session_id_changes_with_session`.
    #[test]
    fn session_id_follows_a_different_session() {
        let req = HandoffRequest::new(json!("x")).with_session(team_session("new-id"));
        assert_eq!(req.session_id(), "new-id");
    }

    // ---- 3. history 的实例隔离（Python `TestHandoffRequestHistoryIsolation`）----

    /// Python `test_default_history_not_shared_across_instances`.
    #[test]
    fn default_history_is_not_shared_across_instances() {
        let mut req1 = HandoffRequest::new(json!("a"));
        let req2 = HandoffRequest::new(json!("b"));
        req1.history.push(
            json!({ "agent": "x", "output": {} })
                .as_object()
                .unwrap()
                .clone(),
        );
        assert!(req2.history.is_empty());
    }

    /// Python `test_history_mutability`.
    #[test]
    fn history_is_mutable() {
        let mut req = HandoffRequest::new(json!("x"));
        req.history.push(
            json!({ "agent": "a", "output": {} })
                .as_object()
                .unwrap()
                .clone(),
        );
        assert_eq!(req.history.len(), 1);
    }

    /// Python `test_history_length_matches_supplied`.
    #[test]
    fn history_length_matches_the_supplied_list() {
        let history = (0..5)
            .map(|i| {
                json!({ "agent": format!("agent_{i}"), "output": {} })
                    .as_object()
                    .unwrap()
                    .clone()
            })
            .collect::<Vec<_>>();
        let req = HandoffRequest::new(json!("x")).with_history(history);
        assert_eq!(req.history.len(), 5);
    }
}
