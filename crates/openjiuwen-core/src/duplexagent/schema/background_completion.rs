//! Background completion query formatters, handoff sentinel, and
//! formatter-dependent payload helpers.
//!
//! Payload type itself lives in `background_delegation_completion_payload`.
//! This module re-exports it so existing `schema::background_completion::…`
//! paths keep working.
//!
//! Mirrors Java `BackgroundCompletionQueryFormatter`,
//! `BackgroundCompletionQueryFormatterSource`, and `BackgroundDelegationHandoff`.

use serde_json::{Map, Value};

use crate::controller::schema::event::InputEvent;

use super::keys::InFlightDelegationKeys;

pub use super::background_delegation_completion_payload::BackgroundDelegationCompletionPayload;

impl BackgroundDelegationCompletionPayload {
    /// Build the synthetic user query using the default formatter - mirrors
    /// Java `buildSyntheticUserQuery`.
    pub fn build_synthetic_user_query(
        payload: Option<&BackgroundDelegationCompletionPayload>,
    ) -> String {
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
        if let Some(host) = payload
            .host_task_id
            .as_deref()
            .filter(|s| !s.trim().is_empty())
        {
            meta.insert(
                InFlightDelegationKeys::METADATA_EVENT_HOST_TASK_ID.to_string(),
                Value::String(host.to_string()),
            );
        }
        if let Some(a2a) = payload
            .a2a_task_id
            .as_deref()
            .filter(|s| !s.trim().is_empty())
        {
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
        let tool_content =
            BackgroundDelegationCompletionPayload::format_tool_content(Some(payload));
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

    /// Map `{result_type: "background_delegation_handoff", _force_finish: true}` -
    /// mirrors Java `forceFinishResult`.
    pub fn force_finish_result() -> Map<String, Value> {
        let mut m = Map::new();
        m.insert(
            "result_type".into(),
            Value::String(Self::RESULT_TYPE.to_string()),
        );
        m.insert("_force_finish".into(), Value::Bool(true));
        m
    }
}

fn metadata_map_owned(meta: &Option<Value>) -> Map<String, Value> {
    match meta {
        Some(Value::Object(m)) => m.clone(),
        _ => Map::new(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn to_input_event_carries_metadata() {
        let p = BackgroundDelegationCompletionPayload::new("c1", "search")
            .with_host_task_id("h1")
            .with_tool_result(serde_json::json!({"output": "ok"}));
        let ev = BackgroundDelegationCompletionPayload::to_input_event(&p);
        let meta = ev.base.metadata.as_ref().unwrap().as_object().unwrap();
        assert_eq!(meta[InFlightDelegationKeys::METADATA_EVENT_CALL_ID], "c1");
        assert_eq!(
            meta[InFlightDelegationKeys::METADATA_EVENT_TOOL_NAME],
            "search"
        );
        assert_eq!(
            meta[InFlightDelegationKeys::METADATA_EVENT_HOST_TASK_ID],
            "h1"
        );
        assert!(
            meta[InFlightDelegationKeys::METADATA_EVENT_BACKGROUND_COMPLETION]
                .as_bool()
                .unwrap()
        );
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
        use crate::controller::schema::data_frame::DataFrame;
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
}
