//! Emits [`AgentStreamEvent`]s into an [`AgentSessionApi`] when agent-event
//! streaming is enabled. Mirrors Java `AgentStreamEventEmitter`.
//!
//! Concurrency port: Java `AtomicBoolean` -> `AtomicBool`; Java
//! `ConcurrentHashMap.newKeySet()` -> `Mutex<HashSet<String>>` (the emitter is
//! used from a single driving task; `Mutex` suffices and stays `Send + Sync`).

use std::collections::HashSet;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};

use crate::session::agent_session::{AgentSession, AgentSessionApi};

use super::agent_stream_event::AgentStreamEvent;
use super::agent_stream_session_support::{
    has_agent_events, notify_reply_id_bound, write_agent_stream_event_inner,
};

/// Session-context key under which the Java emitter is stashed in `ctx.extra`
/// (mirrors Java `AgentStreamEventEmitter.CONTEXT_KEY`; `fromCallbackContext`
/// reads it back). Retained for parity; the rust binding cannot store an
/// `Arc<AgentStreamEventEmitter>` in the JSON-valued `ctx.extra`, so the
/// emitter lives in the `react_round_context` task-local instead (see the
/// `duplex_agent_stream` module doc).
pub const CONTEXT_KEY: &str = "_agent_stream_event_emitter";

const TEXT_BLOCK_ID: &str = "text";

fn next_reply_id() -> String {
    // Mirrors Java `AgentStreamEventEmitter.maybeCreate`:
    // `UUID.randomUUID().toString().replace("-", "")` — a full 32-hex, no-dash
    // UUID. (`new_v4().to_string().replace('-', "")` rather than `.simple()`
    // so compression behavior can never shorten it like the Java replace does.)
    uuid::Uuid::new_v4().to_string().replace('-', "")
}

/// Stateful emitter tracking open agent/model/text/tool blocks for one reply.
///
/// Holds an `Arc<AgentSession>` (the shared session *inner* that owns the
/// stream writer manager + global state) rather than an `Arc<AgentSessionApi>`,
/// because `AgentSessionApi` is not `Clone` (it carries `AtomicU8`/`Mutex`
/// fields). The emitter only needs the inner to (a) read the agent-events flag
/// from global state and (b) write folded `OutputSchema` frames onto the stream
/// — both of which `AgentSession` exposes. Mirrors Java holding the session
/// reference; the shared `Arc<AgentSession>` is exactly the live handle the
/// `ParallelControllerStream` reads from, so events flow through.
pub struct AgentStreamEventEmitter {
    session: Arc<AgentSession>,
    reply_id: String,
    agent_started: AtomicBool,
    model_call_open: AtomicBool,
    text_block_open: AtomicBool,
    open_tool_calls: Mutex<HashSet<String>>,
    open_tool_results: Mutex<HashSet<String>>,
    streamed_tool_result_ids: Mutex<HashSet<String>>,
}

impl AgentStreamEventEmitter {
    fn new(session: Arc<AgentSession>, reply_id: String) -> Self {
        // Bind reply_id → active JNI streamCb so live drain never falls back to
        // the newest barge callback (see jni_stream_callback reply routing).
        notify_reply_id_bound(&reply_id);
        Self {
            session,
            reply_id,
            agent_started: AtomicBool::new(false),
            model_call_open: AtomicBool::new(false),
            text_block_open: AtomicBool::new(false),
            open_tool_calls: Mutex::new(HashSet::new()),
            open_tool_results: Mutex::new(HashSet::new()),
            streamed_tool_result_ids: Mutex::new(HashSet::new()),
        }
    }

    /// Create an emitter iff the session has agent events enabled - mirrors
    /// Java `maybeCreate` (returns `None` otherwise). Takes `&AgentSessionApi`
    /// and clones the shared `Arc<AgentSession>` inner — no `AgentSessionApi`
    /// ownership needed.
    pub fn maybe_create(session: &AgentSessionApi) -> Option<Self> {
        if !has_agent_events(session) {
            return None;
        }
        Some(Self::new(session.get_inner(), next_reply_id()))
    }

    pub fn reply_id(&self) -> &str {
        &self.reply_id
    }

    fn write(&self, event: AgentStreamEvent) {
        if let Err(e) = write_agent_stream_event_inner(&self.session, &event) {
            log::warn!("[AgentStreamEventEmitter] write failed: {}", e);
        }
    }

    pub fn agent_start(&self) {
        if self
            .agent_started
            .compare_exchange(false, true, Ordering::SeqCst, Ordering::SeqCst)
            .is_ok()
        {
            self.write(AgentStreamEvent::agent_start(&self.reply_id));
        }
    }

    pub fn agent_result(&self, result: serde_json::Map<String, serde_json::Value>) {
        self.write(AgentStreamEvent::agent_result(&self.reply_id, result));
    }

    pub fn agent_end(&self) {
        self.close_open_blocks();
        self.write(AgentStreamEvent::agent_end(&self.reply_id));
    }

