//! Payload for delegated MCP async task progress delivered to the domain agent
//! (DA) delegate session before A2A handoff settles to SA. Mirrors Java
//! `McpAsyncTaskProgressPayload`.
//!
//! Java `requestedSchema` is `Map<String,Object>` and the notify map uses
//! `Map<String,Object>`; Rust uses `serde_json::Value`/`Map<String,Value>`.

use serde_json::{Map, Value};

use crate::common::exception::{build_error, BaseError, StatusCode};
use crate::controller::schema::event::{Event, InputEvent};
use crate::controller::task::Task;
use crate::duplexagent::schema::keys::InFlightDelegationKeys;
use crate::duplexagent::schema::remote_delegation_progress::RemoteDelegationProgressPayload;

pub const SYNTHETIC_USER_QUERY_PREFIX: &str = "MCP 异步任务进度通知：";

#[derive(Debug, Clone, PartialEq)]
pub struct McpAsyncTaskProgressPayload {
    stage: String,
    message: Option<String>,
    mcp_task_id: Option<String>,
    correlation_id: Option<String>,
    sa_session_id: Option<String>,
    tool_name: Option<String>,
    a2a_task_id: Option<String>,
    source_agent: Option<String>,
    requested_schema: Option<Value>,
    pending_user_choice: Option<bool>,
}

impl McpAsyncTaskProgressPayload {
    pub fn stage(&self) -> &str {
        &self.stage
    }
    pub fn message(&self) -> Option<&str> {
        self.message.as_deref()
    }
    pub fn mcp_task_id(&self) -> Option<&str> {
        self.mcp_task_id.as_deref()
    }
    pub fn correlation_id(&self) -> Option<&str> {
        self.correlation_id.as_deref()
    }
    pub fn sa_session_id(&self) -> Option<&str> {
        self.sa_session_id.as_deref()
    }
    pub fn tool_name(&self) -> Option<&str> {
        self.tool_name.as_deref()
    }
    pub fn a2a_task_id(&self) -> Option<&str> {
        self.a2a_task_id.as_deref()
    }
    pub fn source_agent(&self) -> Option<&str> {
        self.source_agent.as_deref()
    }
    pub fn requested_schema(&self) -> Option<&Value> {
        self.requested_schema.as_ref()
    }
    pub fn pending_user_choice(&self) -> Option<bool> {
        self.pending_user_choice
    }

    /// Mirrors Java `isPendingUserChoice`.
    pub fn is_pending_user_choice(&self) -> bool {
        self.pending_user_choice == Some(true)
    }

    /// Mirrors Java `isInputRequired`.
    pub fn is_input_required(&self) -> bool {
        self.stage
            .eq_ignore_ascii_case(RemoteDelegationProgressPayload::STAGE_INPUT_REQUIRED)
    }

    /// Mirrors Java `isTerminal`.
    pub fn is_terminal(&self) -> bool {
        self.stage
            .eq_ignore_ascii_case(RemoteDelegationProgressPayload::STAGE_COMPLETED)
            || self
                .stage
                .eq_ignore_ascii_case(RemoteDelegationProgressPayload::STAGE_CANCELLED)
            || self
                .stage
                .eq_ignore_ascii_case(RemoteDelegationProgressPayload::STAGE_FAILED)
    }

    /// Build a progress payload from the string fields the JNI bridge carries.
    /// Fields the bridge does not carry default to `None`/empty - mirrors the
    /// Java payload shape used by `buildSyntheticUserQuery`.
    pub fn from_progress_fields(
        stage: String,
        message: Option<String>,
        mcp_task_id: Option<String>,
    ) -> Self {
        Self {
            stage,
            message,
            mcp_task_id,
            correlation_id: None,
            sa_session_id: None,
            tool_name: None,
            a2a_task_id: None,
            source_agent: None,
            requested_schema: None,
            pending_user_choice: None,
        }
    }

