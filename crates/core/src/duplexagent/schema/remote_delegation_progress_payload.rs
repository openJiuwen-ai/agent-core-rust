//! Remote (A2A) delegation progress payload + event metadata helpers.
//!
//! Mirrors Java `RemoteDelegationProgressPayload` (1:1 file mirror). A
//! progress notification from a remote delegated agent is folded into a
//! synthetic `InputEvent` (query text + metadata) so the host ReAct loop can
//! resume the delegation. The query-text SPI it consumes lives in the sibling
//! [`super::remote_delegation_progress_query_formatter`].

use serde::{Deserialize, Serialize};
use serde_json::{Map, Value};

use crate::controller::schema::event::{Event, InputEvent};
use crate::controller::task::Task;

use super::in_flight_delegation_keys::InFlightDelegationKeys;
use super::remote_delegation_progress_query_formatter::RemoteDelegationProgressQueryFormatter;

/// Snapshot of a remote delegation progress notification - mirrors Java
/// `RemoteDelegationProgressPayload`. `sa_session_id` and `stage` are required
/// (java builder validates non-blank).
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct RemoteDelegationProgressPayload {
    pub sa_session_id: String,
    pub stage: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub message: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub tool_name: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub mcp_task_id: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub correlation_id: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub a2a_task_id: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub call_id: Option<String>,
}

impl RemoteDelegationProgressPayload {
    // STAGE_* 单一真源在 `common::remote_delegation_stage_keys`，此处为别名
    // （duplexagent 内部与 a2a server 面的 `::STAGE_*` 调用零改动）。
    pub const STAGE_WORKING: &'static str =
        crate::common::remote_delegation_stage_keys::STAGE_WORKING;
    pub const STAGE_INPUT_REQUIRED: &'static str =
        crate::common::remote_delegation_stage_keys::STAGE_INPUT_REQUIRED;
    pub const STAGE_COMPLETED: &'static str =
        crate::common::remote_delegation_stage_keys::STAGE_COMPLETED;
    pub const STAGE_CANCELLED: &'static str =
        crate::common::remote_delegation_stage_keys::STAGE_CANCELLED;
    pub const STAGE_FAILED: &'static str =
        crate::common::remote_delegation_stage_keys::STAGE_FAILED;
    pub const SYNTHETIC_USER_QUERY_PREFIX: &'static str = "远程委派进度通知：";

    pub fn new(sa_session_id: impl Into<String>, stage: impl Into<String>) -> Self {
        Self {
            sa_session_id: sa_session_id.into(),
            stage: stage.into(),
            ..Default::default()
        }
    }

    pub fn with_message(mut self, v: impl Into<String>) -> Self {
        self.message = Some(v.into());
        self
    }
    pub fn with_tool_name(mut self, v: impl Into<String>) -> Self {
        self.tool_name = Some(v.into());
        self
    }
    pub fn with_mcp_task_id(mut self, v: impl Into<String>) -> Self {
        self.mcp_task_id = Some(v.into());
        self
    }
    pub fn with_correlation_id(mut self, v: impl Into<String>) -> Self {
        self.correlation_id = Some(v.into());
        self
    }
    pub fn with_a2a_task_id(mut self, v: impl Into<String>) -> Self {
        self.a2a_task_id = Some(v.into());
        self
    }
    pub fn with_call_id(mut self, v: impl Into<String>) -> Self {
        self.call_id = Some(v.into());
        self
    }

    pub fn is_input_required(&self) -> bool {
        self.stage.eq_ignore_ascii_case(Self::STAGE_INPUT_REQUIRED)
    }
    pub fn is_terminal(&self) -> bool {
        self.stage.eq_ignore_ascii_case(Self::STAGE_COMPLETED)
            || self.stage.eq_ignore_ascii_case(Self::STAGE_CANCELLED)
            || self.stage.eq_ignore_ascii_case(Self::STAGE_FAILED)
    }
    pub fn is_mcp_task_progress(&self) -> bool {
        self.mcp_task_id
            .as_deref()
            .map(|s| !s.trim().is_empty())
            .unwrap_or(false)
    }

