//! Callback after a User+Assistant pair is committed to the shared session
//! buffer. Mirrors Java `UaCommitListener`.
//!
//! Java is an interface with a single `onUaPairCommitted(sessionId, uaTurnSeq)`
//! method; Rust uses a trait with `Send + Sync` so listeners can be shared
//! across tasks.

pub trait UaCommitListener: Send + Sync {
    fn on_ua_pair_committed(&self, session_id: &str, ua_turn_seq: i32);
}
