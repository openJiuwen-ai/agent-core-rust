//! Process-wide in-flight delegation index keyed by host session id. Mirrors
//! Java `InFlightDelegationLiveStore`.
//!
//! Parallel session streams each hold their own session instance; checkpoint
//! deferral keeps per-stream state isolated until post-run. This store makes
//! registry updates visible across concurrent streams for the same session id.
//! Once a session id is tracked here, membership is live-authoritative:
//! entries removed via [`remove`](Self::remove) must not be resurrected from a
//! sibling stream's stale persisted map.
//!
//! Java uses `ConcurrentHashMap` of `ConcurrentHashMap`; Rust flattens the
//! two-level structure to a single `Mutex<HashMap>` (process-wide via
//! `OnceLock`). Correctness is preserved because every mutation takes the
//! single lock; the fine-grained per-session locks in Java were only an
//! optimization.

use std::collections::HashMap;
use std::sync::{Mutex, OnceLock};

use super::in_flight_delegation::{InFlightDelegation, InFlightDelegationBuilder};

/// Process-wide store; all access is via associated functions.
pub struct InFlightDelegationLiveStore {
    _private: (),
}

fn by_session() -> &'static Mutex<HashMap<String, HashMap<String, InFlightDelegation>>> {
    static S: OnceLock<Mutex<HashMap<String, HashMap<String, InFlightDelegation>>>> =
        OnceLock::new();
    S.get_or_init(|| Mutex::new(HashMap::new()))
}

fn tracked_sessions() -> &'static Mutex<HashMap<String, ()>> {
    static S: OnceLock<Mutex<HashMap<String, ()>>> = OnceLock::new();
    S.get_or_init(|| Mutex::new(HashMap::new()))
}

impl InFlightDelegationLiveStore {
    /// Fetch a live delegation - mirrors Java `get`.
    pub fn get(session_id: &str, call_id: &str) -> Option<InFlightDelegation> {
        if call_id.trim().is_empty() {
            return None;
        }
        let by = by_session().lock().expect("live store mutex poisoned");
        by.get(session_id)?.get(call_id).cloned()
    }

    /// Snapshot all live delegations for a session - mirrors Java `snapshot`.
    pub fn snapshot(session_id: &str) -> HashMap<String, InFlightDelegation> {
        let by = by_session().lock().expect("live store mutex poisoned");
        match by.get(session_id) {
            Some(m) if !m.is_empty() => m.clone(),
            _ => HashMap::new(),
        }
    }

    /// Merge live entries for a session into a persisted map - mirrors Java
    /// `mergeInto`. When the session is tracked, the live index is
    /// membership-authoritative: an empty live map yields an empty result,
    /// not the persisted map (that bug kept barge blockers "live" forever).
    pub fn merge_into(
        session_id: &str,
        persisted: &HashMap<String, InFlightDelegation>,
    ) -> HashMap<String, InFlightDelegation> {
        {
            let tracked = tracked_sessions().lock().expect("tracked mutex poisoned");
            if !tracked.contains_key(session_id) {
                return persisted.clone();
            }
        }
        let by = by_session().lock().expect("live store mutex poisoned");
        let live = match by.get(session_id) {
            Some(m) if !m.is_empty() => m,
            _ => return HashMap::new(),
        };
        let mut merged = HashMap::new();
        for (call_id, live_deleg) in live {
            let from_persisted = persisted.get(call_id);
            merged.insert(
                call_id.clone(),
                merge_delegations(from_persisted, live_deleg),
            );
        }
        merged
    }

    /// Insert or merge a delegation - mirrors Java `upsert`. Marks the session
    /// as tracked (live-authoritative).
    pub fn upsert(session_id: &str, delegation: InFlightDelegation) {
        let call_id = delegation.call_id();
        if call_id.is_empty() {
            return;
        }
        tracked_sessions()
            .lock()
            .expect("tracked mutex poisoned")
            .insert(session_id.to_string(), ());
        let call_id = call_id.to_string();
        let mut by = by_session().lock().expect("live store mutex poisoned");
        let map = by.entry(session_id.to_string()).or_default();
        match map.get(&call_id) {
            Some(existing) => {
                let merged = merge_delegations(Some(existing), &delegation);
                map.insert(call_id, merged);
            }
            None => {
                map.insert(call_id, delegation);
            }
        }
    }

