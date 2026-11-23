//! Session-scoped registry of remote tool calls dispatched but not yet
//! completed.
//!
//! Mirrors Java `InFlightDelegationRegistry`. Framework-internal registry;
//! application / demo product code must use
//! [`DuplexDelegationSession`](super::super::DuplexDelegationSession) (not yet
//! ported).
//!
//! State is layered: a process-wide **live** index
//! ([`InFlightDelegationLiveStore`]) holds dispatches that are still running
//! for a host session, and a **persisted** map on the session global state
//! survives stream restarts / resume. When a session id is tracked, the live
//! index is membership-authoritative — an entry removed from the live index is
//! *not* resurrected from a sibling stream's stale persisted snapshot.
//!
//! In Java the methods accept the `Session` interface and silently no-op unless
//! the concrete instance is an `AgentSessionApi`. In Rust the parameter type
//! *is* `&AgentSessionApi`, so the downcast is expressed at compile time.

use std::collections::HashMap;

use serde_json::{Map, Value};

use crate::session::agent_session::AgentSessionApi;

use super::in_flight_completed_tool_store::InFlightCompletedToolStore;
use super::in_flight_delegation::{InFlightDelegation, InFlightDelegationBuilder};
use super::in_flight_delegation_live_store::InFlightDelegationLiveStore;
use super::superseded_host_task_store::SupersededHostTaskStore;
use crate::duplexagent::schema::in_flight_delegation_keys::InFlightDelegationKeys;

/// Process-wide registry; all access is via associated functions.
pub struct InFlightDelegationRegistry {
    _private: (),
}

impl InFlightDelegationRegistry {
    /// Record a live in-flight delegation for `session` and sync the persisted
    /// snapshot. Mirrors Java `register`; no-op when `delegation` is `None`.
    pub fn register(session: &AgentSessionApi, delegation: InFlightDelegation) {
        let session_id = session.session_id().to_string();
        InFlightDelegationLiveStore::upsert(&session_id, delegation);
        Self::sync_persisted_state(session, &session_id);
    }

    /// Fetch a delegation by call id. The live index is membership-authoritative
    /// once tracked: a live hit returns it, a live miss while tracked returns
    /// `None`; only un-tracked sessions fall back to the persisted map.
    /// Mirrors Java `get`.
    pub fn get(session: &AgentSessionApi, call_id: &str) -> Option<InFlightDelegation> {
        if call_id.trim().is_empty() {
            return None;
        }
        if let Some(session_id) = Self::resolve_session_id(session) {
            if let Some(live) = InFlightDelegationLiveStore::get(&session_id, call_id) {
                return Some(live);
            }
            // Live index is membership-authoritative across parallel streams.
            if InFlightDelegationLiveStore::is_tracked(&session_id) {
                return None;
            }
        }
        Self::load_persisted_map(session).get(call_id).cloned()
    }

    /// Snapshot all open delegations (live merged with persisted). Mirrors Java
    /// `listOpen`.
    pub fn list_open(session: &AgentSessionApi) -> Vec<InFlightDelegation> {
        Self::merged_map(session).into_values().collect()
    }

    /// Delegations whose placeholder has not yet been committed. Mirrors Java
    /// `listNeedingPlaceholder`.
    pub fn list_needing_placeholder(session: &AgentSessionApi) -> Vec<InFlightDelegation> {
        Self::merged_map(session)
            .into_values()
            .filter(|d| !d.is_placeholder_committed())
            .collect()
    }

    /// Live dispatches still running for the given remote agent tool (excludes
    /// placeholder-only entries). Mirrors Java `listLiveOpenForAgent`.
    pub fn list_live_open_for_agent(
        session: &AgentSessionApi,
        tool_name: &str,
    ) -> Vec<InFlightDelegation> {
        if tool_name.trim().is_empty() {
            return Vec::new();
        }
        Self::merged_map(session)
            .into_values()
            .filter(Self::is_live_dispatch)
            .filter(|d| d.tool_name().eq_ignore_ascii_case(tool_name))
            .collect()
    }

