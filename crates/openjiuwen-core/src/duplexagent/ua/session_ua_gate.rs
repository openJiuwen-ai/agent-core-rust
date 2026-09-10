//! Per-session turn gate: later queries await the prior turn's U+A commit
//! before proceeding. Mirrors Java `SessionUaGate`.
//!
//! Java uses `ReentrantLock` + `Condition.await/signalAll`. Rust uses
//! `tokio::sync::watch` to broadcast wakeups: every waiter holds a receiver
//! and re-checks the predicate after each `send`. This is lossless - a `send`
//! that lands between a waiter's predicate check and its `changed().await` is
//! still observed, because `changed` reports any send after the receiver's
//! last-seen version (whereas a bare `Notify::notify_waiters` with no waiter
//! registered would drop the wakeup).

use std::collections::{HashMap, HashSet};
use std::sync::{Arc, Mutex, RwLock};

use serde_json::{Map, Value};
use tokio::sync::watch;

const STATE_NEXT_TURN: &str = "next_turn";
const STATE_LAST_COMPLETED: &str = "last_completed";
const STATE_SKIPPED: &str = "skipped";

pub struct SessionUaGate {
    sessions: RwLock<HashMap<String, Arc<SessionState>>>,
}

struct SessionState {
    inner: Mutex<SessionStateInner>,
    notify: watch::Sender<()>,
}

struct SessionStateInner {
    next_turn: i32,
    last_completed_turn: i32,
    skipped_turns: HashSet<i32>,
}

impl SessionState {
    fn new() -> Self {
        let (tx, _rx) = watch::channel(());
        Self {
            inner: Mutex::new(SessionStateInner {
                next_turn: 0,
                last_completed_turn: -1,
                skipped_turns: HashSet::new(),
            }),
            notify: tx,
        }
    }
}

impl Default for SessionUaGate {
    fn default() -> Self {
        Self::new()
    }
}

impl SessionUaGate {
    pub fn new() -> Self {
        Self {
            sessions: RwLock::new(HashMap::new()),
        }
    }

    /// Allocate the next turn sequence for a session - mirrors Java
    /// `registerTurn`.
    pub fn register_turn(&self, session_id: &str) -> i32 {
        let state = self.get_or_create(session_id);
        let mut inner = state.inner.lock().expect("session state mutex poisoned");
        let t = inner.next_turn;
        inner.next_turn += 1;
        t
    }

    /// Block until the prior turn's first assistant reply is committed (or
    /// skipped) - mirrors Java `awaitPriorFirstA`.
    pub async fn await_prior_first_a(&self, session_id: &str, turn_seq: i32) {
        if turn_seq <= 0 {
            return;
        }
        let state = self.get_or_create(session_id);
        let prior = turn_seq - 1;
        let mut rx = state.notify.subscribe();
        loop {
            {
                let inner = state.inner.lock().expect("session state mutex poisoned");
                if inner.last_completed_turn >= prior || inner.skipped_turns.contains(&prior) {
                    return;
                }
            }
            if rx.changed().await.is_err() {
                // sender dropped (session removed) - stop waiting
                return;
            }
        }
    }

    /// Mark the first assistant reply of a turn as committed - mirrors Java
    /// `markFirstA`.
    pub fn mark_first_a(&self, session_id: &str, turn_seq: i32) {
        let Some(state) = self.get(session_id) else {
            return;
        };
        {
            let mut inner = state.inner.lock().expect("session state mutex poisoned");
            if turn_seq > inner.last_completed_turn {
                inner.last_completed_turn = turn_seq;
            }
        }
        let _ = state.notify.send(());
    }

    /// True when a later UA turn has already `register_turn`ed (barge waiting
    /// on `await_prior_first_a`). Used so the current host can commit
    /// placeholders from its live buffer (with `tool_calls`) before
    /// `mark_first_a` — rust ContextEngine clones are not live like Java.
    ///
    /// Example: U1 is turn 0 (`next_turn` was 1 after U1 registered); U2
    /// barge registered → `next_turn == 2` → returns true for `current_turn=0`.
    pub fn has_later_turn_registered(&self, session_id: &str, current_turn: i32) -> bool {
        let Some(state) = self.get(session_id) else {
            return false;
        };
        let inner = state.inner.lock().expect("session state mutex poisoned");
        inner.next_turn > current_turn + 1
    }

    /// Mark a turn as skipped so waiters on it proceed - mirrors Java
    /// `markSkipped`.
    pub fn mark_skipped(&self, session_id: &str, turn_seq: i32, _reason: &str) {
        let Some(state) = self.get(session_id) else {
            return;
        };
        {
            let mut inner = state.inner.lock().expect("session state mutex poisoned");
            inner.skipped_turns.insert(turn_seq);
        }
        let _ = state.notify.send(());
    }

    /// Drop all state for a session - mirrors Java `removeSession`.
    pub fn remove_session(&self, session_id: &str) {
        self.sessions
            .write()
            .expect("sessions rwlock poisoned")
            .remove(session_id);
    }

    /// Restore gate state from a persisted blob - mirrors Java `loadState`.
    pub fn load_state(&self, session_id: &str, blob: &Map<String, Value>) {
        if session_id.is_empty() || blob.is_empty() {
            return;
        }
        let state = self.get_or_create(session_id);
        let mut inner = state.inner.lock().expect("session state mutex poisoned");
        if let Some(v) = blob.get(STATE_NEXT_TURN).and_then(Self::number_to_i32) {
            inner.next_turn = v;
        }
        if let Some(v) = blob.get(STATE_LAST_COMPLETED).and_then(Self::number_to_i32) {
            inner.last_completed_turn = v;
        }
        if let Some(arr) = blob.get(STATE_SKIPPED).and_then(Value::as_array) {
            inner.skipped_turns.clear();
            for v in arr {
                if let Some(n) = Self::number_to_i32(v) {
                    inner.skipped_turns.insert(n);
                }
            }
        }
    }

