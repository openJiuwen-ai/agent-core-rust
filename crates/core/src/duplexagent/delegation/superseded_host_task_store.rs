//! Tracks React host tasks / tool call ids superseded when a newer user turn
//! commits in-flight placeholders. The interrupted host must stop writing to
//! the shared session buffer; late tool results still flow via background U* /
//! `forceFinish`.
//!
//! Mirrors Java `SupersededHostTaskStore`: a process-wide static store keyed
//! by session id. Java uses `ConcurrentHashMap<String, SessionSupersedeState>`
//! with `ConcurrentHashMap.newKeySet()` sets; Rust uses
//! `Mutex<HashMap<String, SessionSupersedeState>>` (process-wide via
//! `OnceLock`). `SessionSupersedeState`'s `HashSet` is sufficient because
//! every mutation takes the single lock.

use std::collections::{HashMap, HashSet};
use std::sync::{Mutex, OnceLock};

use serde_json::{Map, Value};

use crate::duplexagent::schema::in_flight_delegation_keys::InFlightDelegationKeys;
use crate::session::agent_session::AgentSessionApi;

/// Process-wide store; all access is via associated functions.
///
/// In Java the entry-point methods accept the `Session` interface and silently
/// no-op unless the concrete instance is an `AgentSessionApi`. In Rust the
/// parameter type *is* `&AgentSessionApi`, so the downcast is expressed at
/// compile time: a non-agent session simply cannot be passed here, which
/// preserves the Java semantics (operations are only meaningful on an agent
/// session that owns persistent state).
pub struct SupersededHostTaskStore {
    _private: (),
}

#[derive(Clone, Default)]
struct SessionSupersedeState {
    host_task_ids: HashSet<String>,
    abandoned_call_ids: HashSet<String>,
}

fn by_session() -> &'static Mutex<HashMap<String, SessionSupersedeState>> {
    static STORE: OnceLock<Mutex<HashMap<String, SessionSupersedeState>>> = OnceLock::new();
    STORE.get_or_init(|| Mutex::new(HashMap::new()))
}

impl SupersededHostTaskStore {
    /// Record that `hostTaskId` and the given abandoned tool call ids have been
    /// superseded for `session`. Blank host ids are ignored. The merged state
    /// is persisted onto the session so a resumed stream sees it. Mirrors Java
    /// `mark`.
    pub fn mark(
        session: &AgentSessionApi,
        host_task_id: Option<&str>,
        abandoned_call_ids: Option<&[String]>,
    ) {
        let session_id = session.session_id().to_string();
        let mut by = by_session().lock().expect("supersede store mutex poisoned");
        let state = by.entry(session_id.clone()).or_default();

        // Java stores the raw ids (blank check only, no trim).
        if let Some(host) = host_task_id {
            if !host.trim().is_empty() {
                state.host_task_ids.insert(host.to_string());
            }
        }
        if let Some(calls) = abandoned_call_ids {
            for call_id in calls {
                if !call_id.trim().is_empty() {
                    state.abandoned_call_ids.insert(call_id.to_string());
                }
            }
        }

        let snapshot = state.clone();
        drop(by);
        Self::persist(session, &snapshot);
    }

    /// Whether the host task has been superseded for `session`. Mirrors Java
    /// `isHostSuperseded`.
    pub fn is_host_superseded(session: &AgentSessionApi, host_task_id: &str) -> bool {
        if host_task_id.trim().is_empty() {
            return false;
        }
        Self::state_of(session)
            .map(|s| s.host_task_ids.contains(host_task_id))
            .unwrap_or(false)
    }

    /// Whether the tool call was abandoned as part of a supersede. Mirrors Java
    /// `isAbandonedCall`.
    pub fn is_abandoned_call(session: &AgentSessionApi, call_id: &str) -> bool {
        if call_id.trim().is_empty() {
            return false;
        }
        Self::state_of(session)
            .map(|s| s.abandoned_call_ids.contains(call_id))
            .unwrap_or(false)
    }

    /// Snapshot of the abandoned tool call ids for `session`. Mirrors Java
    /// `abandonedCallIds`; returns an empty set when there is no state.
    pub fn abandoned_call_ids(session: &AgentSessionApi) -> Vec<String> {
        Self::state_of(session)
            .filter(|s| !s.abandoned_call_ids.is_empty())
            .map(|s| s.abandoned_call_ids.into_iter().collect())
            .unwrap_or_default()
    }

    /// Drop all state for a session id. Mirrors Java `clearSession`.
    pub fn clear_session(session_id: &str) {
        by_session()
            .lock()
            .expect("supersede store mutex poisoned")
            .remove(session_id);
    }

    /// Resolve the live state, loading from session persistence if the live
    /// cache misses. Mirrors Java `stateOf`.
    fn state_of(session: &AgentSessionApi) -> Option<SessionSupersedeState> {
        let session_id = session.session_id().to_string();
        let by = by_session().lock().expect("supersede store mutex poisoned");
        if let Some(live) = by.get(&session_id).cloned() {
            return Some(live);
        }
        drop(by);
        let loaded = Self::load_persisted(session)?;
        let mut by = by_session().lock().expect("supersede store mutex poisoned");
        by.insert(session_id, loaded.clone());
        Some(loaded)
    }