    /// Serialize to the notify map delivered to the DA - mirrors Java
    /// `toNotifyMap`.
    pub fn to_notify_map(&self) -> Map<String, Value> {
        let mut map = Map::new();
        map.insert("stage".to_string(), Value::String(self.stage.clone()));
        map.insert(
            "message".to_string(),
            Value::String(self.message.clone().unwrap_or_default()),
        );
        let session = self.sa_session_id.clone().unwrap_or_default();
        map.insert("sessionId".to_string(), Value::String(session.clone()));
        map.insert("sa_session_id".to_string(), Value::String(session));
        if let Some(v) = &self.mcp_task_id {
            map.insert("mcp_task_id".to_string(), Value::String(v.clone()));
        }
        if let Some(v) = &self.correlation_id {
            map.insert("correlation_id".to_string(), Value::String(v.clone()));
        }
        if let Some(v) = &self.tool_name {
            map.insert("tool_name".to_string(), Value::String(v.clone()));
        }
        if let Some(v) = &self.source_agent {
            map.insert("source_agent".to_string(), Value::String(v.clone()));
        }
        if let Some(v) = &self.a2a_task_id {
            map.insert("a2a_task_id".to_string(), Value::String(v.clone()));
        }
        if let Some(Value::Object(m)) = &self.requested_schema {
            if !m.is_empty() {
                map.insert("requestedSchema".to_string(), Value::Object(m.clone()));
            }
        }
        if let Some(flag) = self.pending_user_choice {
            map.insert("pending_user_choice".to_string(), Value::Bool(flag));
        }
        map
    }

    /// Deserialize from a notify map - mirrors Java `fromProgressMap`. Returns
    /// `None` when the map is empty or `stage` is blank.
    pub fn from_progress_map(raw: &Map<String, Value>) -> Option<Self> {
        if raw.is_empty() {
            return None;
        }
        let stage = string_or_none(raw.get("stage"))?;
        let requested_schema = match raw.get("requestedSchema") {
            Some(Value::Object(m)) => Some(Value::Object(m.clone())),
            _ => None,
        };
        Some(
            McpAsyncTaskProgressPayloadBuilder {
                stage: Some(stage),
                message: string_or_none(raw.get("message")),
                mcp_task_id: string_or_none(raw.get("mcp_task_id")),
                correlation_id: string_or_none(raw.get("correlation_id")),
                sa_session_id: resolve_sa_session_id(raw),
                tool_name: string_or_none(raw.get("tool_name")),
                a2a_task_id: string_or_none(raw.get("a2a_task_id")),
                source_agent: string_or_none(raw.get("source_agent")),
                requested_schema,
                pending_user_choice: boolean_or_none(raw.get("pending_user_choice")),
            }
            .build_inner(),
        )
    }

    /// Whether a user query is a synthetic MCP async progress notification -
    /// mirrors Java `isMcpAsyncTaskProgressQuery`.
    pub fn is_mcp_async_task_progress_query(query: &str) -> bool {
        query.starts_with(SYNTHETIC_USER_QUERY_PREFIX)
    }

    /// Build the synthetic user query injected into the DA - mirrors Java
    /// `buildSyntheticUserQuery`. Empty string when `payload` is `None`.
    pub fn build_synthetic_user_query(payload: Option<&Self>) -> String {
        let Some(p) = payload else {
            return String::new();
        };
        let body = p
            .message
            .as_deref()
            .map(|s| s.trim())
            .filter(|s| !s.is_empty())
            .unwrap_or("（无正文）");
        format!(
            "{}stage={}，mcp_task_id={}。\n通知正文：\n{}",
            SYNTHETIC_USER_QUERY_PREFIX,
            p.stage,
            p.mcp_task_id.as_deref().unwrap_or("?"),
            body
        )
    }

    /// Build the input event carrying the progress notification - mirrors Java
    /// `toInputEvent` (uses the default query formatter).
    pub fn to_input_event(payload: &Self) -> InputEvent {
        Self::to_input_event_with_formatter(payload, None)
    }

