//! Holds tool results that finished under UA-atomic staging (not yet in the
//! shared model context) so barge-in can close history with the *real* tool
//! message instead of a synthetic in-flight placeholder. Also accumulates
//! partial assistant stream text per host React task for the same window.
//!
//! Mirrors Java `InFlightCompletedToolStore`: a process-wide static store
//! keyed by session id. Java uses `ConcurrentHashMap` of `ConcurrentHashMap`;
//! Rust uses `Mutex<HashMap>` (process-wide via `OnceLock`).

use std::collections::HashMap;
use std::sync::{Mutex, OnceLock};

use crate::models::message::BaseMessage;

/// Outcome of parking a completed tool result.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ParkOutcome {
    /// Stored; a later placeholder scan / dispatch can consume it.
    Stored,
    /// The call was already closed with a synthetic placeholder; this is the
    /// first real result for that call and should become a background U*.
    Late,
    /// A late result for this call was already delivered; drop the duplicate.
    DuplicateLate,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum ClosedState {
    /// A placeholder scan claimed the call and wrote synthetic T/A.
    Synthetic,
    /// The real late result was already handed to the background path.
    LateDelivered,
}

#[derive(Default)]
struct SessionTools {
    tools: HashMap<String, BaseMessage>,
    /// Calls whose in-flight T/A pair was already closed synthetically. A
    /// later real result must not be replayed into the foreground context.
    closed: HashMap<String, ClosedState>,
}

/// Process-wide store; all access is via associated functions.
pub struct InFlightCompletedToolStore {
    _private: (),
}

fn sessions() -> &'static Mutex<HashMap<String, SessionTools>> {
    static STORE: OnceLock<Mutex<HashMap<String, SessionTools>>> = OnceLock::new();
    STORE.get_or_init(|| Mutex::new(HashMap::new()))
}

fn partial_a_by_session() -> &'static Mutex<HashMap<String, HashMap<String, String>>> {
    static STORE: OnceLock<Mutex<HashMap<String, HashMap<String, String>>>> = OnceLock::new();
    STORE.get_or_init(|| Mutex::new(HashMap::new()))
}

impl InFlightCompletedToolStore {
    /// Store a completed tool message keyed by its `tool_call_id` - mirrors
    /// Java `putTool`. No-op when the id is blank.
    ///
    /// If a placeholder scan already claimed the call (synthetic T/A written),
    /// the message is *not* stored; [`ParkOutcome::Late`] tells the caller to
    /// deliver it as a background completion instead.
    pub fn put_tool(session_id: &str, tool_message: BaseMessage) -> ParkOutcome {
        let call_id = match tool_message.tool_call_id.as_deref() {
            Some(id) if !id.trim().is_empty() => id.to_string(),
            _ => return ParkOutcome::Stored,
        };
        let mut sessions = sessions().lock().expect("tools store mutex poisoned");
        let entry = sessions.entry(session_id.to_string()).or_default();
        match entry.closed.get(&call_id).copied() {
            Some(ClosedState::Synthetic) => {
                entry.closed.insert(call_id, ClosedState::LateDelivered);
                ParkOutcome::Late
            }
            Some(ClosedState::LateDelivered) => ParkOutcome::DuplicateLate,
            None => {
                entry.tools.insert(call_id, tool_message);
                ParkOutcome::Stored
            }
        }
    }

    /// Store a batch of completed tool messages - mirrors Java `putTools`.
    pub fn put_tools(session_id: &str, tool_messages: Vec<BaseMessage>) {
        for msg in tool_messages {
            Self::put_tool(session_id, msg);
        }
    }

    /// Atomically mark a call as closed by a synthetic placeholder unless a
    /// real result is already parked.
    ///
    /// Returns `true` when the caller won the claim and should write the
    /// synthetic T/A. Returns `false` when a real result is present (close with
    /// the real T instead) or the call is already closed.
    pub fn claim_synthetic_close(session_id: &str, call_id: &str) -> bool {
        if call_id.trim().is_empty() {
            return false;
        }
        let mut sessions = sessions().lock().expect("tools store mutex poisoned");
        let entry = sessions.entry(session_id.to_string()).or_default();
        if entry.closed.contains_key(call_id) || entry.tools.contains_key(call_id) {
            return false;
        }
        entry
            .closed
            .insert(call_id.to_string(), ClosedState::Synthetic);
        true
    }

    /// Fetch a completed tool message by call id - mirrors Java `getTool`.
    pub fn get_tool(session_id: &str, call_id: &str) -> Option<BaseMessage> {
        if call_id.trim().is_empty() {
            return None;
        }
        let sessions = sessions().lock().expect("tools store mutex poisoned");
        sessions.get(session_id)?.tools.get(call_id).cloned()
    }

    /// Remove and return a completed tool message atomically.
    pub fn take_tool(session_id: &str, call_id: &str) -> Option<BaseMessage> {
        if call_id.trim().is_empty() {
            return None;
        }
        let mut sessions = sessions().lock().expect("tools store mutex poisoned");
        sessions.get_mut(session_id)?.tools.remove(call_id)
    }

    /// Remove a completed tool message - mirrors Java `removeTool`.
    pub fn remove_tool(session_id: &str, call_id: &str) {
        if call_id.trim().is_empty() {
            return;
        }
        let mut sessions = sessions().lock().expect("tools store mutex poisoned");
        if let Some(entry) = sessions.get_mut(session_id) {
            entry.tools.remove(call_id);
        }
    }

