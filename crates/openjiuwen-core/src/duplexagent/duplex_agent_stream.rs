//! Public agent-stream API for application rails and SSE adapters - mirrors
//! Java `com.openjiuwen.core.duplexagent.DuplexAgentStream` (a final class of
//! static methods -> a unit struct of associated functions).
//!
//! Prefer this over the fine-grained types under [`crate::duplexagent::stream`]
//! (`AgentStreamSessionSupport` / `AgentStreamEventEmitter` construction
//! helpers) / the task-local emitter plumbing in `react_round_context`.
//! Orchestration / demo/SSE code should write streams through this facade.
//!
//! Port mapping:
//! - `prepareStreamingSession` / `hasOutputStream` / `hasAgentEvents` /
//!   `shouldStreamModel` / `write` / `writeToolResultTextDelta` ->
//!   `stream::agent_stream_event_session_support` (+ `AgentStreamEvent`)
//! - `replyIdFrom` / `emitterFrom` differ from Java: Java reads the emitter out
//!   of `ctx.extra[EMITTER_CONTEXT_KEY]`; rust cannot stash an
//!   `Arc<AgentStreamEventEmitter>` inside the JSON-valued `ctx.extra`, so the
//!   emitter lives in the `react_round_context` task-local
//!   ([`set_stream_event_emitter`] / [`current_stream_event_emitter`]) and this
//!   facade reads that. Rails / JNI callbacks running outside the copy of the
//!   task-local (or after barge) should rebind via
//!   `remote_tool_column_bridge::bind` (process-wide A2A path) — see the review
//!   card ("Rust 从不把 emitter 写入 JSON extra；重建的 Java
//!   `AgentCallbackContext` 无活 emitter").
//! - `isAgentStreamEvent` / `asEvent` -> [`AgentStreamEvent::from_map`]
//!   (rust `AgentStreamEvent` is a typed struct; the Java `instanceof`/
//!   cast pair folds into a map parse).

use serde_json::{Map, Value};

use crate::duplexagent::schema::react_round_context::{
    current_stream_event_emitter, set_stream_event_emitter,
};
use crate::duplexagent::stream::agent_stream_event::AgentStreamEvent;
use crate::duplexagent::stream::agent_stream_event_emitter::AgentStreamEventEmitter;
use crate::duplexagent::stream::agent_stream_event_session_support as session_support;
use crate::duplexagent::stream::agent_stream_event_type::AgentStreamEventType;
use crate::session::agent_session::AgentSessionApi;

/// Session-context key under which Java stashes the stream emitter in
/// `ctx.extra`. Mirrors Java `EMITTER_CONTEXT_KEY` /
/// `AgentStreamEventEmitter.CONTEXT_KEY`. Retained for parity; rust keeps the
/// emitter in the `react_round_context` task-local instead (see the module
/// doc), so this key is documentation-weight only here.
pub const EMITTER_CONTEXT_KEY: &str = "_agent_stream_event_emitter";

/// Public facade - mirrors Java `DuplexAgentStream`.
pub struct DuplexAgentStream;

impl DuplexAgentStream {
    pub fn prepare_streaming_session(session: &AgentSessionApi) {
        session_support::prepare_streaming_session(session);
    }

    pub fn has_output_stream(session: &AgentSessionApi) -> bool {
        session_support::has_output_stream(session)
    }

    pub fn has_agent_events(session: &AgentSessionApi) -> bool {
        session_support::has_agent_events(session)
    }

    /// Whether model output should stream for the session (output stream OR
    /// agent events). Mirrors Java `shouldStreamModel` and the rust
    /// `reactloop::react_loop_stream_support::should_stream_model` definition.
    pub fn should_stream_model(session: &AgentSessionApi) -> bool {
        session_support::has_output_stream(session) || session_support::has_agent_events(session)
    }

    pub fn write(
        session: &AgentSessionApi,
        event: &AgentStreamEvent,
    ) -> Result<(), crate::common::exception::BaseError> {
        session_support::write_agent_stream_event(session, event)
    }

    /// Convenience: write a `TOOL_RESULT_TEXT_DELTA` event - mirrors Java
    /// `writeToolResultTextDelta`.
    pub fn write_tool_result_text_delta(
        session: &AgentSessionApi,
        reply_id: &str,
        payload: Map<String, Value>,
    ) -> Result<(), crate::common::exception::BaseError> {
        let event = AgentStreamEvent::new(
            AgentStreamEventType::ToolResultTextDelta,
            Some(reply_id.to_string()),
            payload,
        );
        Self::write(session, &event)
    }

    /// Reply id from the task-local stream emitter (Java reads `ctx.extra`; see
    /// the module doc for why rust reads the react-round task-local instead).
    pub fn reply_id_from() -> Option<String> {
        Self::emitter_from().map(|e| e.reply_id().to_string())
    }

