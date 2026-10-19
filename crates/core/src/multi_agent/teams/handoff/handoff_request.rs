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
//!    （`ContainerAgent`）落地为 [`HandoffRequest::to_wire`] /
//!    [`HandoffRequest::from_wire`] 一对显式方法（不是派生），见下。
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
//! # M18 集成备忘（消息总线只有 `Value`）——M18 已落地
//!
//! `MessageBus` 只搬 `Value`，`HandoffRequest` 也带不了 `Arc<TeamSession>`
//! 过线；于是 M18 在投递侧把会话摊成 `session_id` 字符串、在接收侧用
//! `TeamRuntime::get_team_session(Some(sid))` 把它查回来，故 **`session_id`
//! 属性是线格式的锚点**。落地形态是 [`HandoffRequest::to_wire`] /
//! [`HandoffRequest::wire_session_id`] / [`HandoffRequest::from_wire`] 三件套：
//!
//! ```text
//! { "input_message": <Value>, "history": [<dict>…], "session_id": "<sid>" }
//! ```
//!
//! 与 Python 的差异：Python 的 `HandoffTeam` 把**对象本身**经内存消息总线递给
//! 容器（`publish(HandoffRequest(...))`），只有"是不是 `HandoffRequest`"这一条
//! 判据（`isinstance`）；Rust 的总线只搬 `Value`，所以判据变成"是不是一个带
//! `input_message` 键的对象"（见 [`HandoffRequest::from_wire`]），会话那一栏则
//! 从"同进程引用"退化成"字符串锚点 + 查回"，多一层查找失败的可能（查不到就是
//! 无会话，行为同 Python 的 `session=None`）。**线格式是 Rust 侧约定，
//! Python 无对应**。
//!
//! 层位：第 4 层（随 `multi_agent.teams.handoff`）。

use std::sync::Arc;

use serde_json::{json, Map, Value};

use crate::session::TeamSession;

/// 线格式里的会话锚点键（M18 约定，Python 无对应——Python 直接把对象递过线）。
const WIRE_SESSION_ID_KEY: &str = "session_id";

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

    /// 摊成总线上搬运的线格式（见模块文档的 M18 备忘）：`input_message` /
    /// `history` 原样，`session` 栏摊成 `session_id` 锚点（无会话时空串）。
    pub fn to_wire(&self) -> Value {
        json!({
            "input_message": self.input_message,
            "history": self.history.iter().cloned().map(Value::Object).collect::<Vec<_>>(),
            WIRE_SESSION_ID_KEY: self.session_id(),
        })
    }

    /// 从线格式里取会话锚点：接收侧拿它 [查回会话](Self::with_session)。
    /// 无键、非串或空串都算"无会话"。
    pub fn wire_session_id(value: &Value) -> Option<&str> {
        value
            .get(WIRE_SESSION_ID_KEY)?
            .as_str()
            .filter(|session_id| !session_id.is_empty())
    }

    /// 反解线格式；**不是线格式**（非对象，或缺 `input_message` 键）→ `None`
    /// ——即 Python `isinstance(inputs, HandoffRequest)` 判据的 Rust 对应物。
    ///
    /// `session` 栏留空，由调用方拿 [`Self::wire_session_id`] 查回后经
    /// [`Self::with_session`] 装上（`from_wire` 本身不碰运行时）。
    pub fn from_wire(value: &Value) -> Option<Self> {
        let map = value.as_object()?;
        let input_message = map.get("input_message")?.clone();
        let history = map
            .get("history")
            .and_then(Value::as_array)
            .map(|hops| hops.iter().filter_map(Value::as_object).cloned().collect())
            .unwrap_or_default();
        Some(Self {
            input_message,
            history,
            session: None,
        })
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

    // ---- 4. 线格式（M18 新增，Python 无对应）----

    /// 线格式摊平：载荷与历史原样，会话栏摊成锚点串。
    #[test]
    fn wire_flattens_the_payload_history_and_session_anchor() {
        let hop = json!({ "agent": "a", "output": { "ok": true } })
            .as_object()
            .unwrap()
            .clone();
        let req = HandoffRequest::new(json!({ "query": "2+2" }))
            .with_history(vec![hop.clone()])
            .with_session(team_session("sid-wire"));

        let wire = req.to_wire();
        assert_eq!(wire["input_message"], json!({ "query": "2+2" }));
        assert_eq!(wire["history"], json!([hop]));
        assert_eq!(wire["session_id"], json!("sid-wire"));
    }

    /// 无会话时锚点是空串，且 `wire_session_id` 视为"没有会话"。
    #[test]
    fn wire_without_a_session_carries_an_empty_anchor() {
        let wire = HandoffRequest::new(json!("x")).to_wire();
        assert_eq!(wire["session_id"], json!(""));
        assert_eq!(HandoffRequest::wire_session_id(&wire), None);
    }

    /// 收侧反解：载荷与历史回来了，会话栏留空等查回后装上
    /// （Python 直递对象，故无此往返）。
    #[test]
    fn wire_round_trip_restores_the_payload_and_history() {
        let hop = json!({ "agent": "a", "output": 1 })
            .as_object()
            .unwrap()
            .clone();
        let req = HandoffRequest::new(json!("hello"))
            .with_history(vec![hop.clone()])
            .with_session(team_session("sid-round"));

        let wire = req.to_wire();
        assert_eq!(HandoffRequest::wire_session_id(&wire), Some("sid-round"));

        let restored = HandoffRequest::from_wire(&wire).expect("wire 形态可反解");
        assert_eq!(restored.input_message, json!("hello"));
        assert_eq!(restored.history, vec![hop]);
        assert!(restored.session.is_none(), "会话要由调用方查回后装上");
        assert_eq!(
            restored
                .with_session(team_session("sid-round"))
                .session_id(),
            "sid-round"
        );
    }

    /// 反解判据（Python `isinstance(inputs, HandoffRequest)` 的对应物）：没
    /// `input_message` 键的对象、以及非对象（Python 用例里容器直接收到的裸
    /// 输入）都不是线格式。
    #[test]
    fn a_value_that_is_not_wire_shaped_is_not_a_request() {
        assert!(HandoffRequest::from_wire(&json!({ "query": "2+2" })).is_none());
        assert!(HandoffRequest::from_wire(&json!("hello")).is_none());
        assert!(HandoffRequest::from_wire(&json!({ "history": [] })).is_none());
    }

    /// `input_message` 为 `null` 仍是合法线格式（键在就算），历史缺失/畸形
    /// 则退化成空（Python 侧 `history` 必有默认值，等价）。
    #[test]
    fn wire_decoding_tolerates_a_null_payload_and_a_broken_history() {
        let restored = HandoffRequest::from_wire(&json!({ "input_message": Value::Null }))
            .expect("键在即算线格式");
        assert_eq!(restored.input_message, Value::Null);
        assert!(restored.history.is_empty());

        let restored =
            HandoffRequest::from_wire(&json!({ "input_message": "x", "history": "not-a-list" }))
                .expect("历史畸形不影响反解");
        assert!(restored.history.is_empty());

        // 数组里的非对象条目被跳过，剩下的照常收下。
        let restored = HandoffRequest::from_wire(
            &json!({ "input_message": "x", "history": ["junk", { "agent": "a" }] }),
        )
        .expect("逐条过滤");
        assert_eq!(restored.history.len(), 1);
    }
}
