//! Background delegation completion: payload, query formatter, and event
//! metadata helpers.
//!
//! Mirrors Java `BackgroundDelegationCompletionPayload`,
//! `BackgroundCompletionQueryFormatter`, `BackgroundCompletionQueryFormatterSource`,
//! and `BackgroundDelegationHandoff`. When a background delegation finishes,
//! a synthetic `InputEvent` is built carrying the tool result + correlation
//! metadata so the host ReAct loop can fold it back in.

use serde::{Deserialize, Serialize};
use serde_json::{Map, Value};

use crate::controller::schema::event::{Event, InputEvent};
use crate::controller::task::Task;

use super::keys::InFlightDelegationKeys;

/// Immutable payload describing a completed background delegation - mirrors
/// Java `BackgroundDelegationCompletionPayload`. `call_id` and `tool_name` are
/// required (java builder validates non-blank).
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct BackgroundDelegationCompletionPayload {
    pub call_id: String,
    pub tool_name: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub user_query: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub host_task_id: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub a2a_task_id: Option<String>,
    #[serde(default)]
    pub tool_result: Value,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub result_type: Option<String>,
    #[serde(default)]
    pub had_placeholder: bool,
}

impl BackgroundDelegationCompletionPayload {
    pub fn new(call_id: impl Into<String>, tool_name: impl Into<String>) -> Self {
        Self {
            call_id: call_id.into(),
            tool_name: tool_name.into(),
            ..Default::default()
        }
    }

    pub fn with_user_query(mut self, v: impl Into<String>) -> Self {
        self.user_query = Some(v.into());
        self
    }
    pub fn with_host_task_id(mut self, v: impl Into<String>) -> Self {
        self.host_task_id = Some(v.into());
        self
    }
    pub fn with_a2a_task_id(mut self, v: impl Into<String>) -> Self {
        self.a2a_task_id = Some(v.into());
        self
    }
    pub fn with_tool_result(mut self, v: Value) -> Self {
        self.tool_result = v;
        self
    }

    /// Insertion-ordered snake_case map; `a2a_task_id` is included only when
    /// non-blank - mirrors Java `toMap`.
    pub fn to_map(&self) -> Map<String, Value> {
        let mut m = Map::new();
        m.insert("call_id".into(), Value::String(self.call_id.clone()));
        m.insert("tool_name".into(), Value::String(self.tool_name.clone()));
        m.insert("user_query".into(), opt_str(&self.user_query));
        m.insert("host_task_id".into(), opt_str(&self.host_task_id));
        if self
            .a2a_task_id
            .as_deref()
            .map(|s| !s.trim().is_empty())
            .unwrap_or(false)
        {
            m.insert("a2a_task_id".into(), Value::String(self.a2a_task_id.clone().unwrap()));
        }
        m.insert("tool_result".into(), self.tool_result.clone());
        m.insert("result_type".into(), opt_str(&self.result_type));
        m.insert("had_placeholder".into(), Value::Bool(self.had_placeholder));
        m
    }

    /// Parse from a map value; returns `None` unless `call_id` and `tool_name`
    /// are both present - mirrors Java `fromMap`.
    pub fn from_map(raw: &Value) -> Option<Self> {
        let map = raw.as_object()?;
        let call_id = string_or_none(map.get("call_id"))?;
        let tool_name = string_or_none(map.get("tool_name"))?;
        Some(Self {
            call_id,
            tool_name,
            user_query: string_or_none(map.get("user_query")),
            host_task_id: string_or_none(map.get("host_task_id")),
            a2a_task_id: string_or_none(map.get("a2a_task_id")),
            tool_result: map.get("tool_result").cloned().unwrap_or(Value::Null),
            result_type: string_or_none(map.get("result_type")),
            had_placeholder: boolean_value(map.get("tool_result").unwrap_or(&Value::Null))
                || boolean_value(map.get("had_placeholder").unwrap_or(&Value::Null)),
        })
    }

