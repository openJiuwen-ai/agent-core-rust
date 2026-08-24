//! Legacy event model for backward compatibility. Mirrors Java
//! `com.openjiuwen.core.controller.legacy.event.Event`.
//!
//! Java models `Event` as a lombok `@Data @Builder` POJO with three nested
//! `@Data` classes (`EventSource` / `EventContent` / `EventContext`), three
//! nested enums (`EventType` / `EventPriority` / `SourceType`), seven static
//! factory methods, and a `toDict()` serializer. Rust ports each as a plain
//! struct / enum in this module.
//!
//! Divergences (documented):
//! - Java fields `source` / `content` / `context` default to non-null instances
//!   and are defensively null-checked in `toDict` / `getDisplayContent`. Rust
//!   types them as non-optional structs (default-populated), so the defensive
//!   null branches are dropped - the common (non-null) path is identical.
//! - `createdAt: java.time.Instant` -> `std::time::SystemTime`. `toDict` emits
//!   millis-since-epoch as a string (no `chrono` dep for ISO-8601 formatting);
//!   java emits `Instant.toString()` (ISO-8601). The key is present and
//!   non-null in both - the format differs.
//! - `Event` does not derive `Serialize` (SystemTime is not serde-default);
//!   the legacy BaseController carries `Event` through an internal side-map
//!   (not the JSON message-queue payload), so no wire serialization is needed.
//!   `toDict` builds the map manually, matching java.

use std::time::{SystemTime, UNIX_EPOCH};

use serde_json::{Map, Value};

use crate::session::interaction::InteractiveInput;

// =========================================================================
// Enums
// =========================================================================

/// Event type. Mirrors Java `Event.EventType`. Variant names serialize as the
/// SCREAMING_SNAKE_CASE java names via `#[serde(rename_all)]`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum EventType {
    UserInput,
    AgentResponse,
    AgentHandoff,
    TaskCompleted,
    TaskInterrupted,
    Error,
    Info,
}

impl EventType {
    /// Java `enum.name()` - the SCREAMING_SNAKE_CASE label.
    pub fn as_str(&self) -> &'static str {
        match self {
            EventType::UserInput => "USER_INPUT",
            EventType::AgentResponse => "AGENT_RESPONSE",
            EventType::AgentHandoff => "AGENT_HANDOFF",
            EventType::TaskCompleted => "TASK_COMPLETED",
            EventType::TaskInterrupted => "TASK_INTERRUPTED",
            EventType::Error => "ERROR",
            EventType::Info => "INFO",
        }
    }
}

impl Default for EventType {
    fn default() -> Self {
        EventType::UserInput
    }
}

/// Event priority. Mirrors Java `Event.EventPriority`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum EventPriority {
    Low,
    Normal,
    High,
    Urgent,
}

impl EventPriority {
    pub fn as_str(&self) -> &'static str {
        match self {
            EventPriority::Low => "LOW",
            EventPriority::Normal => "NORMAL",
            EventPriority::High => "HIGH",
            EventPriority::Urgent => "URGENT",
        }
    }
}

impl Default for EventPriority {
    fn default() -> Self {
        EventPriority::Normal
    }
}

/// Event source type. Mirrors Java `Event.SourceType`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum SourceType {
    User,
    Agent,
    Task,
    Workflow,
    System,
}

impl SourceType {
    pub fn as_str(&self) -> &'static str {
        match self {
            SourceType::User => "USER",
            SourceType::Agent => "AGENT",
            SourceType::Task => "TASK",
            SourceType::Workflow => "WORKFLOW",
            SourceType::System => "SYSTEM",
        }
    }
}

impl Default for SourceType {
    fn default() -> Self {
        SourceType::System
    }
}

// =========================================================================
// Nested structs
// =========================================================================

/// Event source. Mirrors Java `Event.EventSource`.
#[derive(Debug, Clone, PartialEq)]
pub struct EventSource {
    pub conversation_id: String,
    pub source_type: SourceType,
    pub user_id: Option<String>,
}

impl EventSource {
    pub fn new(
        conversation_id: impl Into<String>,
        source_type: SourceType,
        user_id: Option<String>,
    ) -> Self {
        Self {
            conversation_id: conversation_id.into(),
            source_type,
            user_id,
        }
    }
}

impl Default for EventSource {
    fn default() -> Self {
        Self {
            conversation_id: "unknown".to_string(),
            source_type: SourceType::System,
            user_id: None,
        }
    }
}

