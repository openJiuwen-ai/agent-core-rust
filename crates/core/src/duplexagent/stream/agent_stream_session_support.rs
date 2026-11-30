//! Bridges `AgentStreamEvent` streaming onto the session stream. Mirrors Java
//! `AgentStreamSessionSupport`.
//!
//! The Java class exists mainly to paper over `openjiuwen_src`'s
//! `StreamMode` lacking an `AGENT_EVENTS` variant (only OUTPUT / TRACE /
//! CUSTOM — mirrors the Java `AgentStreamSessionSupport` javadoc); the rust
//! `StreamMode` likewise has no `AgentEvents` variant, so agent events are
//! folded into `OutputSchema` frames (see
//! [`super::agent_stream_event::AgentStreamEvent::to_output_schema`]) and
//! written via a transient `StreamWriter`, matching the Java transient writer
//! semantics.

use std::collections::HashMap;
use std::sync::{Arc, Mutex, OnceLock};

use serde_json::Value;

use crate::common::exception::BaseError;
use crate::session::agent_session::{AgentSession, AgentSessionApi};
use crate::session::stream::StreamMode;
use crate::session::stream_emitter::{default_writer, StreamWriter};

use super::agent_stream_event::AgentStreamEvent;

/// Optional process-wide live drain: push `AgentStreamEvent` straight into the
/// owning JNI `streamCb` (matched by `reply_id`) while A2A / tool invoke blocks
/// the React worker. When the handler returns `true`, the session mpsc write is
/// skipped to avoid double delivery when `ParallelControllerStream` later drains.
pub type AgentStreamLiveDrainHandler =
    Arc<dyn Fn(&AgentStreamEvent) -> bool + Send + Sync + 'static>;

/// Called when an [`AgentStreamEventEmitter`] is created so the host can bind
/// `reply_id` → the currently active `streamCb` (JNI barge routing).
/// Second arg is the React/`stream_task_id` when available (task-local scope).
pub type ReplyIdBindHandler = Arc<dyn Fn(&str, Option<&str>) + Send + Sync + 'static>;

/// Called when parallel stream stamps `stream_task_id` under the JNI streamCb
/// scope so reply_id bind can resolve ownership without `stack.last()`.
pub type StreamTaskBindHandler = Arc<dyn Fn(&str) + Send + Sync + 'static>;

fn live_drain_slot() -> &'static Mutex<Option<AgentStreamLiveDrainHandler>> {
    static CELL: OnceLock<Mutex<Option<AgentStreamLiveDrainHandler>>> = OnceLock::new();
    CELL.get_or_init(|| Mutex::new(None))
}

fn reply_id_bind_slot() -> &'static Mutex<Option<ReplyIdBindHandler>> {
    static CELL: OnceLock<Mutex<Option<ReplyIdBindHandler>>> = OnceLock::new();
    CELL.get_or_init(|| Mutex::new(None))
}

fn stream_task_bind_slot() -> &'static Mutex<Option<StreamTaskBindHandler>> {
    static CELL: OnceLock<Mutex<Option<StreamTaskBindHandler>>> = OnceLock::new();
    CELL.get_or_init(|| Mutex::new(None))
}

/// Install a process-wide live drain handler (called from JNI OnLoad).
pub fn set_agent_stream_live_drain_handler(handler: Option<AgentStreamLiveDrainHandler>) {
    *live_drain_slot().lock().unwrap_or_else(|e| e.into_inner()) = handler;
}

/// Install a process-wide reply_id→streamCb bind hook (called from JNI OnLoad).
pub fn set_reply_id_bind_handler(handler: Option<ReplyIdBindHandler>) {
    *reply_id_bind_slot()
        .lock()
        .unwrap_or_else(|e| e.into_inner()) = handler;
}

/// Install stream_task_id→streamCb ownership hook (JNI OnLoad).
pub fn set_stream_task_bind_handler(handler: Option<StreamTaskBindHandler>) {
    *stream_task_bind_slot()
        .lock()
        .unwrap_or_else(|e| e.into_inner()) = handler;
}

/// Notify the host that a new emitter `reply_id` belongs to the active streamCb.
pub fn notify_reply_id_bound(reply_id: &str) {
    if reply_id.is_empty() {
        return;
    }
    let handler = reply_id_bind_slot()
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .clone();
    if let Some(h) = handler {
        let task_id = crate::duplexagent::schema::react_round_context::current_task_id();
        h(reply_id, task_id.as_deref());
    }
}