    /// Compact the `tool_result` into a single string: for objects, prefer the
    /// `output` then `response` key (non-blank); otherwise stringify - mirrors
    /// Java `formatToolContent`.
    pub fn format_tool_content(payload: Option<&BackgroundDelegationCompletionPayload>) -> String {
        let payload = match payload {
            Some(p) => p,
            None => return String::new(),
        };
        if let Some(map) = payload.tool_result.as_object() {
            for key in ["output", "response"] {
                if let Some(v) = map.get(key) {
                    let s = value_to_string(v);
                    if !s.trim().is_empty() {
                        return s;
                    }
                }
            }
        }
        if payload.tool_result.is_null() {
            String::new()
        } else {
            value_to_string(&payload.tool_result)
        }
    }

    /// Build the synthetic user query using the default formatter - mirrors
    /// Java `buildSyntheticUserQuery`.
    pub fn build_synthetic_user_query(payload: Option<&BackgroundDelegationCompletionPayload>) -> String {
        format_user_query(payload, None)
    }

    /// Build an `InputEvent` carrying the synthetic query (default formatter) +
    /// completion metadata - mirrors Java `toInputEvent(payload)` (single-arg
    /// overload).
    pub fn to_input_event(payload: &BackgroundDelegationCompletionPayload) -> InputEvent {
        Self::to_input_event_with_formatter(payload, None)
    }

    /// Build an `InputEvent` carrying the synthetic query (caller-supplied
    /// formatter, `DefaultBackgroundCompletionQueryFormatter` when `None`) +
    /// completion metadata - mirrors Java `toInputEvent(payload,
    /// queryFormatter)` (two-arg overload).
    pub fn to_input_event_with_formatter(
        payload: &BackgroundDelegationCompletionPayload,
        query_formatter: Option<&dyn BackgroundCompletionQueryFormatter>,
    ) -> InputEvent {
        let query = format_user_query(Some(payload), query_formatter);
        let mut event = InputEvent::from_text(&query);
        let mut meta = metadata_map_owned(&event.base.metadata);
        meta.insert(
            InFlightDelegationKeys::METADATA_EVENT_BACKGROUND_COMPLETION.to_string(),
            Value::Bool(true),
        );
        meta.insert(
            InFlightDelegationKeys::METADATA_EVENT_CALL_ID.to_string(),
            Value::String(payload.call_id.clone()),
        );
        if let Some(host) = payload.host_task_id.as_deref().filter(|s| !s.trim().is_empty()) {
            meta.insert(
                InFlightDelegationKeys::METADATA_EVENT_HOST_TASK_ID.to_string(),
                Value::String(host.to_string()),
            );
        }
        if let Some(a2a) = payload.a2a_task_id.as_deref().filter(|s| !s.trim().is_empty()) {
            meta.insert(
                InFlightDelegationKeys::METADATA_EVENT_DEFERRED_A2A_TASK_ID.to_string(),
                Value::String(a2a.to_string()),
            );
        }
        meta.insert(
            InFlightDelegationKeys::METADATA_EVENT_TOOL_NAME.to_string(),
            Value::String(payload.tool_name.clone()),
        );
        event.base.metadata = Some(Value::Object(meta));
        event
    }

    /// Whether an event carries the background-completion marker - mirrors
    /// Java `isBackgroundCompletionInput`.
    pub fn is_background_completion_input(event: &Event) -> bool {
        metadata_bool(
            event.metadata.as_ref(),
            InFlightDelegationKeys::METADATA_EVENT_BACKGROUND_COMPLETION,
        )
    }

    /// Whether a task carries the background-completion marker - mirrors
    /// Java `isBackgroundCompletionTask`.
    pub fn is_background_completion_task(task: &Task) -> bool {
        metadata_bool(
            task.metadata.as_ref(),
            InFlightDelegationKeys::METADATA_EVENT_BACKGROUND_COMPLETION,
        )
    }