/// Event context. Mirrors Java `Event.EventContext`.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct EventContext {
    pub correlation_id: Option<String>,
    pub conversation_id: Option<String>,
    pub task_id: Option<String>,
    pub workflow_id: Option<String>,
}

impl EventContext {
    pub fn new(
        correlation_id: Option<String>,
        conversation_id: Option<String>,
        task_id: Option<String>,
        workflow_id: Option<String>,
    ) -> Self {
        Self {
            correlation_id,
            conversation_id,
            task_id,
            workflow_id,
        }
    }
}

/// Event content. Mirrors Java `Event.EventContent`.
#[derive(Debug, Clone, PartialEq)]
pub struct EventContent {
    pub query: Option<String>,
    pub interactive_input: Option<InteractiveInput>,
    pub stream_data: Vec<Value>,
    pub task_result: Option<Value>,
    pub extensions: Map<String, Value>,
}

impl EventContent {
    pub fn new() -> Self {
        Self {
            query: None,
            interactive_input: None,
            stream_data: Vec::new(),
            task_result: None,
            extensions: Map::new(),
        }
    }

    /// Best-effort query text (Java `EventContent.getQueryText()`).
    ///
    /// Returns the `query` if set; otherwise falls back to the interactive
    /// input's raw inputs (or first user input). Empty string when neither
    /// is present.
    pub fn query_text(&self) -> String {
        if let Some(q) = &self.query {
            return q.clone();
        }
        if let Some(ii) = &self.interactive_input {
            if let Some(raw) = ii.raw_inputs() {
                return value_to_query_string(raw);
            }
            if let Some((_, v)) = ii.user_inputs().iter().next() {
                return value_to_query_string(v);
            }
        }
        String::new()
    }
}

impl Default for EventContent {
    fn default() -> Self {
        Self::new()
    }
}

// =========================================================================
// Event
// =========================================================================

/// Legacy event. Mirrors Java `Event`.
#[derive(Debug, Clone, PartialEq)]
pub struct Event {
    pub event_id: String,
    pub event_type: EventType,
    pub priority: EventPriority,
    pub source: EventSource,
    pub content: EventContent,
    pub context: EventContext,
    pub created_at: SystemTime,
    pub metadata: Map<String, Value>,
    pub receiver_id: Option<String>,
    pub custom_event_type: Option<String>,
}

impl Event {
    /// Default-populated event (UUID id, `USER_INPUT`, `NORMAL` priority,
    /// "unknown"/`SYSTEM` source, empty content/context, `now()` creation).
    /// Used as the base for the static factories via struct-update.
    pub fn new() -> Self {
        Self {
            event_id: uuid::Uuid::new_v4().to_string(),
            event_type: EventType::UserInput,
            priority: EventPriority::Normal,
            source: EventSource::default(),
            content: EventContent::new(),
            context: EventContext::default(),
            created_at: SystemTime::now(),
            metadata: Map::new(),
            receiver_id: None,
            custom_event_type: None,
        }
    }

    // ----- factories (Java static methods) -----

    /// Create a user input event. Mirrors Java `Event.createUserEvent`.
    ///
    /// `content` is treated as the query text (Java `String.valueOf(content)`
    /// for the non-`InteractiveInput` branch). The Java `instanceof
    /// InteractiveInput` branch is dropped - the legacy `BaseController`
    /// `createMessage` path passes a plain query value, and the resume flow
    /// builds events via the other factories.
    pub fn create_user_event(
        content: Option<Value>,
        conversation_id: &str,
        user_id: Option<&str>,
        extensions: Map<String, Value>,
    ) -> Self {
        let mut event_content = EventContent::new();
        if let Some(v) = content {
            event_content.query = Some(value_to_query_string(&v));
        }
        if !extensions.is_empty() {
            event_content.extensions = extensions;
        }
        Event {
            event_type: EventType::UserInput,
            source: EventSource::new(
                conversation_id.to_string(),
                SourceType::User,
                user_id.map(|s| s.to_string()),
            ),
            content: event_content,
            context: EventContext::new(
                Some(uuid::Uuid::new_v4().to_string()),
                Some(conversation_id.to_string()),
                None,
                None,
            ),
            ..Self::new()
        }
    }