/// Notify the host that `stream_task_id` was stamped for the active streamCb.
pub fn notify_stream_task_bound(stream_task_id: &str) {
    if stream_task_id.is_empty() {
        return;
    }
    let handler = stream_task_bind_slot()
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .clone();
    if let Some(h) = handler {
        h(stream_task_id);
    }
}

fn invoke_agent_stream_live_drain(event: &AgentStreamEvent) -> bool {
    let handler = live_drain_slot()
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .clone();
    let Some(h) = handler else {
        return false;
    };
    h(event)
}

/// State key marking that agent-event streaming is enabled for a session.
pub const AGENT_EVENTS_ENABLED_STATE_KEY: &str = "_agent_events_stream_enabled";

/// Register the default writers for any missing `modes` on the session - mirrors
/// Java `ensureStreamModes`.
pub fn ensure_stream_modes(session: &AgentSessionApi, modes: &[StreamMode]) {
    if modes.is_empty() {
        return;
    }
    ensure_stream_modes_inner(&session.get_inner(), modes);
}

/// `&AgentSession` overload — the emitter holds an `Arc<AgentSession>` (the
/// shared inner; `AgentSessionApi` is not `Clone`), so it reaches the writer
/// manager through this inner handle without owning the wrapping `AgentSessionApi`.
fn ensure_stream_modes_inner(session: &AgentSession, modes: &[StreamMode]) {
    if modes.is_empty() {
        return;
    }
    let mgr = session.stream_writer_manager();
    let emitter = mgr.get_stream_emitter();
    for &mode in modes {
        if mgr.get_writer(mode).is_some() {
            continue;
        }
        // Match Java `ensureStreamModes`: each mode gets its default writer with
        // the mode-specific `fromMap` validator (not a bare unvalidated writer).
        mgr.add_writer(mode, default_writer(mode, emitter.clone()));
    }
}

/// Mark the session as agent-event-enabled - mirrors Java `enableAgentEvents`.
pub fn enable_agent_events(session: &AgentSessionApi) {
    enable_agent_events_inner(&session.get_inner());
}

/// `&AgentSession` overload — writes the flag into the session's global state.
fn enable_agent_events_inner(session: &AgentSession) {
    let mut state = HashMap::new();
    state.insert(
        AGENT_EVENTS_ENABLED_STATE_KEY.to_string(),
        Value::Bool(true),
    );
    session.state().update_global(&state);
}

/// Ensure output mode + enable agent events - mirrors Java
/// `prepareStreamingSession`.
pub fn prepare_streaming_session(session: &AgentSessionApi) {
    ensure_stream_modes(session, &[StreamMode::Output]);
    enable_agent_events(session);
}

/// Whether agent-event streaming is enabled for the session - mirrors Java
/// `hasAgentEvents`.
pub fn has_agent_events(session: &AgentSessionApi) -> bool {
    has_agent_events_inner(&session.get_inner())
}

/// `&AgentSession` overload — reads the flag from the session's global state.
fn has_agent_events_inner(session: &AgentSession) -> bool {
    session
        .state()
        .get_global(AGENT_EVENTS_ENABLED_STATE_KEY)
        .map(|v| v.as_bool().unwrap_or(false))
        .unwrap_or(false)
}

/// Whether the session has an output writer - mirrors Java `hasOutputStream`.
pub fn has_output_stream(session: &AgentSessionApi) -> bool {
    session
        .get_inner()
        .stream_writer_manager()
        .get_output_writer()
        .is_some()
}

/// Whether the session can stream model tokens (OUTPUT writer and/or
/// agent-events) - mirrors Java `AgentStreamSessionSupport.shouldStreamModel`
/// (`hasOutputStream(session) || hasAgentEvents(session)`).
pub fn should_stream_model(session: &AgentSessionApi) -> bool {
    has_output_stream(session) || has_agent_events(session)
}

/// Write an `AgentStreamEvent` to the session stream as a folded `OutputSchema`
/// frame via a transient writer - mirrors Java `writeAgentStreamEvent`. No-op
/// when the session is null or agent events are disabled.
pub fn write_agent_stream_event(
    session: &AgentSessionApi,
    event: &AgentStreamEvent,
) -> Result<(), BaseError> {
    write_agent_stream_event_inner(&session.get_inner(), event)
}