    /// Mark a live delegation's placeholder as committed - mirrors Java
    /// `markPlaceholderCommitted`.
    pub fn mark_placeholder_committed(session_id: &str, call_id: &str) {
        if call_id.trim().is_empty() {
            return;
        }
        let mut by = by_session().lock().expect("live store mutex poisoned");
        let Some(map) = by.get_mut(session_id) else {
            return;
        };
        if let Some(existing) = map.get_mut(call_id) {
            let updated = existing.clone().with_placeholder_committed(true);
            *existing = updated;
        }
    }

    /// Remove a live delegation - mirrors Java `remove`. The session stays
    /// tracked so an empty live map remains authoritative.
    pub fn remove(session_id: &str, call_id: &str) {
        if call_id.trim().is_empty() {
            return;
        }
        let mut by = by_session().lock().expect("live store mutex poisoned");
        let Some(map) = by.get_mut(session_id) else {
            return;
        };
        map.remove(call_id);
        if map.is_empty() {
            by.remove(session_id);
        }
    }

    /// Clear all live state for a session - mirrors Java `clear`.
    pub fn clear(session_id: &str) {
        by_session()
            .lock()
            .expect("live store mutex poisoned")
            .remove(session_id);
        tracked_sessions()
            .lock()
            .expect("tracked mutex poisoned")
            .remove(session_id);
    }

    /// Whether this process has already indexed the session - mirrors Java
    /// `isTracked`.
    pub fn is_tracked(session_id: &str) -> bool {
        tracked_sessions()
            .lock()
            .expect("tracked mutex poisoned")
            .contains_key(session_id)
    }
}

/// Merge two delegations: prefer `right`'s non-blank fields, fall back to
/// `left`, OR the placeholder flag - mirrors Java `mergeDelegations`.
fn merge_delegations(
    left: Option<&InFlightDelegation>,
    right: &InFlightDelegation,
) -> InFlightDelegation {
    let Some(l) = left else {
        return right.clone();
    };
    let placeholder = l.is_placeholder_committed() || right.is_placeholder_committed();
    InFlightDelegationBuilder::default()
        .call_id(coalesce_str(right.call_id(), l.call_id()))
        .tool_name(coalesce_str(right.tool_name(), l.tool_name()))
        .user_query(coalesce_opt(
            right.user_query().map(str::to_string),
            l.user_query().map(str::to_string),
        ))
        .host_task_id(coalesce_opt(
            right.host_task_id().map(str::to_string),
            l.host_task_id().map(str::to_string),
        ))
        .ua_turn_seq(if right.ua_turn_seq() >= 0 {
            right.ua_turn_seq()
        } else {
            l.ua_turn_seq()
        })
        .placeholder_committed(placeholder)
        .started_at_ms(if right.started_at_ms() > 0 {
            right.started_at_ms()
        } else {
            l.started_at_ms()
        })
        .build_inner()
}

fn coalesce_str(preferred: &str, fallback: &str) -> String {
    if !preferred.trim().is_empty() {
        preferred.to_string()
    } else {
        fallback.to_string()
    }
}

