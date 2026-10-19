//! No-op listener used when UA atomicity is disabled or the gate is not wired
//! yet. Mirrors Java `NoOpUaCommitListener`.

use super::ua_commit_listener::UaCommitListener;

#[derive(Default)]
pub struct NoOpUaCommitListener;

impl UaCommitListener for NoOpUaCommitListener {
    fn on_ua_pair_committed(&self, _session_id: &str, _ua_turn_seq: i32) {
        // intentionally empty
    }
}