    /// Create a task-completed event. Mirrors Java `Event.createTaskCompleted`.
    pub fn create_task_completed(
        conversation_id: &str,
        task_id: &str,
        task_result: Value,
        workflow_id: Option<&str>,
        stream_data: Vec<Value>,
    ) -> Self {
        let mut event_content = EventContent::new();
        event_content.task_result = Some(task_result);
        event_content.stream_data = stream_data;
        Event {
            event_type: EventType::TaskCompleted,
            source: EventSource::new(conversation_id, SourceType::Task, None),
            content: event_content,
            context: EventContext::new(
                None,
                Some(conversation_id.to_string()),
                Some(task_id.to_string()),
                workflow_id.map(|s| s.to_string()),
            ),
            ..Self::new()
        }
    }

    /// Create a task-interrupted event. Mirrors Java `Event.createTaskInterrupted`.
    pub fn create_task_interrupted(
        conversation_id: &str,
        task_id: &str,
        reason: &str,
        task_result: Value,
        workflow_id: Option<&str>,
        stream_data: Vec<Value>,
    ) -> Self {
        let mut event_content = EventContent::new();
        event_content.query = Some(reason.to_string());
        event_content.task_result = Some(task_result);
        event_content.stream_data = stream_data;
        Event {
            event_type: EventType::TaskInterrupted,
            priority: EventPriority::High,
            source: EventSource::new(conversation_id, SourceType::Task, None),
            content: event_content,
            context: EventContext::new(
                None,
                Some(conversation_id.to_string()),
                Some(task_id.to_string()),
                workflow_id.map(|s| s.to_string()),
            ),
            ..Self::new()
        }
    }

    /// Create an error event. Mirrors Java `Event.createErrorEvent`.
    pub fn create_error_event(
        conversation_id: &str,
        error_info: &str,
        source_type: SourceType,
    ) -> Self {
        let mut event_content = EventContent::new();
        event_content.query = Some(error_info.to_string());
        Event {
            event_type: EventType::Error,
            priority: EventPriority::High,
            source: EventSource::new(conversation_id, source_type, None),
            content: event_content,
            ..Self::new()
        }
    }

    /// Create an info event. Mirrors Java `Event.createInfoEvent`.
    pub fn create_info_event(
        conversation_id: &str,
        info_text: &str,
        source_type: SourceType,
    ) -> Self {
        let mut event_content = EventContent::new();
        event_content.query = Some(info_text.to_string());
        Event {
            event_type: EventType::Info,
            source: EventSource::new(conversation_id, source_type, None),
            content: event_content,
            ..Self::new()
        }
    }

    /// Create an agent response event. Mirrors Java `Event.createAgentResponse`.
    pub fn create_agent_response(
        content: &str,
        conversation_id: &str,
        reply_to_event_id: &str,
    ) -> Self {
        let mut event_content = EventContent::new();
        event_content.query = Some(content.to_string());
        Event {
            event_type: EventType::AgentResponse,
            source: EventSource::new(conversation_id, SourceType::Agent, None),
            content: event_content,
            context: EventContext::new(
                Some(reply_to_event_id.to_string()),
                Some(conversation_id.to_string()),
                None,
                None,
            ),
            ..Self::new()
        }
    }

    /// Create an agent handoff event. Mirrors Java `Event.createAgentHandoff`.
    pub fn create_agent_handoff(
        conversation_id: &str,
        to_agent_id: &str,
        handoff_reason: &str,
    ) -> Self {
        let mut event_content = EventContent::new();
        event_content.query = Some(handoff_reason.to_string());
        let mut ext = Map::new();
        ext.insert(
            "to_agent_id".to_string(),
            Value::String(to_agent_id.to_string()),
        );
        event_content.extensions = ext;
        Event {
            event_type: EventType::AgentHandoff,
            source: EventSource::new(conversation_id, SourceType::Agent, None),
            content: event_content,
            context: EventContext::new(None, Some(conversation_id.to_string()), None, None),
            ..Self::new()
        }
    }

    // ----- convenience methods (Java instance methods) -----

    /// Set correlation id (Java `setCorrelation`). Ensures context exists.
    pub fn set_correlation(&mut self, correlation_id: &str) {
        self.context.correlation_id = Some(correlation_id.to_string());
    }

    /// Set conversation id (Java `setConversation`). Ensures context exists.
    pub fn set_conversation(&mut self, conversation_id: &str) {
        self.context.conversation_id = Some(conversation_id.to_string());
    }

    /// Whether the event originated from a user (Java `isFromUser`).
    pub fn is_from_user(&self) -> bool {
        self.source.source_type == SourceType::User
    }