    /// Insertion-ordered progress map; `message` null-coerces to `""`,
    /// optional fields included only when non-null - mirrors Java `toProgressMap`.
    pub fn to_progress_map(&self) -> Map<String, Value> {
        let mut m = Map::new();
        m.insert(
            "sessionId".into(),
            Value::String(self.sa_session_id.clone()),
        );
        m.insert("stage".into(), Value::String(self.stage.clone()));
        m.insert(
            "message".into(),
            Value::String(self.message.clone().unwrap_or_default()),
        );
        // Java only null-checks these fields (`if (toolName != null)`): an
        // empty-string value is put on the wire too. Rust mirrors that — no
        // blank filtering here (Option::None is the only absent case).
        if let Some(v) = self.tool_name.as_deref() {
            m.insert("source_agent".into(), Value::String(v.to_string()));
        }
        if let Some(v) = self.mcp_task_id.as_deref() {
            m.insert("mcp_task_id".into(), Value::String(v.to_string()));
        }
        if let Some(v) = self.correlation_id.as_deref() {
            m.insert("correlation_id".into(), Value::String(v.to_string()));
        }
        if let Some(v) = self.a2a_task_id.as_deref() {
            m.insert("a2a_task_id".into(), Value::String(v.to_string()));
        }
        if let Some(v) = self.call_id.as_deref() {
            m.insert("call_id".into(), Value::String(v.to_string()));
        }
        m
    }

    /// Parse from a progress map; returns `None` unless `sessionId` and `stage`
    /// are both present - mirrors Java `fromProgressMap`. Session id is read
    /// from BBP `sessionId` first, then rust `sa_session_id` (dual-key, mirrors
    /// `McpAsyncTaskProgressPayload.resolve_sa_session_id`).
    pub fn from_progress_map(raw: &Value) -> Option<Self> {
        let map = raw.as_object()?;
        let sa_session_id = string_or_none(map.get("sessionId"))
            .or_else(|| string_or_none(map.get("sa_session_id")))?;
        let stage = string_or_none(map.get("stage"))?;
        Some(Self {
            sa_session_id,
            stage,
            message: string_or_none(map.get("message")).or_else(|| Some(String::new())),
            tool_name: string_or_none(map.get("source_agent")),
            mcp_task_id: string_or_none(map.get("mcp_task_id")),
            correlation_id: string_or_none(map.get("correlation_id")),
            a2a_task_id: string_or_none(map.get("a2a_task_id")),
            call_id: string_or_none(map.get("call_id")),
        })
    }

    pub fn is_remote_delegation_progress_query(query: &str) -> bool {
        query.starts_with(Self::SYNTHETIC_USER_QUERY_PREFIX)
    }

    /// Build the synthetic user query text - mirrors Java `buildSyntheticUserQuery`.
    pub fn build_synthetic_user_query(payload: Option<&RemoteDelegationProgressPayload>) -> String {
        let payload = match payload {
            Some(p) => p,
            None => return String::new(),
        };
        // Java DEFAULT: null checks only — an empty-string tool_name /
        // mcp_task_id is used verbatim (not replaced by the fallback).
        let agent = payload
            .tool_name
            .as_deref()
            .unwrap_or("remote-agent");
        let body = payload
            .message
            .as_deref()
            .filter(|m| !m.trim().is_empty())
            .map(|m| m.trim().to_string())
            .unwrap_or_else(|| "（无正文）".to_string());
        let mcp = payload.mcp_task_id.as_deref().unwrap_or("?");
        format!(
            "{}{}，stage={}，mcp_task_id={}。\n通知正文：\n{}",
            Self::SYNTHETIC_USER_QUERY_PREFIX,
            agent,
            payload.stage,
            mcp,
            body
        )
    }

    /// Build an `InputEvent` carrying the synthetic query + progress metadata
    /// - mirrors Java `toInputEvent` (uses the default query formatter).
    pub fn to_input_event(payload: &RemoteDelegationProgressPayload) -> InputEvent {
        Self::to_input_event_with_formatter(payload, None)
    }