    /// Mark a delegation's placeholder as committed (live + persisted). Mirrors
    /// Java `markPlaceholderCommitted`.
    pub fn mark_placeholder_committed(session: &AgentSessionApi, call_id: &str) {
        if call_id.trim().is_empty() {
            return;
        }
        let session_id = session.session_id().to_string();
        InFlightDelegationLiveStore::mark_placeholder_committed(&session_id, call_id);
        if let Some(existing) = Self::merged_map(session).get(call_id).cloned() {
            InFlightDelegationLiveStore::upsert(
                &session_id,
                existing.with_placeholder_committed(true),
            );
        }
        Self::sync_persisted_state(session, &session_id);
    }

    /// Remove a delegation (live + persisted). Mirrors Java `complete`.
    pub fn complete(session: &AgentSessionApi, call_id: &str) {
        if call_id.trim().is_empty() {
            return;
        }
        let session_id = session.session_id().to_string();
        InFlightDelegationLiveStore::remove(&session_id, call_id);
        let mut persisted = Self::load_persisted_map(session);
        persisted.remove(call_id);
        let merged = InFlightDelegationLiveStore::merge_into(&session_id, &persisted);
        Self::persist(session, &merged);
    }

    /// Whether the delegation was registered at actual tool dispatch time (a
    /// real host task id, not the placeholder marker). Mirrors package-private
    /// Java `isLiveDispatch` (`InFlightDelegation.isUsableHostTaskId` - non-blank
    /// only).
    pub fn is_live_dispatch(delegation: &InFlightDelegation) -> bool {
        delegation
            .host_task_id()
            .map(|s| !s.trim().is_empty())
            .unwrap_or(false)
    }

    /// Whether the call id ever had a placeholder committed. Mirrors Java
    /// `hadPlaceholder`.
    pub fn had_placeholder(session: &AgentSessionApi, call_id: &str) -> bool {
        Self::get(session, call_id)
            .map(|d| d.is_placeholder_committed())
            .unwrap_or(false)
    }

    /// Clear the process-wide live index for a session (called when the host
    /// session completes). Mirrors Java `clearLiveSession`; also drops the
    /// sibling supersede + completed-tool live caches.
    pub fn clear_live_session(session_id: &str) {
        InFlightDelegationLiveStore::clear(session_id);
        SupersededHostTaskStore::clear_session(session_id);
        InFlightCompletedToolStore::clear_session(session_id);
        crate::duplexagent::react::late_tool_result_merge_rail::LateToolResultStore::clear_session_preserving_live(
            session_id,
        );
        crate::runner::duplex_turns::merge_window_clear_session(session_id);
        crate::duplexagent::ua::session_shared_context_buffer::clear_session(session_id);
    }

    // ---------------------------------------------------------------------
    // internals
    // ---------------------------------------------------------------------

    fn merged_map(session: &AgentSessionApi) -> HashMap<String, InFlightDelegation> {
        let session_id = Self::resolve_session_id(session);
        let persisted = Self::load_persisted_map(session);
        match session_id {
            Some(sid) => InFlightDelegationLiveStore::merge_into(sid, &persisted),
            None => persisted,
        }
    }

    fn sync_persisted_state(session: &AgentSessionApi, session_id: &str) {
        let persisted = Self::load_persisted_map(session);
        let merged = InFlightDelegationLiveStore::merge_into(session_id, &persisted);
        Self::persist(session, &merged);
    }

    /// Load the persisted delegation map. The stored value may be a JSON object
    /// (`callId -> delegation map`) or a JSON array of delegation maps — mirrors
    /// Java's `Map` / `Iterable` branches.
    fn load_persisted_map(session: &AgentSessionApi) -> HashMap<String, InFlightDelegation> {
        let mut map = HashMap::new();
        let Some(raw) = session.get_state(InFlightDelegationKeys::STATE_KEY) else {
            return map;
        };
        match &raw {
            Value::Object(obj) => {
                for value in obj.values() {
                    if let Some(delegation) = InFlightDelegation::from_map(value) {
                        map.insert(delegation.call_id().to_string(), delegation);
                    }
                }
            }
            Value::Array(items) => {
                for value in items {
                    if let Some(delegation) = InFlightDelegation::from_map(value) {
                        map.insert(delegation.call_id().to_string(), delegation);
                    }
                }
            }
            _ => {}
        }
        map
    }