    /// Snapshot gate state for persistence - mirrors Java `exportState`.
    pub fn export_state(&self, session_id: &str) -> Map<String, Value> {
        let mut map = Map::new();
        let Some(state) = self.get(session_id) else {
            return map;
        };
        let inner = state.inner.lock().expect("session state mutex poisoned");
        map.insert(STATE_NEXT_TURN.to_string(), Value::from(inner.next_turn));
        map.insert(
            STATE_LAST_COMPLETED.to_string(),
            Value::from(inner.last_completed_turn),
        );
        map.insert(
            STATE_SKIPPED.to_string(),
            Value::Array(
                inner
                    .skipped_turns
                    .iter()
                    .copied()
                    .map(Value::from)
                    .collect(),
            ),
        );
        map
    }

    /// Mirror Java `value instanceof Number → number.intValue()`: fractional
    /// numbers truncate, `u64` wraps — any JSON number coerces to `i32`.
    fn number_to_i32(v: &Value) -> Option<i32> {
        match v {
            Value::Number(n) => {
                if let Some(i) = n.as_i64() {
                    return Some(i as i32);
                }
                if let Some(u) = n.as_u64() {
                    return Some(u as i32);
                }
                if let Some(f) = n.as_f64() {
                    return Some(f as i32);
                }
                None
            }
            _ => None,
        }
    }

    fn get_or_create(&self, session_id: &str) -> Arc<SessionState> {
        if let Some(s) = self
            .sessions
            .read()
            .expect("sessions rwlock poisoned")
            .get(session_id)
        {
            return Arc::clone(s);
        }
        let mut w = self.sessions.write().expect("sessions rwlock poisoned");
        w.entry(session_id.to_string())
            .or_insert_with(|| Arc::new(SessionState::new()))
            .clone()
    }

    fn get(&self, session_id: &str) -> Option<Arc<SessionState>> {
        self.sessions
            .read()
            .expect("sessions rwlock poisoned")
            .get(session_id)
            .cloned()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::Duration;

    #[test]
    fn register_turn_increments() {
        let gate = SessionUaGate::new();
        assert_eq!(gate.register_turn("s1"), 0);
        assert_eq!(gate.register_turn("s1"), 1);
        assert_eq!(gate.register_turn("s2"), 0);
    }

    #[test]
    fn has_later_turn_registered_detects_barge() {
        let gate = SessionUaGate::new();
        let u1 = gate.register_turn("s1"); // 0, next=1
        assert!(!gate.has_later_turn_registered("s1", u1));
        let _u2 = gate.register_turn("s1"); // 1, next=2
        assert!(gate.has_later_turn_registered("s1", u1));
        assert!(!gate.has_later_turn_registered("missing", 0));
    }

    #[tokio::test]
    async fn await_prior_resolves_after_mark_first_a() {
        let gate = Arc::new(SessionUaGate::new());
        let seq = gate.register_turn("s1"); // 0
        let next = gate.register_turn("s1"); // 1
        assert_eq!(seq, 0);
        let g = Arc::clone(&gate);
        let handle = tokio::spawn(async move {
            g.await_prior_first_a("s1", next).await;
        });
        tokio::time::sleep(Duration::from_millis(20)).await;
        assert!(!handle.is_finished());
        gate.mark_first_a("s1", seq);
        handle.await.unwrap();
    }

    #[tokio::test]
    async fn await_prior_resolves_after_mark_skipped() {
        let gate = Arc::new(SessionUaGate::new());
        gate.register_turn("s1"); // 0
        let next = gate.register_turn("s1"); // 1
        let g = Arc::clone(&gate);
        let handle = tokio::spawn(async move {
            g.await_prior_first_a("s1", next).await;
        });
        tokio::time::sleep(Duration::from_millis(20)).await;
        assert!(!handle.is_finished());
        gate.mark_skipped("s1", next - 1, "test");
        handle.await.unwrap();
    }

    #[tokio::test]
    async fn await_prior_no_wait_when_turn_zero() {
        let gate = SessionUaGate::new();
        // turn_seq <= 0 returns immediately
        gate.await_prior_first_a("s1", 0).await;
    }

    #[test]
    fn export_load_round_trip() {
        let gate = SessionUaGate::new();
        gate.register_turn("s1");
        gate.register_turn("s1");
        gate.mark_first_a("s1", 0);
        gate.mark_skipped("s1", 1, "x");
        let blob = gate.export_state("s1");
        assert_eq!(blob[STATE_NEXT_TURN], 2);
        assert_eq!(blob[STATE_LAST_COMPLETED], 0);

        let gate2 = SessionUaGate::new();
        gate2.load_state("s1", &blob);
        let blob2 = gate2.export_state("s1");
        assert_eq!(blob2[STATE_NEXT_TURN], 2);
        assert_eq!(blob2[STATE_LAST_COMPLETED], 0);
        let skipped = blob2[STATE_SKIPPED].as_array().unwrap();
        assert!(skipped.contains(&Value::from(1)));
    }

    #[test]
    fn export_state_missing_session_is_empty() {
        let gate = SessionUaGate::new();
        assert!(gate.export_state("nope").is_empty());
    }
}
