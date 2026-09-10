//! `AgentStreamEventEmitter` that forwards agent lifecycle events to the
//! async SSE sink for background delegation completion rounds. Mirrors Java
//! `BackgroundCompletionAsyncEventEmitter`.
//!
//! Java holds `AgentSessionApi session` and `McpAsyncTaskResultSink sink` by
//! reference; Rust holds them as `Arc<...>` / `Arc<dyn ...>` for shared
//! ownership across the async background task. `UUID.randomUUID()` becomes
//! `uuid::Uuid::new_v4()` (the uuid crate is a workspace dep, already used by
//! `AgentSessionApi`).

use std::sync::Arc;

use serde_json::{Map, Value};

use crate::duplexagent::async_tasks::api::mcp_async_task_result_sink::McpAsyncTaskResultSink;
use crate::duplexagent::stream::agent_stream_event::AgentStreamEvent;
use crate::session::agent_session::AgentSessionApi;

/// Context key under which the host stores the active emitter - mirrors Java
/// `CONTEXT_KEY`.
pub const CONTEXT_KEY: &str = "_background_completion_async_event_emitter";

pub struct BackgroundCompletionAsyncEventEmitter {
    session: Arc<AgentSessionApi>,
    sink: Arc<dyn McpAsyncTaskResultSink>,
    reply_id: String,
}

impl BackgroundCompletionAsyncEventEmitter {
    /// Mirror Java private ctor: reply id is a UUID with dashes removed.
    fn new(session: Arc<AgentSessionApi>, sink: Arc<dyn McpAsyncTaskResultSink>) -> Self {
        let reply_id = uuid::Uuid::new_v4().simple().to_string();
        Self {
            session,
            sink,
            reply_id,
        }
    }

    /// Mirror Java `create` (Java null-checks session/sink and returns `null`;
    /// rust params are non-null by construction, so the result is always
    /// `Some` — the `Option` keeps the Java nullable call-site shape).
    pub fn create(
        session: Arc<AgentSessionApi>,
        sink: Arc<dyn McpAsyncTaskResultSink>,
    ) -> Option<Self> {
        Some(Self::new(session, sink))
    }

    pub fn reply_id(&self) -> &str {
        &self.reply_id
    }

    pub fn agent_start(&self) {
        self.publish(AgentStreamEvent::agent_start(&self.reply_id));
    }

    pub fn agent_result(&self, result: Map<String, Value>) {
        self.publish(AgentStreamEvent::agent_result(&self.reply_id, result));
    }

    pub fn agent_end(&self) {
        self.publish(AgentStreamEvent::agent_end(&self.reply_id));
    }

    pub fn model_call_start(&self) {
        self.publish(AgentStreamEvent::model_call_start(&self.reply_id));
    }

    pub fn model_call_end(&self, usage: Map<String, Value>) {
        self.publish(AgentStreamEvent::model_call_end(&self.reply_id, usage));
    }

    /// Java `textDelta(String)`: delegates with `seq=null, apply=APPLY_DELTA`.
    pub fn text_delta(&self, text: &str) {
        self.text_delta_with_seq(text, None, Some(AgentStreamEvent::APPLY_DELTA));
    }

    /// Full-arity text delta with stream identity (`seq` / `apply`) — mirrors
    /// Java `textDelta(String, Long, String)`. The `seq`/`apply` keys land on
    /// the delta frame payload (`event_payload.seq` / `.apply`, out-of-repo
    /// wire contract); no rust consumer reads them back.
    pub fn text_delta_with_seq(&self, text: &str, seq: Option<i64>, apply: Option<&str>) {
        if text.trim().is_empty() {
            return;
        }
        self.model_call_start();
        self.publish(AgentStreamEvent::text_block_delta_with_seq(
            &self.reply_id,
            Some("text"),
            text,
            seq,
            apply,
        ));
    }

    pub fn tool_call_start(&self, tool_call_id: &str, tool_name: &str) {
        self.publish(AgentStreamEvent::tool_call_start(
            &self.reply_id,
            tool_call_id,
            tool_name,
        ));
    }

    pub fn tool_call_end(&self, tool_call_id: &str, tool_name: &str) {
        self.publish(AgentStreamEvent::tool_call_end(
            &self.reply_id,
            tool_call_id,
            tool_name,
        ));
    }

    pub fn tool_result_start(&self, tool_call_id: &str, tool_name: &str) {
        self.publish(AgentStreamEvent::tool_result_start(
            &self.reply_id,
            tool_call_id,
            tool_name,
        ));
    }

    pub fn tool_result_text_delta(&self, tool_call_id: &str, tool_name: &str, text: &str) {
        if text.trim().is_empty() {
            return;
        }
        self.tool_result_start(tool_call_id, tool_name);
        self.publish(AgentStreamEvent::tool_result_text_delta(
            &self.reply_id,
            tool_call_id,
            tool_name,
            text,
            None,
            None,
        ));
    }

    pub fn tool_result_end(&self, tool_call_id: &str, tool_name: &str, state: &str) {
        self.publish(AgentStreamEvent::tool_result_end(
            &self.reply_id,
            tool_call_id,
            tool_name,
            state,
        ));
    }

