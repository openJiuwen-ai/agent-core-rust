//! Local execution-identity types.
//!
//! Gateway no longer depends on Core. These are the only two shapes it needs:
//! a run identity (carried in work records) and a cancellation token (used by
//! adapters and background loops). Both are deliberately field-compatible with
//! the former Core types so state files and adapter code need no migration.

use serde::{Deserialize, Serialize};
use std::sync::Arc;

/// Identity of one execution. `session_id` is decided by the UI; gateway only
/// stores and forwards it.
#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
pub struct RunIdentity {
    pub session_id: String,
    pub run_id: String,
    pub agent_id: String,
    pub parent_run_id: Option<String>,
}

/// Cooperative stop signal.
///
/// Uses a `watch` channel so a late subscriber still observes a cancellation
/// that happened before it subscribed (`watch` retains the last value).
#[derive(Clone, Debug)]
pub struct Cancellation(Arc<tokio::sync::watch::Sender<bool>>);

impl Default for Cancellation {
    fn default() -> Self {
        Self(Arc::new(tokio::sync::watch::channel(false).0))
    }
}

impl Cancellation {
    pub fn cancel(&self) {
        self.0.send_replace(true);
    }

    pub fn is_cancelled(&self) -> bool {
        *self.0.borrow()
    }

    pub async fn cancelled(&self) {
        let mut rx = self.0.subscribe();
        let _ = rx.wait_for(|v| *v).await;
    }
}