    /// The bound `AgentStreamEventEmitter` from the current react round, or
    /// `None` outside a scope / after the emitter was not bound.
    pub fn emitter_from() -> Option<std::sync::Arc<AgentStreamEventEmitter>> {
        current_stream_event_emitter()
    }

    /// Bind the emitter for the current round scope (convenience over the
    /// underlying task-local setter; mirrors Java `registerStreamEventEmitter`).
    pub fn register_emitter(emitter: std::sync::Arc<AgentStreamEventEmitter>) {
        set_stream_event_emitter(emitter);
    }

    /// Whether `raw` parses as an `AgentStreamEvent` - mirrors Java
    /// `isAgentStreamEvent` (over a `Value` instead of `Object`).
    pub fn is_agent_stream_event(raw: &Value) -> bool {
        raw.as_object()
            .map(AgentStreamEvent::from_map)
            .map(|r| r.is_ok())
            .unwrap_or(false)
    }

    /// Parse `raw` as an `AgentStreamEvent`, or `None` - mirrors Java
    /// `asEvent`. A non-object `raw` yields `None`.
    pub fn as_event(raw: &Value) -> Option<AgentStreamEvent> {
        let map = raw.as_object()?;
        AgentStreamEvent::from_map(map).ok()
    }

    pub fn is_agent_result(event: Option<&AgentStreamEvent>) -> bool {
        event
            .map(|e| e.event_type() == AgentStreamEventType::AgentResult)
            .unwrap_or(false)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::duplexagent::stream::agent_stream_event_session_support as session_support;
    use std::sync::Arc;

    fn enabled_session() -> Arc<AgentSessionApi> {
        let s = Arc::new(AgentSessionApi::empty());
        session_support::enable_agent_events(&s);
        s
    }

    fn plain_session() -> Arc<AgentSessionApi> {
        Arc::new(AgentSessionApi::empty())
    }

    #[test]
    fn prepare_and_predicates_match_gold() {
        let plain = plain_session();
        assert!(!DuplexAgentStream::has_agent_events(&plain));
        // `AgentSessionApi::empty()` pre-registers the default modes
        // (Output/Trace/Custom), so an output writer exists by default.
        assert!(DuplexAgentStream::has_output_stream(&plain));
        assert!(DuplexAgentStream::should_stream_model(&plain));

        let on = enabled_session();
        DuplexAgentStream::prepare_streaming_session(&on);
        assert!(DuplexAgentStream::has_agent_events(&on));
        assert!(DuplexAgentStream::has_output_stream(&on));
        assert!(DuplexAgentStream::should_stream_model(&on));
    }

    #[test]
    fn write_tool_result_text_delta_round_trips() {
        let on = enabled_session();
        let mut payload = Map::new();
        payload.insert("text".to_string(), Value::String("hi".into()));
        DuplexAgentStream::write_tool_result_text_delta(&on, "reply-1", payload)
            .expect("delta write must succeed");
        // no panic / error is the observable contract on an enabled session.
    }

    #[test]
    fn write_is_noop_without_agent_events() {
        let plain = plain_session();
        let ev = AgentStreamEvent::agent_start("reply-x");
        DuplexAgentStream::write(&plain, &ev).expect("noop write returns ok");
    }

    #[test]
    fn as_event_and_is_agent_stream_event_parse() {
        let ev = AgentStreamEvent::agent_result("r1", {
            let mut m = Map::new();
            m.insert("k".into(), Value::from("v"));
            m
        });
        let raw = Value::Object(ev.to_map());
        assert!(DuplexAgentStream::is_agent_stream_event(&raw));
        let parsed = DuplexAgentStream::as_event(&raw).expect("must parse");
        assert_eq!(parsed.event_type(), AgentStreamEventType::AgentResult);
        assert!(DuplexAgentStream::is_agent_result(Some(&parsed)));

        let non_event = Value::String("nope".into());
        assert!(!DuplexAgentStream::is_agent_stream_event(&non_event));
        assert!(DuplexAgentStream::as_event(&non_event).is_none());
        assert!(!DuplexAgentStream::is_agent_result(None));
    }

    #[tokio::test]
    async fn emitter_bind_resolves_in_scope() {
        let on = enabled_session();
        let emitter =
            Arc::new(AgentStreamEventEmitter::maybe_create(&on).expect("enabled session"));
        let expected_reply_id = emitter.reply_id().to_string();

        // Bind + resolve inside the task scope (register_emitter is a no-op
        // outside a bound scope, matching the underlying task-local setter).
        let reply = crate::duplexagent::schema::react_round_context::bind_task_scope(
            Some("scope-emitter-test".into()),
            async {
                DuplexAgentStream::register_emitter(Arc::clone(&emitter));
                assert!(DuplexAgentStream::emitter_from().is_some());
                DuplexAgentStream::reply_id_from()
            },
        )
        .await;
        assert_eq!(reply, Some(expected_reply_id));
        // Outside the scope the task-local is empty again.
        assert!(DuplexAgentStream::emitter_from().is_none());
    }
}
