//! Persists [`PendingRemoteDelegation`] on the host agent session global state.
//!
//! Mirrors Java `PendingRemoteDelegationStore`. Framework-internal store;
//! application / demo code must use
//! [`DuplexDelegationSession`](super::super::DuplexDelegationSession) (not yet
//! ported). All methods are static-ish associated functions taking
//! `&AgentSessionApi`.
//!
//! In Java the methods accept the `Session` interface and silently no-op
//! unless the concrete instance is an `AgentSessionApi`. In Rust the parameter
//! type *is* `&AgentSessionApi`, so the downcast is expressed at compile time.

use std::collections::HashMap;

use serde_json::Value;

use crate::session::agent_session::AgentSessionApi;

use super::pending_remote_delegation::PendingRemoteDelegation;
use crate::duplexagent::schema::pending_remote_delegation_keys::PendingRemoteDelegationKeys;

/// Process-wide store; all access is via associated functions.
pub struct PendingRemoteDelegationStore {
    _private: (),
}

impl PendingRemoteDelegationStore {
    /// Load the persisted pending delegation for `session`. Mirrors Java `get`;
    /// returns `None` when nothing is stored.
    pub fn get(session: &AgentSessionApi) -> Option<PendingRemoteDelegation> {
        let raw = session.get_state(PendingRemoteDelegationKeys::STATE_KEY)?;
        PendingRemoteDelegation::from_map(&raw)
    }

    /// Persist a pending delegation onto `session`. Mirrors Java `save`; no-op
    /// when `delegation` is `None`.
    pub fn save(session: &AgentSessionApi, delegation: &PendingRemoteDelegation) {
        let mut update = HashMap::new();
        update.insert(
            PendingRemoteDelegationKeys::STATE_KEY.to_string(),
            Value::Object(delegation.to_map()),
        );
        session.update_state(update);
    }

    /// Clear the persisted pending delegation for `session`. Mirrors Java
    /// `clear`; writes `null` under the state key so a resumed stream observes
    /// the absence.
    pub fn clear(session: &AgentSessionApi) {
        let mut update = HashMap::new();
        update.insert(
            PendingRemoteDelegationKeys::STATE_KEY.to_string(),
            Value::Null,
        );
        session.update_state(update);
    }

    /// Whether a pending delegation is staged for `agentId` on `session`.
    /// Mirrors Java `hasPendingForAgent`; case-insensitive agent id match.
    pub fn has_pending_for_agent(session: &AgentSessionApi, agent_id: &str) -> bool {
        match Self::get(session) {
            Some(pending) => {
                !agent_id.is_empty() && pending.remote_agent_id().eq_ignore_ascii_case(agent_id)
            }
            None => false,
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

    fn delegation(agent: &str, prompt: Option<&str>) -> PendingRemoteDelegation {
        PendingRemoteDelegation::builder()
            .remote_agent_id(agent.to_string())
            .pending_prompt(prompt.map(|s| s.to_string()))
            .build()
            .expect("builder produces a valid delegation")
    }

    #[test]
    fn save_get_round_trip() {
        let session = fresh_session();
        assert!(PendingRemoteDelegationStore::get(&session).is_none());
        let d = delegation("navi", Some("去哪"));
        PendingRemoteDelegationStore::save(&session, &d);
        let loaded = PendingRemoteDelegationStore::get(&session).expect("persisted");
        assert_eq!(loaded.remote_agent_id(), "navi");
        assert_eq!(loaded.pending_prompt(), Some("去哪"));
    }

    #[test]
    fn clear_removes_state() {
        let session = fresh_session();
        PendingRemoteDelegationStore::save(&session, &delegation("navi", Some("x")));
        PendingRemoteDelegationStore::clear(&session);
        assert!(PendingRemoteDelegationStore::get(&session).is_none());
    }

    #[test]
    fn has_pending_for_agent_case_insensitive() {
        let session = fresh_session();
        PendingRemoteDelegationStore::save(&session, &delegation("Navi", Some("x")));
        assert!(PendingRemoteDelegationStore::has_pending_for_agent(
            &session, "navi"
        ));
        assert!(PendingRemoteDelegationStore::has_pending_for_agent(
            &session, "NAVI"
        ));
        assert!(!PendingRemoteDelegationStore::has_pending_for_agent(
            &session, "finance"
        ));
    }

    #[test]
    fn has_pending_empty_agent_false() {
        let session = fresh_session();
        PendingRemoteDelegationStore::save(&session, &delegation("navi", Some("x")));
        assert!(!PendingRemoteDelegationStore::has_pending_for_agent(
            &session, ""
        ));
    }
}