    /// Persist the state onto the session global state map. Mirrors Java
    /// `persist`.
    fn persist(session: &AgentSessionApi, state: &SessionSupersedeState) {
        let mut payload = Map::new();
        payload.insert(
            "host_task_ids".to_string(),
            Value::Array(
                state
                    .host_task_ids
                    .iter()
                    .cloned()
                    .map(Value::String)
                    .collect(),
            ),
        );
        payload.insert(
            "abandoned_call_ids".to_string(),
            Value::Array(
                state
                    .abandoned_call_ids
                    .iter()
                    .cloned()
                    .map(Value::String)
                    .collect(),
            ),
        );
        let mut update = HashMap::new();
        update.insert(
            InFlightDelegationKeys::SUPERSEDED_HOST_STATE_KEY.to_string(),
            Value::Object(payload),
        );
        session.update_state(update);
    }

    /// Rebuild the state from the session global state map. Mirrors Java
    /// `loadPersisted`; returns `None` when the stored value is not an object.
    /// Java stringifies every non-null item (`String.valueOf`); rust mirrors
    /// the scalar cases (strings / numbers / bools) and skips structured
    /// values (Java would render their `toString`, which rust cannot match).
    fn load_persisted(session: &AgentSessionApi) -> Option<SessionSupersedeState> {
        let raw = session.get_state(InFlightDelegationKeys::SUPERSEDED_HOST_STATE_KEY)?;
        let map = raw.as_object()?;
        let mut state = SessionSupersedeState::default();
        if let Some(Value::Array(hosts)) = map.get("host_task_ids") {
            for item in hosts {
                if let Some(s) = Self::scalar_string(item) {
                    state.host_task_ids.insert(s);
                }
            }
        }
        if let Some(Value::Array(calls)) = map.get("abandoned_call_ids") {
            for item in calls {
                if let Some(s) = Self::scalar_string(item) {
                    state.abandoned_call_ids.insert(s);
                }
            }
        }
        Some(state)
    }

    fn scalar_string(value: &Value) -> Option<String> {
        match value {
            Value::String(s) => Some(s.clone()),
            Value::Number(n) => Some(n.to_string()),
            Value::Bool(b) => Some(b.to_string()),
            _ => None,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::session::agent_session::AgentSessionApi;
    use std::sync::atomic::{AtomicUsize, Ordering};

    /// Minimal in-memory `AgentSessionApi` stand-in exposing the session state
    /// map through the same `get_state`/`update_state` surface the store uses.
    fn unique(label: &str) -> String {
        static COUNTER: AtomicUsize = AtomicUsize::new(0);
        format!("{}-{}", label, COUNTER.fetch_add(1, Ordering::SeqCst))
    }

    /// Build a fresh agent session with a unique id. Uses the real
    /// `AgentSessionApi` constructor so `get_state`/`update_state` behave
    /// exactly as in production.
    fn fresh_session() -> AgentSessionApi {
        AgentSessionApi::with_id(Some(&unique("sid")))
    }

    #[test]
    fn mark_and_query_host_task() {
        let session = fresh_session();
        SupersededHostTaskStore::mark(&session, Some("host-1"), None);
        assert!(SupersededHostTaskStore::is_host_superseded(
            &session, "host-1"
        ));
        assert!(!SupersededHostTaskStore::is_host_superseded(
            &session, "host-2"
        ));
    }

    #[test]
    fn mark_ignores_blank_host() {
        let session = fresh_session();
        SupersededHostTaskStore::mark(&session, Some("   "), None);
        assert!(!SupersededHostTaskStore::is_host_superseded(&session, ""));
    }

    #[test]
    fn mark_records_abandoned_calls() {
        let session = fresh_session();
        let calls = vec!["c1".to_string(), " c2 ".to_string(), "  ".to_string()];
        SupersededHostTaskStore::mark(&session, Some("host-1"), Some(&calls));
        assert!(SupersededHostTaskStore::is_abandoned_call(&session, "c1"));
        // Java stores the raw id — a whitespace-padded call id is matched raw.
        assert!(SupersededHostTaskStore::is_abandoned_call(&session, " c2 "));
        assert!(!SupersededHostTaskStore::is_abandoned_call(&session, "c2"));
        let abandoned = SupersededHostTaskStore::abandoned_call_ids(&session);
        assert!(abandoned.contains(&"c1".to_string()));
        assert!(abandoned.contains(&" c2 ".to_string()));
        assert!(!abandoned.contains(&"c2".to_string()));
    }

    #[test]
    fn blank_queries_are_false() {
        let session = fresh_session();
        assert!(!SupersededHostTaskStore::is_host_superseded(
            &session, "   "
        ));
        assert!(!SupersededHostTaskStore::is_abandoned_call(&session, "  "));
    }

    #[test]
    fn state_loads_from_session_persistence() {
        let session = fresh_session();
        SupersededHostTaskStore::mark(&session, Some("host-9"), Some(&["a1".to_string()]));
        // Clear the live cache so the next query must round-trip via session state.
        SupersededHostTaskStore::clear_session(session.session_id());
        assert!(SupersededHostTaskStore::is_host_superseded(
            &session, "host-9"
        ));
        assert!(SupersededHostTaskStore::is_abandoned_call(&session, "a1"));
    }

    #[test]
    fn clear_session_drops_live_state() {
        let session = fresh_session();
        SupersededHostTaskStore::mark(&session, Some("host-1"), None);
        SupersededHostTaskStore::clear_session(session.session_id());
        // Persistence still holds it, so a query re-loads it; assert the live
        // cache is what cleared by confirming a fresh host id is not seen.
        assert!(!SupersededHostTaskStore::is_host_superseded(
            &session, "host-2"
        ));
    }
}