    /// Whether the event originated from an agent (Java `isFromAgent`).
    pub fn is_from_agent(&self) -> bool {
        self.source.source_type == SourceType::Agent
    }

    /// Whether the event carries a task id (Java `isTaskRelated`).
    pub fn is_task_related(&self) -> bool {
        self.context.task_id.is_some()
    }

    /// Whether the event carries a workflow id (Java `isWorkflowRelated`).
    pub fn is_workflow_related(&self) -> bool {
        self.context.workflow_id.is_some()
    }

    /// Human-readable content (Java `getDisplayContent`).
    pub fn display_content(&self) -> String {
        self.content.query_text()
    }

    /// Convert to a map (Java `toDict`). Builds the map manually - keys and
    /// nesting match java; enum values use the SCREAMING_SNAKE_CASE names.
    pub fn to_dict(&self) -> Map<String, Value> {
        let mut result = Map::new();
        result.insert("event_id".into(), Value::String(self.event_id.clone()));
        result.insert(
            "event_type".into(),
            Value::String(self.event_type.as_str().to_string()),
        );
        result.insert(
            "priority".into(),
            Value::String(self.priority.as_str().to_string()),
        );

        let mut src_map = Map::new();
        src_map.insert(
            "conversation_id".into(),
            Value::String(self.source.conversation_id.clone()),
        );
        src_map.insert(
            "source_type".into(),
            Value::String(self.source.source_type.as_str().to_string()),
        );
        src_map.insert(
            "user_id".into(),
            self.source
                .user_id
                .clone()
                .map(Value::String)
                .unwrap_or(Value::Null),
        );
        result.insert("source".into(), Value::Object(src_map));

        let mut cnt_map = Map::new();
        cnt_map.insert(
            "query".into(),
            self.content
                .query
                .clone()
                .map(Value::String)
                .unwrap_or(Value::Null),
        );
        cnt_map.insert(
            "extensions".into(),
            Value::Object(self.content.extensions.clone()),
        );
        result.insert("content".into(), Value::Object(cnt_map));

        let mut ctx_map = Map::new();
        ctx_map.insert(
            "correlation_id".into(),
            self.context
                .correlation_id
                .clone()
                .map(Value::String)
                .unwrap_or(Value::Null),
        );
        ctx_map.insert(
            "conversation_id".into(),
            self.context
                .conversation_id
                .clone()
                .map(Value::String)
                .unwrap_or(Value::Null),
        );
        ctx_map.insert(
            "task_id".into(),
            self.context
                .task_id
                .clone()
                .map(Value::String)
                .unwrap_or(Value::Null),
        );
        ctx_map.insert(
            "workflow_id".into(),
            self.context
                .workflow_id
                .clone()
                .map(Value::String)
                .unwrap_or(Value::Null),
        );
        result.insert("context".into(), Value::Object(ctx_map));

        let created_millis = self
            .created_at
            .duration_since(UNIX_EPOCH)
            .map(|d| d.as_millis() as u64)
            .unwrap_or(0);
        result.insert(
            "created_at".into(),
            Value::String(created_millis.to_string()),
        );
        result.insert("metadata".into(), Value::Object(self.metadata.clone()));
        result.insert(
            "receiver_id".into(),
            self.receiver_id
                .clone()
                .map(Value::String)
                .unwrap_or(Value::Null),
        );
        result.insert(
            "custom_event_type".into(),
            self.custom_event_type
                .clone()
                .map(Value::String)
                .unwrap_or(Value::Null),
        );
        result
    }
}

impl Default for Event {
    fn default() -> Self {
        Self::new()
    }
}