    /// Copy completion metadata from an event onto a task - mirrors Java
    /// `copyCompletionMetadata`. No-op unless `source` is a completion input.
    pub fn copy_completion_metadata(source: &Event, target: &mut Task) {
        if !Self::is_background_completion_input(source) {
            return;
        }
        let src = source.metadata.as_ref().and_then(|v| v.as_object());
        let mut meta = metadata_map_owned(&target.metadata);
        meta.insert(
            InFlightDelegationKeys::METADATA_EVENT_BACKGROUND_COMPLETION.to_string(),
            Value::Bool(true),
        );
        for key in [
            InFlightDelegationKeys::METADATA_EVENT_CALL_ID,
            InFlightDelegationKeys::METADATA_EVENT_HOST_TASK_ID,
            InFlightDelegationKeys::METADATA_EVENT_TOOL_NAME,
            InFlightDelegationKeys::METADATA_EVENT_DEFERRED_A2A_TASK_ID,
        ] {
            if let Some(v) = src.and_then(|m| m.get(key) ) {
                if !v.is_null() {
                    meta.insert(key.to_string(), v.clone());
                }
            }
        }
        target.metadata = some_or_none(meta);
    }
}

/// Formats the synthetic user query for a background completion - mirrors
/// Java `BackgroundCompletionQueryFormatter`.
pub trait BackgroundCompletionQueryFormatter: Send + Sync {
    fn format(&self, payload: Option<&BackgroundDelegationCompletionPayload>) -> String;
}

/// Default formatter - mirrors the Java `DEFAULT` lambda.
pub struct DefaultBackgroundCompletionQueryFormatter;

impl BackgroundCompletionQueryFormatter for DefaultBackgroundCompletionQueryFormatter {
    fn format(&self, payload: Option<&BackgroundDelegationCompletionPayload>) -> String {
        let payload = match payload {
            Some(p) => p,
            None => return String::new(),
        };
        let query_part = payload
            .user_query
            .as_deref()
            .filter(|q| !q.trim().is_empty())
            .map(|q| format!("（原请求：{}）", q.trim()))
            .unwrap_or_default();
        let tool_content = BackgroundDelegationCompletionPayload::format_tool_content(Some(payload));
        format!(
            "后台委派已完成：{}{}。\n工具结果：\n{}",
            payload.tool_name, query_part, tool_content
        )
    }
}

/// SPI to resolve a formatter without depending on the react runtime config -
/// mirrors Java `BackgroundCompletionQueryFormatterSource`.
pub trait BackgroundCompletionQueryFormatterSource: Send + Sync {
    fn background_completion_query_formatter(&self) -> &dyn BackgroundCompletionQueryFormatter;
}

/// Build the synthetic user query with an optional formatter override -
/// mirrors Java `formatUserQuery`.
pub fn format_user_query(
    payload: Option<&BackgroundDelegationCompletionPayload>,
    formatter: Option<&dyn BackgroundCompletionQueryFormatter>,
) -> String {
    match formatter {
        Some(f) => f.format(payload),
        None => DefaultBackgroundCompletionQueryFormatter.format(payload),
    }
}

/// Background-delegation handoff sentinel - mirrors Java
/// `BackgroundDelegationHandoff`.
pub struct BackgroundDelegationHandoff;
impl BackgroundDelegationHandoff {
    pub const RESULT_TYPE: &str = "background_delegation_handoff";

    /// Single-entry map `{result_type: "background_delegation_handoff"}` -
    /// mirrors Java `forceFinishResult`.
    pub fn force_finish_result() -> Map<String, Value> {
        let mut m = Map::new();
        m.insert("result_type".into(), Value::String(Self::RESULT_TYPE.to_string()));
        m
    }
}

// --- metadata helpers ---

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