    /// Build an `InputEvent` with an explicit query formatter - mirrors Java
    /// `toInputEvent(payload, queryFormatter)`. `None` falls back to the default
    /// formatter (Java `RemoteDelegationProgressQueryFormatter.DEFAULT`).
    pub fn to_input_event_with_formatter(
        payload: &RemoteDelegationProgressPayload,
        query_formatter: Option<&dyn RemoteDelegationProgressQueryFormatter>,
    ) -> InputEvent {
        let query = match query_formatter {
            Some(f) => f.format(payload),
            None => Self::build_synthetic_user_query(Some(payload)),
        };
        let mut event = InputEvent::from_text(&query);
        let mut meta = metadata_map_owned(&event.base.metadata);
        meta.insert(
            InFlightDelegationKeys::METADATA_EVENT_REMOTE_DELEGATION_PROGRESS.to_string(),
            Value::Bool(true),
        );
        meta.insert(
            InFlightDelegationKeys::METADATA_EVENT_PROGRESS_STAGE.to_string(),
            Value::String(payload.stage.clone()),
        );
        // Java null-checks only: empty-string optional fields are put too.
        for (key, val) in [
            (
                InFlightDelegationKeys::METADATA_EVENT_MCP_TASK_ID,
                &payload.mcp_task_id,
            ),
            (
                InFlightDelegationKeys::METADATA_EVENT_CORRELATION_ID,
                &payload.correlation_id,
            ),
            (
                InFlightDelegationKeys::METADATA_EVENT_TOOL_NAME,
                &payload.tool_name,
            ),
            (
                InFlightDelegationKeys::METADATA_EVENT_CALL_ID,
                &payload.call_id,
            ),
            (
                InFlightDelegationKeys::METADATA_EVENT_A2A_TASK_ID,
                &payload.a2a_task_id,
            ),
        ] {
            if let Some(v) = val.as_deref() {
                meta.insert(key.to_string(), Value::String(v.to_string()));
            }
        }
        meta.insert(
            InFlightDelegationKeys::METADATA_EVENT_REMOTE_DELEGATION_PAYLOAD.to_string(),
            Value::Object(payload.to_progress_map()),
        );
        event.base.metadata = Some(Value::Object(meta));
        event
    }

    pub fn is_remote_delegation_progress_input(event: &Event) -> bool {
        metadata_bool(
            event.metadata.as_ref(),
            InFlightDelegationKeys::METADATA_EVENT_REMOTE_DELEGATION_PROGRESS,
        )
    }
    pub fn is_remote_delegation_progress_task(task: &Task) -> bool {
        metadata_bool(
            task.metadata.as_ref(),
            InFlightDelegationKeys::METADATA_EVENT_REMOTE_DELEGATION_PROGRESS,
        )
    }

    pub fn read_progress_stage(task: &Task) -> String {
        task.metadata
            .as_ref()
            .and_then(|v| v.as_object())
            .and_then(|m| m.get(InFlightDelegationKeys::METADATA_EVENT_PROGRESS_STAGE))
            .map(value_to_string)
            .unwrap_or_default()
    }

    /// Mirrors Java `readMcpTaskId`: `String.valueOf(value)` — an empty/blank
    /// value stringifies to `""`/whitespace (only `null` yields `None`).
    pub fn read_mcp_task_id(task: &Task) -> Option<String> {
        let map = task.metadata.as_ref()?.as_object()?;
        match map.get(InFlightDelegationKeys::METADATA_EVENT_MCP_TASK_ID) {
            Some(Value::Null) | None => None,
            Some(v) => Some(value_to_string(v)),
        }
    }

    pub fn read_progress_payload(task: &Task) -> Option<RemoteDelegationProgressPayload> {
        let raw = task
            .metadata
            .as_ref()
            .and_then(|v| v.as_object())
            .and_then(|m| {
                m.get(InFlightDelegationKeys::METADATA_EVENT_REMOTE_DELEGATION_PAYLOAD)
            })?;
        Self::from_progress_map(raw)
    }

    /// Copy progress metadata from an event onto a task - mirrors Java
    /// `copyProgressMetadata`. No-op unless `source` is a progress input.
    pub fn copy_progress_metadata(source: &Event, target: &mut Task) {
        if !Self::is_remote_delegation_progress_input(source) {
            return;
        }
        let src = source.metadata.as_ref().and_then(|v| v.as_object());
        let mut meta = metadata_map_owned(&target.metadata);
        meta.insert(
            InFlightDelegationKeys::METADATA_EVENT_REMOTE_DELEGATION_PROGRESS.to_string(),
            Value::Bool(true),
        );
        for key in [
            InFlightDelegationKeys::METADATA_EVENT_PROGRESS_STAGE,
            InFlightDelegationKeys::METADATA_EVENT_MCP_TASK_ID,
            InFlightDelegationKeys::METADATA_EVENT_CORRELATION_ID,
            InFlightDelegationKeys::METADATA_EVENT_TOOL_NAME,
            InFlightDelegationKeys::METADATA_EVENT_CALL_ID,
            InFlightDelegationKeys::METADATA_EVENT_A2A_TASK_ID,
            InFlightDelegationKeys::METADATA_EVENT_REMOTE_DELEGATION_PAYLOAD,
        ] {
            if let Some(v) = src.and_then(|m| m.get(key)) {
                if !v.is_null() {
                    meta.insert(key.to_string(), v.clone());
                }
            }
        }
        target.metadata = some_or_none(meta);
    }
}

