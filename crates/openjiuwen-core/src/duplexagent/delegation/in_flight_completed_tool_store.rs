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

use crate::foundation::llm::message::BaseMessage;

/// Process-wide store; all access is via associated functions.
pub struct InFlightCompletedToolStore {
    _private: (),
}

fn tools_by_session() -> &'static Mutex<HashMap<String, HashMap<String, BaseMessage>>> {
    static STORE: OnceLock<Mutex<HashMap<String, HashMap<String, BaseMessage>>>> = OnceLock::new();
    STORE.get_or_init(|| Mutex::new(HashMap::new()))
}

fn partial_a_by_session() -> &'static Mutex<HashMap<String, HashMap<String, String>>> {
    static STORE: OnceLock<Mutex<HashMap<String, HashMap<String, String>>>> = OnceLock::new();
    STORE.get_or_init(|| Mutex::new(HashMap::new()))
}

impl InFlightCompletedToolStore {
    /// Store a completed tool message keyed by its `tool_call_id` - mirrors
    /// Java `putTool`. No-op when the id is blank.
    pub fn put_tool(session_id: &str, tool_message: BaseMessage) {
        let call_id = match tool_message.tool_call_id.as_deref() {
            Some(id) if !id.trim().is_empty() => id.to_string(),
            _ => return,
        };
        let mut by_session = tools_by_session()
            .lock()
            .expect("tools store mutex poisoned");
        by_session
            .entry(session_id.to_string())
            .or_default()
            .insert(call_id, tool_message);
    }

    /// Store a batch of completed tool messages - mirrors Java `putTools`.
    pub fn put_tools(session_id: &str, tool_messages: Vec<BaseMessage>) {
        for msg in tool_messages {
            Self::put_tool(session_id, msg);
        }
    }

    /// Fetch a completed tool message by call id - mirrors Java `getTool`.
    pub fn get_tool(session_id: &str, call_id: &str) -> Option<BaseMessage> {
        if call_id.trim().is_empty() {
            return None;
        }
        let by_session = tools_by_session()
            .lock()
            .expect("tools store mutex poisoned");
        by_session.get(session_id)?.get(call_id).cloned()
    }

    /// Remove a completed tool message - mirrors Java `removeTool`.
    pub fn remove_tool(session_id: &str, call_id: &str) {
        if call_id.trim().is_empty() {
            return;
        }
        let mut by_session = tools_by_session()
            .lock()
            .expect("tools store mutex poisoned");
        if let Some(map) = by_session.get_mut(session_id) {
            map.remove(call_id);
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
        let mut tools = tools_by_session()
            .lock()
            .expect("tools store mutex poisoned");
        tools.remove(session_id);
        let mut partial = partial_a_by_session()
            .lock()
            .expect("partial-a store mutex poisoned");
        partial.remove(session_id);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::foundation::llm::message::BaseMessage;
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