fn coalesce_opt(preferred: Option<String>, fallback: Option<String>) -> Option<String> {
    match preferred {
        Some(s) if !s.trim().is_empty() => Some(s),
        _ => fallback,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn unique(label: &str) -> String {
        static COUNTER: Mutex<u64> = Mutex::new(0);
        let mut n = COUNTER.lock().unwrap();
        *n += 1;
        format!("{}-{}", label, n)
    }

    fn deleg(call_id: &str, tool: &str, placeholder: bool, started: i64) -> InFlightDelegation {
        InFlightDelegation::builder()
            .call_id(call_id)
            .tool_name(tool)
            .placeholder_committed(placeholder)
            .started_at_ms(started)
            .build()
            .unwrap()
    }

    #[test]
    fn upsert_get_snapshot() {
        let sid = unique("sid");
        InFlightDelegationLiveStore::upsert(&sid, deleg("c1", "tool", false, 100));
        assert!(InFlightDelegationLiveStore::is_tracked(&sid));
        assert_eq!(
            InFlightDelegationLiveStore::get(&sid, "c1")
                .unwrap()
                .tool_name(),
            "tool"
        );
        let snap = InFlightDelegationLiveStore::snapshot(&sid);
        assert_eq!(snap.len(), 1);
        InFlightDelegationLiveStore::clear(&sid);
    }

    #[test]
    fn merge_into_untracked_returns_persisted() {
        let sid = unique("sid");
        let mut persisted = HashMap::new();
        persisted.insert("p1".to_string(), deleg("p1", "ptool", true, 1));
        let merged = InFlightDelegationLiveStore::merge_into(&sid, &persisted);
        assert_eq!(merged.len(), 1);
        assert!(merged.contains_key("p1"));
    }

    #[test]
    fn merge_into_tracked_live_authoritative() {
        let sid = unique("sid");
        InFlightDelegationLiveStore::upsert(&sid, deleg("c1", "tool", false, 100));
        let mut persisted = HashMap::new();
        persisted.insert("p1".to_string(), deleg("p1", "ptool", true, 1));
        let merged = InFlightDelegationLiveStore::merge_into(&sid, &persisted);
        // live authoritative: only live entry c1, persisted p1 dropped
        assert_eq!(merged.len(), 1);
        assert!(merged.contains_key("c1"));
        assert!(!merged.contains_key("p1"));
        InFlightDelegationLiveStore::clear(&sid);
    }

    #[test]
    fn merge_into_tracked_empty_live_yields_empty() {
        let sid = unique("sid");
        InFlightDelegationLiveStore::upsert(&sid, deleg("c1", "tool", false, 100));
        InFlightDelegationLiveStore::remove(&sid, "c1");
        // tracked but empty live -> empty (not persisted)
        let mut persisted = HashMap::new();
        persisted.insert("p1".to_string(), deleg("p1", "ptool", true, 1));
        let merged = InFlightDelegationLiveStore::merge_into(&sid, &persisted);
        assert!(merged.is_empty());
        assert!(InFlightDelegationLiveStore::is_tracked(&sid));
        InFlightDelegationLiveStore::clear(&sid);
    }

    #[test]
    fn mark_placeholder_committed() {
        let sid = unique("sid");
        InFlightDelegationLiveStore::upsert(&sid, deleg("c1", "tool", false, 100));
        InFlightDelegationLiveStore::mark_placeholder_committed(&sid, "c1");
        assert!(InFlightDelegationLiveStore::get(&sid, "c1")
            .unwrap()
            .is_placeholder_committed());
        InFlightDelegationLiveStore::clear(&sid);
    }

    #[test]
    fn upsert_merges_placeholder_flag() {
        let sid = unique("sid");
        InFlightDelegationLiveStore::upsert(&sid, deleg("c1", "tool", false, 100));
        // second upsert with placeholder true should OR the flag
        InFlightDelegationLiveStore::upsert(&sid, deleg("c1", "tool", true, 200));
        let got = InFlightDelegationLiveStore::get(&sid, "c1").unwrap();
        assert!(got.is_placeholder_committed());
        assert_eq!(got.started_at_ms(), 200); // right preferred
        InFlightDelegationLiveStore::clear(&sid);
    }

    #[test]
    fn clear_removes_tracking() {
        let sid = unique("sid");
        InFlightDelegationLiveStore::upsert(&sid, deleg("c1", "tool", false, 100));
        InFlightDelegationLiveStore::clear(&sid);
        assert!(!InFlightDelegationLiveStore::is_tracked(&sid));
        assert!(InFlightDelegationLiveStore::snapshot(&sid).is_empty());
    }
}