fn opt_str(s: &Option<String>) -> Value {
    match s {
        Some(v) => Value::String(v.clone()),
        None => Value::Null,
    }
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

fn boolean_value(v: &Value) -> bool {
    match v {
        Value::Bool(b) => *b,
        Value::String(s) => s.trim().eq_ignore_ascii_case("true"),
        _ => false,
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

    #[test]
    fn format_tool_content_prefers_output_key() {
        let p = BackgroundDelegationCompletionPayload::new("c1", "search")
            .with_tool_result(serde_json::json!({"output": "found it", "response": "x"}));
        assert_eq!(
            BackgroundDelegationCompletionPayload::format_tool_content(Some(&p)),
            "found it"
        );
    }

    #[test]
    fn format_tool_content_falls_back_to_stringify() {
        let p = BackgroundDelegationCompletionPayload::new("c1", "search")
            .with_tool_result(serde_json::json!(42));
        assert_eq!(
            BackgroundDelegationCompletionPayload::format_tool_content(Some(&p)),
            "42"
        );
    }

    #[test]
    fn to_input_event_carries_metadata() {
        let p = BackgroundDelegationCompletionPayload::new("c1", "search")
            .with_host_task_id("h1")
            .with_tool_result(serde_json::json!({"output": "ok"}));
        let ev = BackgroundDelegationCompletionPayload::to_input_event(&p);
        let meta = ev.base.metadata.as_ref().unwrap().as_object().unwrap();
        assert_eq!(meta[InFlightDelegationKeys::METADATA_EVENT_CALL_ID], "c1");
        assert_eq!(meta[InFlightDelegationKeys::METADATA_EVENT_TOOL_NAME], "search");
        assert_eq!(meta[InFlightDelegationKeys::METADATA_EVENT_HOST_TASK_ID], "h1");
        assert!(meta[InFlightDelegationKeys::METADATA_EVENT_BACKGROUND_COMPLETION].as_bool().unwrap());
        // a2a absent -> not written
        assert!(!meta.contains_key(InFlightDelegationKeys::METADATA_EVENT_DEFERRED_A2A_TASK_ID));
        assert!(BackgroundDelegationCompletionPayload::is_background_completion_input(&ev.base));
    }

    struct CustomQueryFormatter;
    impl BackgroundCompletionQueryFormatter for CustomQueryFormatter {
        fn format(&self, _payload: Option<&BackgroundDelegationCompletionPayload>) -> String {
            "CUSTOM-QUERY".to_string()
        }
    }

    #[test]
    fn to_input_event_with_formatter_uses_custom_formatter() {
        let p = BackgroundDelegationCompletionPayload::new("c1", "search")
            .with_tool_result(serde_json::json!({"output": "ok"}));
        let ev = BackgroundDelegationCompletionPayload::to_input_event_with_formatter(
            &p,
            Some(&CustomQueryFormatter),
        );
        // The custom formatter's query is the InputEvent text (not the default).
        use crate::controller::schema::dataframe::DataFrame;
        match &ev.input_data[0] {
            DataFrame::Text { text } => assert_eq!(text, "CUSTOM-QUERY"),
            other => panic!("expected Text frame, got {:?}", other),
        }
        // Metadata is still carried (same as the default-formatter path).
        let meta = ev.base.metadata.as_ref().unwrap().as_object().unwrap();
        assert_eq!(meta[InFlightDelegationKeys::METADATA_EVENT_CALL_ID], "c1");
    }

    #[test]
    fn default_formatter_query_shape() {
        let p = BackgroundDelegationCompletionPayload::new("c1", "search")
            .with_user_query("find x")
            .with_tool_result(serde_json::json!({"output": "done"}));
        let q = DefaultBackgroundCompletionQueryFormatter.format(Some(&p));
        assert!(q.starts_with("后台委派已完成：search（原请求：find x）"));
        assert!(q.contains("工具结果：\ndone"));
    }

    #[test]
    fn from_map_round_trip() {
        let p = BackgroundDelegationCompletionPayload::new("c1", "search")
            .with_host_task_id("h1")
            .with_tool_result(serde_json::json!({"output": "ok"}));
        let m = p.to_map();
        let back = BackgroundDelegationCompletionPayload::from_map(&Value::Object(m)).unwrap();
        assert_eq!(back.call_id, "c1");
        assert_eq!(back.tool_name, "search");
        assert_eq!(back.host_task_id.as_deref(), Some("h1"));
    }

    #[test]
    fn copy_metadata_skips_non_completion() {
        let src = Event::new(crate::controller::schema::event::EventType::Input);
        let mut task = Task::new("s1", "t1", "nav");
        BackgroundDelegationCompletionPayload::copy_completion_metadata(&src, &mut task);
        assert!(task.metadata.is_none());
    }
}