    pub fn model_call_start(&self) {
        self.agent_start();
        self.close_text_block();
        if self
            .model_call_open
            .compare_exchange(false, true, Ordering::SeqCst, Ordering::SeqCst)
            .is_ok()
        {
            self.write(AgentStreamEvent::model_call_start(&self.reply_id));
        }
    }

    pub fn model_call_end(&self, usage: serde_json::Map<String, serde_json::Value>) {
        self.close_text_block();
        if self
            .model_call_open
            .compare_exchange(true, false, Ordering::SeqCst, Ordering::SeqCst)
            .is_ok()
        {
            self.write(AgentStreamEvent::model_call_end(&self.reply_id, usage));
        }
    }

    /// Java `textDelta(String)`: delegates with `seq=null, apply=APPLY_DELTA`.
    pub fn text_delta(&self, text: &str) {
        self.text_delta_with_seq(text, None, Some(AgentStreamEvent::APPLY_DELTA));
    }

    /// Full-arity text delta with stream identity (`seq` / `apply`) — mirrors
    /// Java `textDelta(String, Long, String)`. The `seq`/`apply` keys land on
    /// the delta frame payload (out-of-repo wire contract); no rust consumer
    /// reads them back.
    pub fn text_delta_with_seq(&self, text: &str, seq: Option<i64>, apply: Option<&str>) {
        if text.trim().is_empty() {
            return;
        }
        self.model_call_start();
        if self
            .text_block_open
            .compare_exchange(false, true, Ordering::SeqCst, Ordering::SeqCst)
            .is_ok()
        {
            self.write(AgentStreamEvent::text_block_start(
                &self.reply_id,
                Some(TEXT_BLOCK_ID),
            ));
        }
        self.write(AgentStreamEvent::text_block_delta_with_seq(
            &self.reply_id,
            Some(TEXT_BLOCK_ID),
            text,
            seq,
            apply,
        ));
    }

    pub fn tool_call_start(&self, tool_call_id: &str, tool_name: &str) {
        self.agent_start();
        if tool_call_id.trim().is_empty() {
            return;
        }
        if self
            .open_tool_calls
            .lock()
            .unwrap()
            .insert(tool_call_id.to_string())
        {
            self.write(AgentStreamEvent::tool_call_start(
                &self.reply_id,
                tool_call_id,
                tool_name,
            ));
        }
    }

    pub fn tool_call_end(&self, tool_call_id: &str, tool_name: &str) {
        if tool_call_id.trim().is_empty() {
            return;
        }
        if self.open_tool_calls.lock().unwrap().remove(tool_call_id) {
            self.write(AgentStreamEvent::tool_call_end(
                &self.reply_id,
                tool_call_id,
                tool_name,
            ));
        }
    }

    pub fn tool_result_start(&self, tool_call_id: &str, tool_name: &str) {
        self.agent_start();
        if tool_call_id.trim().is_empty() {
            return;
        }
        if self
            .open_tool_results
            .lock()
            .unwrap()
            .insert(tool_call_id.to_string())
        {
            self.write(AgentStreamEvent::tool_result_start(
                &self.reply_id,
                tool_call_id,
                tool_name,
            ));
        }
    }

    /// Full-arity tool-result text delta; the shorter overloads delegate here
    /// with `seq=null, apply=APPLY_DELTA` (mirrors Java's overload chain).
    pub fn tool_result_text_delta(
        &self,
        tool_call_id: &str,
        tool_name: &str,
        text: &str,
        display_style: Option<&str>,
        status: Option<i64>,
    ) {
        self.tool_result_text_delta_with_seq(
            tool_call_id,
            tool_name,
            text,
            display_style,
            status,
            None,
            Some(AgentStreamEvent::APPLY_DELTA),
        );
    }

    /// Full-arity tool-result text delta with stream identity (`seq` /
    /// `apply`) — mirrors Java `toolResultTextDelta(..., displayStyle, status,
    /// seq, apply)`. The `seq`/`apply` keys land on the delta frame payload
    /// (out-of-repo wire contract); no rust consumer reads them back.
    pub fn tool_result_text_delta_with_seq(
        &self,
        tool_call_id: &str,
        tool_name: &str,
        text: &str,
        display_style: Option<&str>,
        status: Option<i64>,
        seq: Option<i64>,
        apply: Option<&str>,
    ) {
        if text.trim().is_empty() {
            return;
        }
        self.tool_result_start(tool_call_id, tool_name);
        if tool_call_id.trim().is_empty() {
            return;
        }
        self.streamed_tool_result_ids
            .lock()
            .unwrap()
            .insert(tool_call_id.to_string());
        self.write(AgentStreamEvent::tool_result_text_delta_with_seq(
            &self.reply_id,
            tool_call_id,
            tool_name,
            text,
            display_style,
            status,
            seq,
            apply,
        ));
    }