    /// Build the input event with an explicit query formatter - mirrors Java
    /// `toInputEvent(payload, queryFormatter)`. `None` falls back to the default
    /// formatter (Java `McpAsyncTaskProgressQueryFormatter.DEFAULT`).
    pub fn to_input_event_with_formatter(
        payload: &Self,
        query_formatter: Option<&dyn McpAsyncTaskProgressQueryFormatter>,
    ) -> InputEvent {
        let query = match query_formatter {
            Some(f) => f.format(payload),
            None => Self::build_synthetic_user_query(Some(payload)),
        };
        let mut event = InputEvent::from_text(&query);
        let mut map = Map::new();
        map.insert(
            InFlightDelegationKeys::METADATA_EVENT_MCP_ASYNC_TASK_PROGRESS.to_string(),
            Value::Bool(true),
        );
        map.insert(
            InFlightDelegationKeys::METADATA_EVENT_PROGRESS_STAGE.to_string(),
            Value::String(payload.stage.clone()),
        );
        if let Some(v) = &payload.mcp_task_id {
            map.insert(
                InFlightDelegationKeys::METADATA_EVENT_MCP_TASK_ID.to_string(),
                Value::String(v.clone()),
            );
        }
        if let Some(v) = &payload.correlation_id {
            map.insert(
                InFlightDelegationKeys::METADATA_EVENT_CORRELATION_ID.to_string(),
                Value::String(v.clone()),
            );
        }
        if let Some(v) = &payload.tool_name {
            map.insert(
                InFlightDelegationKeys::METADATA_EVENT_TOOL_NAME.to_string(),
                Value::String(v.clone()),
            );
        }
        if let Some(v) = &payload.a2a_task_id {
            map.insert(
                InFlightDelegationKeys::METADATA_EVENT_A2A_TASK_ID.to_string(),
                Value::String(v.clone()),
            );
        }
        if let Some(v) = &payload.sa_session_id {
            map.insert(
                InFlightDelegationKeys::METADATA_EVENT_SA_SESSION_ID.to_string(),
                Value::String(v.clone()),
            );
        }
        map.insert(
            InFlightDelegationKeys::METADATA_EVENT_MCP_ASYNC_TASK_PAYLOAD.to_string(),
            Value::Object(payload.to_notify_map()),
        );
        event.base.metadata = Some(Value::Object(map));
        event
    }

    /// Whether an event carries an MCP async progress notification - mirrors
    /// Java `isMcpAsyncTaskProgressInput`.
    pub fn is_mcp_async_task_progress_input(event: &Event) -> bool {
        event
            .metadata
            .as_ref()
            .and_then(|m| m.as_object())
            .and_then(|o| o.get(InFlightDelegationKeys::METADATA_EVENT_MCP_ASYNC_TASK_PROGRESS))
            .and_then(Value::as_bool)
            .unwrap_or(false)
    }

    /// Whether a task carries an MCP async progress notification - mirrors
    /// Java `isMcpAsyncTaskProgressTask`.
    pub fn is_mcp_async_task_progress_task(task: &Task) -> bool {
        task.metadata
            .as_ref()
            .and_then(|m| m.as_object())
            .and_then(|o| o.get(InFlightDelegationKeys::METADATA_EVENT_MCP_ASYNC_TASK_PROGRESS))
            .and_then(Value::as_bool)
            .unwrap_or(false)
    }

    /// Read the progress stage stamped on a task - mirrors Java
    /// `readProgressStage`.
    pub fn read_progress_stage(task: &Task) -> String {
        task.metadata
            .as_ref()
            .and_then(|m| m.as_object())
            .and_then(|o| o.get(InFlightDelegationKeys::METADATA_EVENT_PROGRESS_STAGE))
            .and_then(Value::as_str)
            .map(str::to_string)
            .unwrap_or_default()
    }

    /// Read the MCP task id stamped on a task - mirrors Java `readMcpTaskId`.
    pub fn read_mcp_task_id(task: &Task) -> Option<String> {
        task.metadata
            .as_ref()
            .and_then(|m| m.as_object())
            .and_then(|o| o.get(InFlightDelegationKeys::METADATA_EVENT_MCP_TASK_ID))
            .and_then(Value::as_str)
            .map(str::to_string)
    }

    /// Read the full progress payload stamped on a task - mirrors Java
    /// `readProgressPayload`.
    pub fn read_progress_payload(task: &Task) -> Option<Self> {
        let map = task.metadata.as_ref()?.as_object()?;
        let raw = map.get(InFlightDelegationKeys::METADATA_EVENT_MCP_ASYNC_TASK_PAYLOAD)?;
        let obj = raw.as_object()?;
        if obj.is_empty() {
            return None;
        }
        Self::from_progress_map(obj)
    }