    /// Accumulate partial assistant stream text for a host task - mirrors
    /// Java `appendPartialAssistant`.
    pub fn append_partial_assistant(session_id: &str, host_task_id: &str, delta: &str) {
        if host_task_id.trim().is_empty() || delta.is_empty() {
            return;
        }
        let mut by_session = partial_a_by_session()
            .lock()
            .expect("partial-a store mutex poisoned");
        by_session
            .entry(session_id.to_string())
            .or_default()
            .entry(host_task_id.to_string())
            .or_default()
            .push_str(delta);
    }

    /// Read the accumulated partial assistant text - mirrors Java
    /// `getPartialAssistant`.
    pub fn get_partial_assistant(session_id: &str, host_task_id: &str) -> String {
        if host_task_id.trim().is_empty() {
            return String::new();
        }
        let by_session = partial_a_by_session()
            .lock()
            .expect("partial-a store mutex poisoned");
        by_session
            .get(session_id)
            .and_then(|m| m.get(host_task_id))
            .cloned()
            .unwrap_or_default()
    }

    /// Clear partial assistant text for a host task - mirrors Java `clearHost`.
    pub fn clear_host(session_id: &str, host_task_id: &str) {
        if host_task_id.trim().is_empty() {
            return;
        }
        let mut by_session = partial_a_by_session()
            .lock()
            .expect("partial-a store mutex poisoned");
        if let Some(map) = by_session.get_mut(session_id) {
            map.remove(host_task_id);
        }
    }

    /// Drop all state for a session - mirrors Java `clearSession`.
    pub fn clear_session(session_id: &str) {
        let mut sessions = sessions().lock().expect("tools store mutex poisoned");
        sessions.remove(session_id);
        let mut partial = partial_a_by_session()
            .lock()
            .expect("partial-a store mutex poisoned");
        partial.remove(session_id);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::models::message::BaseMessage;
    use serde_json::Value;

    fn tool_msg(call_id: &str, content: &str) -> BaseMessage {
        BaseMessage {
            role: "tool".to_string(),
            content: Value::String(content.to_string()),
            name: None,
            tool_call_id: Some(call_id.to_string()),
            tool_calls: None,
            reasoning_content: None,
            metadata: None,
        }
    }

    fn unique(label: &str) -> String {
        // process-wide static -> tests must use unique session ids to avoid
        // cross-test interference.
        static COUNTER: Mutex<u64> = Mutex::new(0);
        let mut n = COUNTER.lock().unwrap();
        *n += 1;
        format!("{}-{}", label, n)
    }

    #[test]
    fn put_get_remove_tool() {
        let sid = unique("sid");
        let m = tool_msg("call-1", "result");
        InFlightCompletedToolStore::put_tool(&sid, m);
        assert!(InFlightCompletedToolStore::get_tool(&sid, "call-1").is_some());
        assert!(InFlightCompletedToolStore::get_tool(&sid, "missing").is_none());
        InFlightCompletedToolStore::remove_tool(&sid, "call-1");
        assert!(InFlightCompletedToolStore::get_tool(&sid, "call-1").is_none());
    }

    #[test]
    fn put_tool_ignores_blank_call_id() {
        let sid = unique("sid");
        let m = tool_msg("  ", "x");
        InFlightCompletedToolStore::put_tool(&sid, m);
        assert!(InFlightCompletedToolStore::get_tool(&sid, "  ").is_none());
    }

    #[test]
    fn partial_assistant_accumulate_and_clear() {
        let sid = unique("sid");
        InFlightCompletedToolStore::append_partial_assistant(&sid, "task-1", "Hello");
        InFlightCompletedToolStore::append_partial_assistant(&sid, "task-1", " world");
        assert_eq!(
            InFlightCompletedToolStore::get_partial_assistant(&sid, "task-1"),
            "Hello world"
        );
        InFlightCompletedToolStore::clear_host(&sid, "task-1");
        assert_eq!(
            InFlightCompletedToolStore::get_partial_assistant(&sid, "task-1"),
            ""
        );
    }

    #[test]
    fn result_after_synthetic_close_is_late_once() {
        let sid = unique("sid");
        assert!(InFlightCompletedToolStore::claim_synthetic_close(
            &sid, "c1"
        ));
        assert_eq!(
            InFlightCompletedToolStore::put_tool(&sid, tool_msg("c1", "late")),
            ParkOutcome::Late
        );
        // The late result is not replayed into the foreground store.
        assert!(InFlightCompletedToolStore::get_tool(&sid, "c1").is_none());
        assert_eq!(
            InFlightCompletedToolStore::put_tool(&sid, tool_msg("c1", "late again")),
            ParkOutcome::DuplicateLate
        );
    }

    #[test]
    fn parked_real_result_blocks_the_synthetic_claim() {
        let sid = unique("sid");
        assert_eq!(
            InFlightCompletedToolStore::put_tool(&sid, tool_msg("c1", "real")),
            ParkOutcome::Stored
        );
        assert!(!InFlightCompletedToolStore::claim_synthetic_close(
            &sid, "c1"
        ));
        assert!(InFlightCompletedToolStore::take_tool(&sid, "c1").is_some());
        assert!(InFlightCompletedToolStore::get_tool(&sid, "c1").is_none());
    }

    #[test]
    fn clear_session_wipes_both() {
        let sid = unique("sid");
        InFlightCompletedToolStore::put_tool(&sid, tool_msg("c1", "r"));
        InFlightCompletedToolStore::append_partial_assistant(&sid, "t1", "x");
        InFlightCompletedToolStore::clear_session(&sid);
        assert!(InFlightCompletedToolStore::get_tool(&sid, "c1").is_none());
        assert_eq!(
            InFlightCompletedToolStore::get_partial_assistant(&sid, "t1"),
            ""
        );
    }
}
