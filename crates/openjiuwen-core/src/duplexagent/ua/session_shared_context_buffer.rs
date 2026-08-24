//! Process-wide shared context message buffer for parallel-session barge.
//!
//! Mirrors Java `UaCommitHelper.maybePersistCheckpoint` writing into
//! `session.state("context")` so a concurrent `createContext` /
//! `commitPlaceholders` path can see UA/TA commits that still live only on
//! another React loop's cloned [`ModelContext`].
//!
//! Rust's [`ContextEngine::create_context`] returns a clone; mid-loop UA commits
//! therefore do not become visible to peers until the loop's finally
//! `update_context`. This store is the Java-parity flush surface gated by
//! [`super::ua_commit_helper::is_checkpoint_persist_enabled`].

use std::collections::HashMap;
use std::sync::{LazyLock, RwLock};

use crate::foundation::llm::BaseMessage;

static STORE: LazyLock<RwLock<HashMap<String, HashMap<String, Vec<BaseMessage>>>>> =
    LazyLock::new(|| RwLock::new(HashMap::new()));

fn session_key(session_id: &str) -> String {
    session_id.to_string()
}

/// Persist the current message buffer for `(session_id, context_id)`.
/// No-op when `session_id` or `context_id` is blank.
pub fn persist_messages(session_id: &str, context_id: &str, messages: Vec<BaseMessage>) {
    if session_id.trim().is_empty() || context_id.trim().is_empty() {
        return;
    }
    let mut store = STORE
        .write()
        .expect("session shared context store poisoned");
    store
        .entry(session_key(session_id))
        .or_default()
        .insert(context_id.to_string(), messages);
}

/// Load the latest persisted messages for `(session_id, context_id)`.
pub fn load_messages(session_id: &str, context_id: &str) -> Option<Vec<BaseMessage>> {
    if session_id.trim().is_empty() || context_id.trim().is_empty() {
        return None;
    }
    let store = STORE.read().expect("session shared context store poisoned");
    store
        .get(&session_key(session_id))
        .and_then(|by_ctx| by_ctx.get(context_id))
        .filter(|msgs| !msgs.is_empty())
        .cloned()
}

/// Load any non-empty persisted buffer for `session_id`, preferring
/// `"default_context_id"` then the longest sibling. Used when barge
/// placeholder's engine clone has a mismatched / blank context id.
pub fn load_any_messages(session_id: &str) -> Option<Vec<BaseMessage>> {
    if session_id.trim().is_empty() {
        return None;
    }
    let store = STORE.read().expect("session shared context store poisoned");
    let by_ctx = store.get(&session_key(session_id))?;
    if let Some(msgs) = by_ctx
        .get("default_context_id")
        .filter(|msgs| !msgs.is_empty())
    {
        return Some(msgs.clone());
    }
    by_ctx
        .values()
        .filter(|msgs| !msgs.is_empty())
        .max_by_key(|msgs| msgs.len())
        .cloned()
}

/// Drop all persisted contexts for a session (session teardown).
pub fn clear_session(session_id: &str) {
    if session_id.trim().is_empty() {
        return;
    }
    let mut store = STORE
        .write()
        .expect("session shared context store poisoned");
    store.remove(&session_key(session_id));
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn msg(role: &str, content: &str) -> BaseMessage {
        BaseMessage {
            role: role.to_string(),
            content: json!(content),
            name: None,
            tool_call_id: None,
            tool_calls: None,
            reasoning_content: None,
            metadata: None,
        }
    }

    #[test]
    fn persist_then_load_round_trip() {
        clear_session("sess-shared-ctx");
        persist_messages(
            "sess-shared-ctx",
            "default_context_id",
            vec![msg("user", "导航去陆家嘴"), msg("assistant", "")],
        );
        let loaded = load_messages("sess-shared-ctx", "default_context_id").expect("loaded");
        assert_eq!(loaded.len(), 2);
        assert_eq!(loaded[0].content_str(), "导航去陆家嘴");
        clear_session("sess-shared-ctx");
        assert!(load_messages("sess-shared-ctx", "default_context_id").is_none());
    }

    #[test]
    fn blank_ids_are_ignored() {
        persist_messages("", "default_context_id", vec![msg("user", "x")]);
        persist_messages("sess", "", vec![msg("user", "x")]);
        assert!(load_messages("", "default_context_id").is_none());
        assert!(load_messages("sess", "").is_none());
    }
}