    /// Copy progress metadata from an event onto a task - mirrors Java
    /// `copyProgressMetadata`.
    pub fn copy_progress_metadata(source: &Event, target: &mut Task) {
        if !Self::is_mcp_async_task_progress_input(source) {
            return;
        }
        let Some(source_map) = source.metadata.as_ref().and_then(|m| m.as_object()) else {
            return;
        };
        let mut target_map = target
            .metadata
            .as_ref()
            .and_then(|m| m.as_object())
            .cloned()
            .unwrap_or_default();
        target_map.insert(
            InFlightDelegationKeys::METADATA_EVENT_MCP_ASYNC_TASK_PROGRESS.to_string(),
            Value::Bool(true),
        );
        for key in [
            InFlightDelegationKeys::METADATA_EVENT_PROGRESS_STAGE,
            InFlightDelegationKeys::METADATA_EVENT_MCP_TASK_ID,
            InFlightDelegationKeys::METADATA_EVENT_CORRELATION_ID,
            InFlightDelegationKeys::METADATA_EVENT_TOOL_NAME,
            InFlightDelegationKeys::METADATA_EVENT_A2A_TASK_ID,
            InFlightDelegationKeys::METADATA_EVENT_SA_SESSION_ID,
            InFlightDelegationKeys::METADATA_EVENT_MCP_ASYNC_TASK_PAYLOAD,
        ] {
            if let Some(value) = source_map.get(key) {
                if key == InFlightDelegationKeys::METADATA_EVENT_MCP_ASYNC_TASK_PAYLOAD {
                    if let Value::Object(m) = value {
                        target_map.insert(key.to_string(), Value::Object(m.clone()));
                    }
                } else {
                    target_map.insert(key.to_string(), value.clone());
                }
            }
        }
        target.metadata = Some(Value::Object(target_map));
    }

    pub fn builder() -> McpAsyncTaskProgressPayloadBuilder {
        McpAsyncTaskProgressPayloadBuilder::default()
    }
}

#[derive(Default)]
pub struct McpAsyncTaskProgressPayloadBuilder {
    stage: Option<String>,
    message: Option<String>,
    mcp_task_id: Option<String>,
    correlation_id: Option<String>,
    sa_session_id: Option<String>,
    tool_name: Option<String>,
    a2a_task_id: Option<String>,
    source_agent: Option<String>,
    requested_schema: Option<Value>,
    pending_user_choice: Option<bool>,
}

impl McpAsyncTaskProgressPayloadBuilder {
    pub fn stage(mut self, stage: impl Into<String>) -> Self {
        self.stage = Some(stage.into());
        self
    }
    pub fn message(mut self, message: Option<String>) -> Self {
        self.message = message;
        self
    }
    pub fn mcp_task_id(mut self, mcp_task_id: Option<String>) -> Self {
        self.mcp_task_id = mcp_task_id;
        self
    }
    pub fn correlation_id(mut self, correlation_id: Option<String>) -> Self {
        self.correlation_id = correlation_id;
        self
    }
    pub fn sa_session_id(mut self, sa_session_id: Option<String>) -> Self {
        self.sa_session_id = sa_session_id;
        self
    }
    pub fn tool_name(mut self, tool_name: Option<String>) -> Self {
        self.tool_name = tool_name;
        self
    }
    pub fn a2a_task_id(mut self, a2a_task_id: Option<String>) -> Self {
        self.a2a_task_id = a2a_task_id;
        self
    }
    pub fn source_agent(mut self, source_agent: Option<String>) -> Self {
        self.source_agent = source_agent;
        self
    }
    pub fn requested_schema(mut self, requested_schema: Option<Value>) -> Self {
        self.requested_schema = requested_schema;
        self
    }
    pub fn pending_user_choice(mut self, pending_user_choice: Option<bool>) -> Self {
        self.pending_user_choice = pending_user_choice;
        self
    }