/// Render a `Value` as the query string (Java `String.valueOf(content)`).
fn value_to_query_string(v: &Value) -> String {
    match v {
        Value::String(s) => s.clone(),
        other => other.to_string(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn create_user_event_basic() {
        let e = Event::create_user_event(
            Some(Value::String("hello".into())),
            "conv1",
            Some("u1"),
            Map::new(),
        );
        assert_eq!(e.event_type, EventType::UserInput);
        assert_eq!(e.source.conversation_id, "conv1");
        assert_eq!(e.source.source_type, SourceType::User);
        assert_eq!(e.source.user_id.as_deref(), Some("u1"));
        assert_eq!(e.content.query.as_deref(), Some("hello"));
        assert_eq!(e.context.conversation_id.as_deref(), Some("conv1"));
        assert!(e.context.correlation_id.is_some());
        assert!(e.is_from_user());
    }

    #[test]
    fn create_user_event_with_extensions() {
        let mut ext = Map::new();
        ext.insert("k".into(), Value::String("v".into()));
        let e = Event::create_user_event(Some(Value::String("q".into())), "c", None, ext);
        assert_eq!(
            e.content.extensions.get("k"),
            Some(&Value::String("v".into()))
        );
    }

    #[test]
    fn create_task_completed_carries_result_and_stream() {
        let e = Event::create_task_completed(
            "conv",
            "task-1",
            Value::String("done".into()),
            Some("wf-1"),
            vec![Value::from(1), Value::from(2)],
        );
        assert_eq!(e.event_type, EventType::TaskCompleted);
        assert_eq!(e.context.task_id.as_deref(), Some("task-1"));
        assert_eq!(e.context.workflow_id.as_deref(), Some("wf-1"));
        assert_eq!(e.content.task_result, Some(Value::String("done".into())));
        assert_eq!(e.content.stream_data.len(), 2);
        assert!(e.is_task_related());
        assert!(e.is_workflow_related());
    }

    #[test]
    fn create_task_interrupted_is_high_priority() {
        let e =
            Event::create_task_interrupted("conv", "t1", "stopped", Value::Null, None, Vec::new());
        assert_eq!(e.event_type, EventType::TaskInterrupted);
        assert_eq!(e.priority, EventPriority::High);
        assert_eq!(e.content.query.as_deref(), Some("stopped"));
    }

    #[test]
    fn create_error_and_info_events() {
        let err = Event::create_error_event("conv", "boom", SourceType::System);
        assert_eq!(err.event_type, EventType::Error);
        assert_eq!(err.priority, EventPriority::High);
        assert_eq!(err.content.query.as_deref(), Some("boom"));

        let info = Event::create_info_event("conv", "hi", SourceType::Agent);
        assert_eq!(info.event_type, EventType::Info);
        assert_eq!(info.priority, EventPriority::Normal);
        assert!(info.is_from_agent());
    }

    #[test]
    fn create_agent_response_and_handoff() {
        let resp = Event::create_agent_response("answer", "conv", "evt-1");
        assert_eq!(resp.event_type, EventType::AgentResponse);
        assert_eq!(resp.context.correlation_id.as_deref(), Some("evt-1"));
        assert!(resp.is_from_agent());

        let ho = Event::create_agent_handoff("conv", "agent-2", "routing");
        assert_eq!(ho.event_type, EventType::AgentHandoff);
        assert_eq!(
            ho.content.extensions.get("to_agent_id"),
            Some(&Value::String("agent-2".into()))
        );
    }

    #[test]
    fn to_dict_shape_matches_java() {
        let e = Event::create_user_event(Some(Value::String("q".into())), "conv", None, Map::new());
        let d = e.to_dict();
        assert_eq!(
            d.get("event_type"),
            Some(&Value::String("USER_INPUT".into()))
        );
        assert_eq!(d.get("priority"), Some(&Value::String("NORMAL".into())));
        let src = d.get("source").unwrap().as_object().unwrap();
        assert_eq!(src.get("source_type"), Some(&Value::String("USER".into())));
        let ctx = d.get("context").unwrap().as_object().unwrap();
        assert_eq!(
            ctx.get("conversation_id"),
            Some(&Value::String("conv".into()))
        );
        assert!(d.get("created_at").unwrap().is_string());
        assert!(d.get("receiver_id").unwrap().is_null());
        assert!(d.get("custom_event_type").unwrap().is_null());
    }

    #[test]
    fn set_correlation_and_conversation() {
        let mut e = Event::new();
        e.set_correlation("corr-1");
        e.set_conversation("conv-1");
        assert_eq!(e.context.correlation_id.as_deref(), Some("corr-1"));
        assert_eq!(e.context.conversation_id.as_deref(), Some("conv-1"));
    }

    #[test]
    fn display_content_falls_back_to_interactive_input() {
        let mut e = Event::new();
        let mut ii = InteractiveInput::new();
        ii.update("node-1", Value::String("input-val".into()))
            .unwrap();
        e.content.interactive_input = Some(ii);
        assert_eq!(e.display_content(), "input-val");
    }

    #[test]
    fn new_generates_unique_ids() {
        let a = Event::new();
        let b = Event::new();
        assert_ne!(a.event_id, b.event_id);
        assert!(!a.event_id.is_empty());
    }
}