/// `&AgentSession` overload — the emitter drives this through its shared inner
/// handle. No-op when agent events are disabled.
pub(crate) fn write_agent_stream_event_inner(
    session: &AgentSession,
    event: &AgentStreamEvent,
) -> Result<(), BaseError> {
    if !has_agent_events_inner(session) {
        return Ok(());
    }
    // Prefer live drain into the owning JNI streamCb (matched by reply_id)
    // when registered. That path reaches Java mid-flight while A2A blocks a
    // worker; writing only to the session mpsc would wait for
    // ParallelControllerStream::next to drain. Never fall back to the newest
    // streamCb — that mis-attributes barge POI to the interrupting query.
    if invoke_agent_stream_live_drain(event) {
        return Ok(());
    }
    // Background U*d has no streamCb (live_drain miss). Falling through to the
    // shared session mpsc lets the still-open FG ParallelControllerStream drain
    // those frames into CHAT-STREAM as event=message (「后台 navi-agent…」).
    // Java has no live_drain; gold keeps U*d text on ASYNC_SUMMARY. With
    // live_drain, an unowned reply_id must not pollute the FG queue.
    if crate::duplexagent::schema::react_round_context::is_background_completion_round() {
        log::debug!(
            "agent_stream_event skip (background completion round) event={:?} reply={:?} text={:?}",
            event.event_type(),
            event.reply_id(),
            event.text()
        );
        return Ok(());
    }
    let mgr = session.stream_writer_manager();
    let emitter = mgr.get_stream_emitter();
    let writer = StreamWriter::new(StreamMode::Custom, emitter);
    let result = writer.write_sync(event.to_output_schema());
    log::debug!(
        "agent_stream_event mpsc write event={:?} reply={:?} text={:?} result={}",
        event.event_type(),
        event.reply_id(),
        event.text(),
        if result.is_ok() { "ok" } else { "err" }
    );
    result
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::duplexagent::stream::agent_stream_event::AgentStreamEvent;
    use std::sync::atomic::{AtomicUsize, Ordering as AtomicOrdering};

    #[test]
    fn live_drain_handler_receives_reply_id() {
        let hits = Arc::new(AtomicUsize::new(0));
        let hits2 = Arc::clone(&hits);
        set_agent_stream_live_drain_handler(Some(Arc::new(move |event| {
            if event.reply_id() == Some("reply-barge-1") {
                hits2.fetch_add(1, AtomicOrdering::SeqCst);
                return true;
            }
            false
        })));
        let event = AgentStreamEvent::agent_start("reply-barge-1");
        assert!(invoke_agent_stream_live_drain(&event));
        assert_eq!(hits.load(AtomicOrdering::SeqCst), 1);
        let other = AgentStreamEvent::agent_start("reply-other");
        assert!(!invoke_agent_stream_live_drain(&other));
        set_agent_stream_live_drain_handler(None);
    }

    #[test]
    fn notify_reply_id_bound_invokes_handler() {
        let hits = Arc::new(AtomicUsize::new(0));
        let hits2 = Arc::clone(&hits);
        set_reply_id_bind_handler(Some(Arc::new(move |rid, _task| {
            if rid == "reply-x" {
                hits2.fetch_add(1, AtomicOrdering::SeqCst);
            }
        })));
        notify_reply_id_bound("reply-x");
        assert_eq!(hits.load(AtomicOrdering::SeqCst), 1);
        set_reply_id_bind_handler(None);
    }

    #[tokio::test]
    async fn ensure_stream_modes_adds_validated_writers() {
        // Session with only OUTPUT: ensure_stream_modes must add TRACE/CUSTOM
        // writers carrying the mode-specific `fromMap` validator (Java
        // `ensureStreamModes` builds each default writer via its switch).
        let session = AgentSession::with_id("s");
        ensure_stream_modes_inner(&session, &[StreamMode::Trace, StreamMode::Custom]);

        let trace = session
            .stream_writer_manager()
            .get_writer(StreamMode::Trace)
            .expect("trace writer should be registered");
        assert_eq!(trace.schema_type_name(), "TraceSchema");

        // Empty map is rejected by TraceSchema::from_map ("data is null") only
        // when the validator is wired; a bare StreamWriter would instead frame
        // it as an OutputSchema and succeed.
        let err = trace
            .write_value(serde_json::json!({}))
            .await
            .expect_err("empty trace frame should fail validation");
        assert!(err.to_string().contains("data is null"));

        let custom = session
            .stream_writer_manager()
            .get_writer(StreamMode::Custom)
            .expect("custom writer should be registered");
        assert_eq!(custom.schema_type_name(), "CustomSchema");
    }
}