    /// Build, requiring a non-blank `stage` - mirrors Java `build()` which
    /// throws otherwise.
    pub fn build(self) -> Result<McpAsyncTaskProgressPayload, BaseError> {
        let stage = self.stage.as_deref().map(|s| s.trim()).unwrap_or("");
        if stage.is_empty() {
            return Err(build_error(StatusCode::Error, "stage is required"));
        }
        Ok(self.build_inner())
    }

    fn build_inner(mut self) -> McpAsyncTaskProgressPayload {
        McpAsyncTaskProgressPayload {
            stage: self.stage.take().unwrap_or_default(),
            message: self.message,
            mcp_task_id: self.mcp_task_id,
            correlation_id: self.correlation_id,
            sa_session_id: self.sa_session_id,
            tool_name: self.tool_name,
            a2a_task_id: self.a2a_task_id,
            source_agent: self.source_agent,
            requested_schema: self.requested_schema,
            pending_user_choice: self.pending_user_choice,
        }
    }
}

/// Read SA session id from BBP `sessionId` or rust `sa_session_id` wire keys.
fn resolve_sa_session_id(raw: &Map<String, Value>) -> Option<String> {
    string_or_none(raw.get("sessionId")).or_else(|| string_or_none(raw.get("sa_session_id")))
}

/// Java `stringOrNull`: `None` when absent/null/blank, else `Some(String)`.
fn string_or_none(v: Option<&Value>) -> Option<String> {
    let s = v.and_then(Value::as_str)?;
    if s.trim().is_empty() {
        None
    } else {
        Some(s.to_string())
    }
}