    /// Serialize the event into the SSE payload and publish to the sink.
    /// Mirrors Java `publish`.
    fn publish(&self, event: AgentStreamEvent) {
        let mut payload = Map::new();
        payload.insert(
            "stage".into(),
            Value::String("background_agent_event".to_string()),
        );
        payload.insert(
            "event_type".into(),
            Value::String(event.event_type().name().to_lowercase()),
        );
        // Java `event.getReplyId()` returns `String` (may be null); here the
        // emitter always sets a reply id on the events it creates, so unwrap.
        payload.insert(
            "reply_id".into(),
            Value::String(event.reply_id().unwrap_or(&self.reply_id).to_string()),
        );
        if !event.payload().is_empty() {
            payload.insert(
                "event_payload".into(),
                Value::Object(event.payload().clone()),
            );
        }
        self.sink
            .publish(self.session.session_id(), Value::Object(payload));
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::common::exception::BaseError;
    use std::sync::Mutex;

    /// Recording sink: captures every published payload keyed by session id.
    struct RecordingSink {
        published: Mutex<Vec<(String, Value)>>,
    }

    impl McpAsyncTaskResultSink for RecordingSink {
        fn publish(&self, session_id: &str, data: Value) {
            self.published
                .lock()
                .unwrap()
                .push((session_id.to_string(), data));
        }
        fn publish_error(&self, _session_id: &str, _error: &BaseError) {}
        fn close(&self, _session_id: &str) {}
    }

    fn make_emitter() -> (BackgroundCompletionAsyncEventEmitter, Arc<RecordingSink>) {
        let session = Arc::new(AgentSessionApi::with_id(Some("bg-session")));
        let sink = Arc::new(RecordingSink {
            published: Mutex::new(Vec::new()),
        });
        let emitter = BackgroundCompletionAsyncEventEmitter::create(session, sink.clone()).unwrap();
        (emitter, sink)
    }

    #[test]
    fn create_requires_both_session_and_sink() {
        // Both present -> Some
        let session = Arc::new(AgentSessionApi::with_id(Some("s1")));
        let sink: Arc<dyn McpAsyncTaskResultSink> = Arc::new(RecordingSink {
            published: Mutex::new(Vec::new()),
        });
        assert!(BackgroundCompletionAsyncEventEmitter::create(session, sink).is_some());
    }

    #[test]
    fn reply_id_is_dashless_uuid() {
        let (emitter, _sink) = make_emitter();
        let id = emitter.reply_id();
        assert!(!id.is_empty());
        assert!(!id.contains('-'));
        assert_eq!(id.len(), 32); // UUID v4 simple = 32 hex chars
    }

    #[test]
    fn agent_start_publishes_background_agent_event() {
        let (emitter, sink) = make_emitter();
        emitter.agent_start();
        let published = sink.published.lock().unwrap();
        assert_eq!(published.len(), 1);
        let (_, data) = &published[0];
        assert_eq!(data["stage"], "background_agent_event");
        assert_eq!(data["event_type"], "agent_start");
        assert_eq!(data["reply_id"], emitter.reply_id());
        // agent_start has no payload -> event_payload omitted
        assert!(data.get("event_payload").is_none());
    }

    #[test]
    fn agent_result_carries_event_payload() {
        let (emitter, sink) = make_emitter();
        let mut result = Map::new();
        result.insert("summary".into(), Value::String("done".into()));
        emitter.agent_result(result);
        let data = &sink.published.lock().unwrap()[0].1;
        assert_eq!(data["event_type"], "agent_result");
        assert!(data.get("event_payload").is_some());
    }

    #[test]
    fn text_delta_blank_is_noop() {
        let (emitter, sink) = make_emitter();
        emitter.text_delta("   ");
        assert!(sink.published.lock().unwrap().is_empty());
    }

    #[test]
    fn text_delta_nonblank_emits_model_call_start_then_delta() {
        let (emitter, sink) = make_emitter();
        emitter.text_delta("hello");
        let published = sink.published.lock().unwrap();
        assert_eq!(published.len(), 2);
        assert_eq!(published[0].1["event_type"], "model_call_start");
        assert_eq!(published[1].1["event_type"], "text_block_delta");
        assert_eq!(published[1].1["event_payload"]["text"], "hello");
        // Shortcut path carries the java default stream identity: apply=delta.
        assert_eq!(published[1].1["event_payload"]["apply"], "delta");
        assert!(published[1].1["event_payload"].get("seq").is_none());
    }

    #[test]
    fn text_delta_with_seq_writes_seq_and_apply_frame_keys() {
        let (emitter, sink) = make_emitter();
        emitter.text_delta_with_seq("hello", Some(3), Some("replace"));
        let published = sink.published.lock().unwrap();
        assert_eq!(published.len(), 2);
        assert_eq!(published[0].1["event_type"], "model_call_start");
        assert_eq!(published[1].1["event_type"], "text_block_delta");
        let payload = published[1].1["event_payload"].clone();
        assert_eq!(payload["text"], "hello");
        assert_eq!(payload["seq"], 3);
        assert_eq!(payload["apply"], "replace");
        // Blank text still no-ops even with identity args.
        emitter.text_delta_with_seq("   ", Some(4), Some("replace"));
        drop(published);
        assert_eq!(sink.published.lock().unwrap().len(), 2);
    }

    #[test]
    fn tool_lifecycle_methods_emit_distinct_types() {
        let (emitter, sink) = make_emitter();
        emitter.tool_call_start("tc1", "search");
        emitter.tool_call_end("tc1", "search");
        emitter.tool_result_start("tc1", "search");
        emitter.tool_result_text_delta("tc1", "search", "hit");
        emitter.tool_result_end("tc1", "search", "success");
        let published = sink.published.lock().unwrap();
        let types: Vec<&str> = published
            .iter()
            .map(|(_, d)| d["event_type"].as_str().unwrap())
            .collect();
        assert_eq!(
            types,
            vec![
                "tool_call_start",
                "tool_call_end",
                "tool_result_start",
                // tool_result_text_delta emits tool_result_start then the delta
                "tool_result_start",
                "tool_result_text_delta",
                "tool_result_end",
            ]
        );
    }
}