fn metadata_map_owned(meta: &Option<Value>) -> Map<String, Value> {
    match meta {
        Some(Value::Object(m)) => m.clone(),
        _ => Map::new(),
    }
}
fn some_or_none(m: Map<String, Value>) -> Option<Value> {
    if m.is_empty() {
        None
    } else {
        Some(Value::Object(m))
    }
}
fn metadata_bool(meta: Option<&Value>, key: &str) -> bool {
    meta.and_then(|v| v.as_object())
        .and_then(|m| m.get(key))
        .and_then(|v| v.as_bool())
        .unwrap_or(false)
}
fn string_or_none(v: Option<&Value>) -> Option<String> {
    let s = match v? {
        Value::String(s) => s.clone(),
        Value::Null => return None,
        other => other.to_string(),
    };
    if s.trim().is_empty() {
        None
    } else {
        Some(s)
    }
}
fn value_to_string(v: &Value) -> String {
    match v {
        Value::String(s) => s.clone(),
        Value::Null => String::new(),
        other => other.to_string(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::controller::schema::event::EventType;

    #[test]
    fn terminal_and_input_required() {
        let mut p = RemoteDelegationProgressPayload::new("sa", "working");
        assert!(!p.is_terminal());
        assert!(!p.is_input_required());
        p.stage = "completed".into();
        assert!(p.is_terminal());
        p.stage = "INPUT_REQUIRED".into();
        assert!(p.is_input_required());
    }

    #[test]
    fn synthetic_query_shape() {
        let p = RemoteDelegationProgressPayload::new("sa", "working").with_mcp_task_id("mcp-1");
        let q = RemoteDelegationProgressPayload::build_synthetic_user_query(Some(&p));
        assert!(q.starts_with("远程委派进度通知：remote-agent，stage=working，mcp_task_id=mcp-1"));
        assert!(q.contains("通知正文：\n（无正文）"));
    }

    #[test]
    fn to_input_event_carries_payload_map() {
        let p = RemoteDelegationProgressPayload::new("sa", "working")
            .with_mcp_task_id("mcp-1")
            .with_tool_name("agent-x");
        let ev = RemoteDelegationProgressPayload::to_input_event(&p);
        assert!(RemoteDelegationProgressPayload::is_remote_delegation_progress_input(&ev.base));
        let meta = ev.base.metadata.as_ref().unwrap().as_object().unwrap();
        assert_eq!(
            meta[InFlightDelegationKeys::METADATA_EVENT_PROGRESS_STAGE],
            "working"
        );
        assert_eq!(
            meta[InFlightDelegationKeys::METADATA_EVENT_MCP_TASK_ID],
            "mcp-1"
        );
        assert!(meta[InFlightDelegationKeys::METADATA_EVENT_REMOTE_DELEGATION_PAYLOAD].is_object());
    }

    #[test]
    fn read_payload_round_trip_via_task() {
        let p = RemoteDelegationProgressPayload::new("sa", "completed")
            .with_mcp_task_id("mcp-9")
            .with_tool_name("agent");
        let ev = RemoteDelegationProgressPayload::to_input_event(&p);
        let mut task = Task::new("s1", "t1", "nav");
        RemoteDelegationProgressPayload::copy_progress_metadata(&ev.base, &mut task);
        assert_eq!(
            RemoteDelegationProgressPayload::read_progress_stage(&task),
            "completed"
        );
        assert_eq!(
            RemoteDelegationProgressPayload::read_mcp_task_id(&task).as_deref(),
            Some("mcp-9")
        );
        let back = RemoteDelegationProgressPayload::read_progress_payload(&task).unwrap();
        assert_eq!(back.sa_session_id, "sa");
        assert_eq!(back.tool_name.as_deref(), Some("agent"));
    }

    #[test]
    fn copy_skips_non_progress() {
        let src = Event::new(EventType::Input);
        let mut task = Task::new("s1", "t1", "nav");
        RemoteDelegationProgressPayload::copy_progress_metadata(&src, &mut task);
        assert!(task.metadata.is_none());
    }

    /// The map writes the Java wire key `sessionId` only (mirrors Java
    /// `toProgressMap`); the parser leniently accepts rust-native serialized
    /// maps carrying `sa_session_id` (serde field name) as a secondary key.
    #[test]
    fn progress_map_dual_key_session_id() {
        let p = RemoteDelegationProgressPayload::new("sa-7", "working").with_mcp_task_id("mcp-1");
        let map = p.to_progress_map();
        assert_eq!(map.get("sessionId"), Some(&Value::String("sa-7".into())));
        assert!(
            !map.contains_key("sa_session_id"),
            "Java toProgressMap writes `sessionId` only"
        );

        // Round-trip via the Java wire key.
        let from_java_key =
            RemoteDelegationProgressPayload::from_progress_map(&Value::Object(map)).unwrap();
        assert_eq!(from_java_key.sa_session_id, "sa-7");

        // Lenient parse of a rust-native serde map (secondary key).
        let mut rust_only = serde_json::Map::new();
        rust_only.insert("sa_session_id".into(), Value::String("sa-8".into()));
        rust_only.insert("stage".into(), Value::String("working".into()));
        let from_rust_key =
            RemoteDelegationProgressPayload::from_progress_map(&Value::Object(rust_only)).unwrap();
        assert_eq!(from_rust_key.sa_session_id, "sa-8");
    }

    /// Mirrors Java `toProgressMap` null-only checks: empty-string optional
    /// fields are put on the wire (only `None` is absent).
    #[test]
    fn progress_map_keeps_empty_string_fields() {
        let p = RemoteDelegationProgressPayload::new("sa-1", "working")
            .with_tool_name("")
            .with_mcp_task_id("")
            .with_correlation_id("")
            .with_a2a_task_id("")
            .with_call_id("");
        let map = p.to_progress_map();
        assert_eq!(map.get("source_agent"), Some(&Value::String("".into())));
        assert_eq!(map.get("mcp_task_id"), Some(&Value::String("".into())));
        assert_eq!(map.get("correlation_id"), Some(&Value::String("".into())));
        assert_eq!(map.get("a2a_task_id"), Some(&Value::String("".into())));
        assert_eq!(map.get("call_id"), Some(&Value::String("".into())));
        assert_eq!(map.get("message"), Some(&Value::String("".into())));
        // Absent optionals stay absent (Java null-check).
        let p2 = RemoteDelegationProgressPayload::new("sa-2", "working");
        let map2 = p2.to_progress_map();
        assert!(map2.get("source_agent").is_none());
        assert!(map2.get("mcp_task_id").is_none());
    }

    /// A custom query formatter is threaded through `to_input_event_with_formatter`
    /// (mirrors Java `toInputEvent(payload, queryFormatter)`); `to_input_event`
    /// with `None` keeps the default query.
    #[test]
    fn to_input_event_with_formatter_threads_custom_query() {
        struct CustomFormatter;
        impl RemoteDelegationProgressQueryFormatter for CustomFormatter {
            fn format(&self, _payload: &RemoteDelegationProgressPayload) -> String {
                "自定义进度：请选择屏幕".to_string()
            }
        }
        let p = RemoteDelegationProgressPayload::new("sa", "input_required");
        let ev = RemoteDelegationProgressPayload::to_input_event_with_formatter(
            &p,
            Some(&CustomFormatter),
        );
        let text = match ev.input_data.first() {
            Some(crate::controller::schema::data_frame::DataFrame::Text { text }) => text.clone(),
            _ => String::new(),
        };
        assert!(
            text.contains("自定义进度"),
            "custom formatter must drive the event query text, got: {text}"
        );
        // Metadata routing still intact.
        assert!(
            RemoteDelegationProgressPayload::is_remote_delegation_progress_input(&ev.base),
            "progress metadata must be stamped regardless of formatter"
        );
    }
}