/// Java `booleanOrNull`: `None` when absent/null, else parsed bool.
fn boolean_or_none(v: Option<&Value>) -> Option<bool> {
    match v {
        None | Some(Value::Null) => None,
        Some(Value::Bool(b)) => Some(*b),
        Some(Value::String(s)) => Some(s.eq_ignore_ascii_case("true")),
        Some(other) => Some(other.to_string().eq_ignore_ascii_case("true")),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn notify_map_writes_dual_session_keys() {
        let p = McpAsyncTaskProgressPayload::builder()
            .stage("working")
            .sa_session_id(Some("sa-1".to_string()))
            .build()
            .unwrap();
        let map = p.to_notify_map();
        assert_eq!(map.get("sessionId"), Some(&Value::String("sa-1".into())));
        assert_eq!(
            map.get("sa_session_id"),
            Some(&Value::String("sa-1".into()))
        );
    }

    #[test]
    fn from_progress_map_reads_bbp_session_id_key() {
        let mut map = Map::new();
        map.insert("stage".into(), Value::String("working".into()));
        map.insert("sessionId".into(), Value::String("sa-bbp".into()));
        let p = McpAsyncTaskProgressPayload::from_progress_map(&map).unwrap();
        assert_eq!(p.sa_session_id(), Some("sa-bbp"));
    }

    #[test]
    fn builder_round_trip_via_notify_map() {
        let mut schema = Map::new();
        schema.insert("k".to_string(), Value::from("v"));
        let p = McpAsyncTaskProgressPayload::builder()
            .stage("working")
            .message(Some("进度正文".to_string()))
            .mcp_task_id(Some("mcp-1".to_string()))
            .correlation_id(Some("corr-1".to_string()))
            .sa_session_id(Some("sa-1".to_string()))
            .tool_name(Some("tool-1".to_string()))
            .a2a_task_id(Some("a2a-1".to_string()))
            .source_agent(Some("agent-x".to_string()))
            .requested_schema(Some(Value::Object(schema)))
            .pending_user_choice(Some(true))
            .build()
            .unwrap();
        let map = p.to_notify_map();
        let back = McpAsyncTaskProgressPayload::from_progress_map(&map).unwrap();
        assert_eq!(back.stage(), "working");
        assert_eq!(back.message(), Some("进度正文"));
        assert_eq!(back.mcp_task_id(), Some("mcp-1"));
        assert_eq!(back.sa_session_id(), Some("sa-1"));
        assert!(back.is_pending_user_choice());
        assert_eq!(
            back.requested_schema().unwrap().get("k"),
            Some(&Value::from("v"))
        );
    }

    #[test]
    fn stage_predicates() {
        let p = |stage: &str| {
            McpAsyncTaskProgressPayload::builder()
                .stage(stage)
                .build()
                .unwrap()
        };
        assert!(p("input_required").is_input_required());
        assert!(p("completed").is_terminal());
        assert!(p("CANCELLED").is_terminal());
        assert!(p("failed").is_terminal());
        assert!(!p("working").is_terminal());
        assert!(!p("working").is_input_required());
    }

    #[test]
    fn build_requires_stage() {
        assert!(McpAsyncTaskProgressPayload::builder().build().is_err());
        assert!(McpAsyncTaskProgressPayload::builder()
            .stage("  ")
            .build()
            .is_err());
    }

    #[test]
    fn synthetic_query_and_detection() {
        let p = McpAsyncTaskProgressPayload::builder()
            .stage("working")
            .message(Some("正文".to_string()))
            .mcp_task_id(Some("mcp-9".to_string()))
            .build()
            .unwrap();
        let q = McpAsyncTaskProgressPayload::build_synthetic_user_query(Some(&p));
        assert!(McpAsyncTaskProgressPayload::is_mcp_async_task_progress_query(&q));
        assert!(q.contains("stage=working"));
        assert!(q.contains("mcp_task_id=mcp-9"));
        assert!(McpAsyncTaskProgressPayload::build_synthetic_user_query(None).is_empty());

        let p_no_msg = McpAsyncTaskProgressPayload::builder()
            .stage("working")
            .build()
            .unwrap();
        let q2 = McpAsyncTaskProgressPayload::build_synthetic_user_query(Some(&p_no_msg));
        assert!(q2.contains("（无正文）"));
    }

    #[test]
    fn to_input_event_stamps_metadata() {
        let p = McpAsyncTaskProgressPayload::builder()
            .stage("completed")
            .mcp_task_id(Some("mcp-1".to_string()))
            .sa_session_id(Some("sa-1".to_string()))
            .build()
            .unwrap();
        let event = McpAsyncTaskProgressPayload::to_input_event(&p);
        assert!(McpAsyncTaskProgressPayload::is_mcp_async_task_progress_input(&event.base));
    }

    #[test]
    fn copy_progress_metadata_to_task() {
        let p = McpAsyncTaskProgressPayload::builder()
            .stage("working")
            .mcp_task_id(Some("mcp-1".to_string()))
            .build()
            .unwrap();
        let event = McpAsyncTaskProgressPayload::to_input_event(&p);
        let mut task = Task::new("s1", "t1", "default_task_type");
        assert!(!McpAsyncTaskProgressPayload::is_mcp_async_task_progress_task(&task));
        McpAsyncTaskProgressPayload::copy_progress_metadata(&event.base, &mut task);
        assert!(McpAsyncTaskProgressPayload::is_mcp_async_task_progress_task(&task));
        assert_eq!(
            McpAsyncTaskProgressPayload::read_progress_stage(&task),
            "working"
        );
        assert_eq!(
            McpAsyncTaskProgressPayload::read_mcp_task_id(&task),
            Some("mcp-1".to_string())
        );
        assert!(McpAsyncTaskProgressPayload::read_progress_payload(&task).is_some());
    }
}

/// Mirrors Java `McpAsyncTaskProgressQueryFormatter` — injectable U* query
/// text for MCP async-task progress rounds. Resolved via
/// `ProgressQueryFormatterSource` (ReactRuntimeConfig implements it); the
/// default matches Java's `DEFAULT` (legacy `buildSyntheticUserQuery`).
pub trait McpAsyncTaskProgressQueryFormatter: Send + Sync {
    fn format(&self, payload: &McpAsyncTaskProgressPayload) -> String;
}

/// Default formatter — mirrors Java `McpAsyncTaskProgressQueryFormatter.DEFAULT`.
pub struct DefaultMcpAsyncTaskProgressQueryFormatter;

impl McpAsyncTaskProgressQueryFormatter for DefaultMcpAsyncTaskProgressQueryFormatter {
    fn format(&self, payload: &McpAsyncTaskProgressPayload) -> String {
        McpAsyncTaskProgressPayload::build_synthetic_user_query(Some(payload))
    }
}