    pub fn tool_result_text_delta_simple(&self, tool_call_id: &str, tool_name: &str, text: &str) {
        self.tool_result_text_delta(tool_call_id, tool_name, text, None, None);
    }

    pub fn tool_result_end(&self, tool_call_id: &str, tool_name: &str, state: &str) {
        if tool_call_id.trim().is_empty() {
            return;
        }
        if !self.open_tool_results.lock().unwrap().remove(tool_call_id) {
            return;
        }
        self.write(AgentStreamEvent::tool_result_end(
            &self.reply_id,
            tool_call_id,
            tool_name,
            state,
        ));
    }

    /// Emit fallback text only if this tool result has not already streamed -
    /// mirrors Java `toolResultFallbackText`.
    pub fn tool_result_fallback_text(&self, tool_call_id: &str, tool_name: &str, text: &str) {
        if tool_call_id.trim().is_empty() {
            return;
        }
        if self
            .streamed_tool_result_ids
            .lock()
            .unwrap()
            .contains(tool_call_id)
        {
            return;
        }
        self.tool_result_text_delta_simple(tool_call_id, tool_name, text);
    }

    fn close_text_block(&self) {
        if self
            .text_block_open
            .compare_exchange(true, false, Ordering::SeqCst, Ordering::SeqCst)
            .is_ok()
        {
            self.write(AgentStreamEvent::text_block_end(
                &self.reply_id,
                Some(TEXT_BLOCK_ID),
            ));
        }
    }

    fn close_open_blocks(&self) {
        self.close_text_block();
        if self
            .model_call_open
            .compare_exchange(true, false, Ordering::SeqCst, Ordering::SeqCst)
            .is_ok()
        {
            self.write(AgentStreamEvent::model_call_end(
                &self.reply_id,
                serde_json::Map::new(),
            ));
        }
    }

    /// Force-close any open blocks (drop guard) - mirrors the Java finalizer
    /// path used by callers that tear down without `agent_end`.
    pub fn close(&self) {
        self.close_open_blocks();
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::session::agent_session::AgentSessionApi;

    fn enabled_session() -> Arc<AgentSessionApi> {
        let s = Arc::new(AgentSessionApi::empty());
        super::super::agent_stream_session_support::enable_agent_events(&s);
        s
    }

    #[test]
    fn maybe_create_respects_flag() {
        let off = Arc::new(AgentSessionApi::empty());
        assert!(AgentStreamEventEmitter::maybe_create(&off).is_none());
        let on = enabled_session();
        assert!(AgentStreamEventEmitter::maybe_create(&on).is_some());
    }

    /// reply_id mirrors Java `UUID.randomUUID().toString().replace("-", "")`:
    /// a 32-hex string with no dashes (SSE consumers must not depend on a
    /// `reply-...` prefix).
    #[test]
    fn reply_id_is_uuid_without_dashes() {
        let s = enabled_session();
        let e = AgentStreamEventEmitter::maybe_create(&s).unwrap();
        let rid = e.reply_id();
        assert_eq!(rid.len(), 32, "UUID minus dashes is 32 chars, got: {rid}");
        assert!(
            rid.chars().all(|c| c.is_ascii_hexdigit()),
            "reply_id must be hex-only, got: {rid}"
        );
        assert!(
            !rid.contains('-'),
            "reply_id must contain no dashes, got: {rid}"
        );
    }

    #[test]
    fn emits_lifecycle_sequence() {
        let s = enabled_session();
        let e = AgentStreamEventEmitter::maybe_create(&s).unwrap();
        e.agent_start();
        e.model_call_start();
        e.text_delta("hi");
        e.text_delta("");
        e.tool_call_start("tc1", "search");
        e.tool_call_end("tc1", "search");
        e.model_call_end(serde_json::Map::new());
        e.agent_end();
        // second agent_start is a no-op (already started) - just ensure no panic
        e.agent_start();
        e.close();
    }

    /// Blank tool_call_id is a no-op across the tool lifecycle methods — mirrors
    /// Java `toolCallId != null` guards on `toolCallStart/End`,
    /// `toolResultStart/End`, `toolResultTextDelta` and `toolResultFallbackText`.
    #[test]
    fn blank_tool_call_id_is_noop() {
        let s = enabled_session();
        let e = AgentStreamEventEmitter::maybe_create(&s).unwrap();
        e.tool_call_start("", "search");
        e.tool_call_end("", "search");
        e.tool_result_start("", "search");
        e.tool_result_text_delta_simple("", "search", "text");
        e.tool_result_end("", "search", "completed");
        e.tool_result_fallback_text("", "search", "fallback");
        // No panic, no registry pollution: blank ids must not enter the open/
        // streamed sets (a later real id is not affected).
        assert_eq!(e.open_tool_calls.lock().unwrap().len(), 0);
        assert_eq!(e.open_tool_results.lock().unwrap().len(), 0);
        assert_eq!(e.streamed_tool_result_ids.lock().unwrap().len(), 0);
    }
}