    /// Persist the delegation map onto the session global state. An empty map
    /// writes `null` so a resumed stream observes the absence — mirrors Java
    /// `persist`.
    fn persist(session: &AgentSessionApi, map: &HashMap<String, InFlightDelegation>) {
        let mut update = HashMap::new();
        if map.is_empty() {
            update.insert(InFlightDelegationKeys::STATE_KEY.to_string(), Value::Null);
        } else {
            let mut serialized = Map::new();
            for delegation in map.values() {
                serialized.insert(
                    delegation.call_id().to_string(),
                    Value::Object(delegation.to_map()),
                );
            }
            update.insert(
                InFlightDelegationKeys::STATE_KEY.to_string(),
                Value::Object(serialized),
            );
        }
        session.update_state(update);
    }

    fn resolve_session_id(session: &AgentSessionApi) -> Option<&str> {
        let id = session.session_id();
        if id.is_empty() {
            None
        } else {
            Some(id)
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::session::agent_session::AgentSessionApi;
    use std::sync::atomic::{AtomicUsize, Ordering};

    fn unique(label: &str) -> String {
        static COUNTER: AtomicUsize = AtomicUsize::new(0);
        format!("{}-{}", label, COUNTER.fetch_add(1, Ordering::SeqCst))
    }

    fn fresh_session() -> AgentSessionApi {
        AgentSessionApi::with_id(Some(&unique("sid")))
    }

    fn delegation(call_id: &str, tool: &str, host: Option<&str>) -> InFlightDelegation {
        InFlightDelegation::builder()
            .call_id(call_id.to_string())
            .tool_name(tool.to_string())
            .host_task_id(host.map(|s| s.to_string()))
            .build()
            .expect("builder produces a valid delegation")
    }

    #[test]
    fn register_and_get_live_dispatch() {
        let session = fresh_session();
        InFlightDelegationRegistry::register(
            &session,
            delegation("call-1", "navi_search", Some("host-1")),
        );
        let got = InFlightDelegationRegistry::get(&session, "call-1").expect("registered");
        assert_eq!(got.call_id(), "call-1");
        assert_eq!(got.tool_name(), "navi_search");
    }

    #[test]
    fn get_blank_call_id_returns_none() {
        let session = fresh_session();
        InFlightDelegationRegistry::register(
            &session,
            delegation("call-1", "navi_search", Some("host-1")),
        );
        assert!(InFlightDelegationRegistry::get(&session, "   ").is_none());
    }

    #[test]
    fn complete_removes_delegation() {
        let session = fresh_session();
        InFlightDelegationRegistry::register(
            &session,
            delegation("call-1", "navi_search", Some("host-1")),
        );
        InFlightDelegationRegistry::complete(&session, "call-1");
        assert!(InFlightDelegationRegistry::get(&session, "call-1").is_none());
    }

    #[test]
    fn complete_blank_is_noop() {
        let session = fresh_session();
        InFlightDelegationRegistry::register(
            &session,
            delegation("call-1", "navi_search", Some("host-1")),
        );
        InFlightDelegationRegistry::complete(&session, "  ");
        assert!(InFlightDelegationRegistry::get(&session, "call-1").is_some());
    }

    #[test]
    fn mark_placeholder_committed_flagged() {
        let session = fresh_session();
        InFlightDelegationRegistry::register(
            &session,
            delegation("call-1", "navi_search", Some("host-1")),
        );
        assert!(!InFlightDelegationRegistry::had_placeholder(
            &session, "call-1"
        ));
        InFlightDelegationRegistry::mark_placeholder_committed(&session, "call-1");
        assert!(InFlightDelegationRegistry::had_placeholder(
            &session, "call-1"
        ));
    }

    #[test]
    fn list_needing_placeholder_filters_committed() {
        let session = fresh_session();
        InFlightDelegationRegistry::register(
            &session,
            delegation("call-1", "navi_search", Some("host-1")),
        );
        InFlightDelegationRegistry::register(
            &session,
            delegation("call-2", "navi_search", Some("host-2")),
        );
        InFlightDelegationRegistry::mark_placeholder_committed(&session, "call-1");
        let needing = InFlightDelegationRegistry::list_needing_placeholder(&session);
        assert_eq!(needing.len(), 1);
        assert_eq!(needing[0].call_id(), "call-2");
    }

    #[test]
    fn is_live_dispatch_requires_usable_host_task_id() {
        // Mirrors Java `isLiveDispatch` = `isUsableHostTaskId` (non-blank).
        let live = delegation("c", "t", Some("host-1"));
        assert!(InFlightDelegationRegistry::is_live_dispatch(&live));
        let blank = delegation("c", "t", Some("   "));
        assert!(!InFlightDelegationRegistry::is_live_dispatch(&blank));
        let none = delegation("c", "t", None);
        assert!(!InFlightDelegationRegistry::is_live_dispatch(&none));
    }

    #[test]
    fn list_live_open_for_agent_filters_tool_and_live_only() {
        let session = fresh_session();
        InFlightDelegationRegistry::register(
            &session,
            delegation("c1", "navi_search", Some("host-1")),
        );
        // placeholder-only entry excluded
        // placeholder-only entry excluded (no usable host task id)
        InFlightDelegationRegistry::register(&session, delegation("c2", "navi_search", None));
        InFlightDelegationRegistry::register(
            &session,
            delegation("c3", "finance_tool", Some("host-2")),
        );
        let navi = InFlightDelegationRegistry::list_live_open_for_agent(&session, "navi_search");
        assert_eq!(navi.len(), 1);
        assert_eq!(navi[0].call_id(), "c1");
    }

    #[test]
    fn list_live_open_for_agent_case_insensitive_tool() {
        let session = fresh_session();
        InFlightDelegationRegistry::register(
            &session,
            delegation("c1", "navi_search", Some("host-1")),
        );
        assert_eq!(
            InFlightDelegationRegistry::list_live_open_for_agent(&session, "NAVI_SEARCH").len(),
            1
        );
    }

    #[test]
    fn persist_empty_writes_null_then_get_is_none() {
        let session = fresh_session();
        InFlightDelegationRegistry::register(
            &session,
            delegation("c1", "navi_search", Some("host-1")),
        );
        InFlightDelegationRegistry::complete(&session, "c1");
        // Live index is tracked -> the persisted null keeps the entry gone.
        assert!(InFlightDelegationRegistry::get(&session, "c1").is_none());
    }

    #[test]
    fn list_open_snapshot() {
        let session = fresh_session();
        InFlightDelegationRegistry::register(
            &session,
            delegation("c1", "navi_search", Some("host-1")),
        );
        InFlightDelegationRegistry::register(
            &session,
            delegation("c2", "finance_tool", Some("host-2")),
        );
        assert_eq!(InFlightDelegationRegistry::list_open(&session).len(), 2);
    }

    #[test]
    fn clear_live_session_drops_live_index() {
        let session = fresh_session();
        let sid = session.session_id().to_string();
        InFlightDelegationRegistry::register(
            &session,
            delegation("c1", "navi_search", Some("host-1")),
        );
        assert!(InFlightDelegationLiveStore::is_tracked(&sid));
        InFlightDelegationRegistry::clear_live_session(&sid);
        // The live index is dropped: the session is no longer tracked, so
        // lookups fall back to the persisted snapshot rather than the live
        // cache. This mirrors Java `clearLiveSession`, which only clears the
        // process-wide live stores (not the session-persisted state).
        assert!(!InFlightDelegationLiveStore::is_tracked(&sid));
    }
}
