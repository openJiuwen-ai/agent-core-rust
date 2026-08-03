//! Bridges `AgentStreamEvent` streaming onto the session stream. Mirrors Java
//! `AgentStreamSessionSupport`.
//!
//! The Java class exists mainly to paper over BBP 0.1.12 lacking
//! `StreamMode.AGENT_EVENTS`; the rust `StreamMode` likewise has no
//! `AgentEvents` variant, so agent events are folded into `OutputSchema`
//! frames (see [`super::agent_stream_event::AgentStreamEvent::to_output_schema`])
//! and written via a transient `StreamWriter`, matching the Java transient
//! writer semantics.

use std::collections::HashMap;

use serde_json::Value;

use crate::common::exception::BaseError;
use crate::session::agent_session::{AgentSession, AgentSessionApi};
use crate::session::stream::StreamMode;
use crate::session::stream_emitter::StreamWriter;

use super::agent_stream_event::AgentStreamEvent;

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
        mgr.add_writer(mode, StreamWriter::new(mode, emitter.clone()));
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
    let mgr = session.stream_writer_manager();
    let emitter = mgr.get_stream_emitter();
    let writer = StreamWriter::new(StreamMode::Custom, emitter);
    writer.write_sync(event.to_output_schema())
}
