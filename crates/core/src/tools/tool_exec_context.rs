//! Tool-execution context vocabulary: the runtime identity, workspace
//! binding, cancellation and event-sink types carried through every
//! context-aware tool invocation.
//!
//! Owned here (tools) because the `Tool::invoke_with_context` /
//! `Tool::cancel_with_context` signatures express these types; the coding
//! session runtime (`single_agent::runtime`) re-exports them at its original
//! paths (2026-09-30, moved from `single_agent::runtime`).

use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::collections::BTreeSet;
use std::sync::Arc;

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
pub struct RunIdentity {
    pub session_id: String,
    pub run_id: String,
    pub agent_id: String,
    pub parent_run_id: Option<String>,
}
#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
pub enum ExecutionBackend {
    LocalControlled,
    Sandbox { id: String },
}
#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
pub struct WorkspaceBinding {
    pub backend: ExecutionBackend,
    pub project_id: String,
    pub repo_id: Option<String>,
    pub worktree_id: Option<String>,
    pub root: std::path::PathBuf,
    pub cwd: std::path::PathBuf,
    pub data_dir: std::path::PathBuf,
    pub temp_dir: std::path::PathBuf,
    pub branch: Option<String>,
}
/// watch retains cancellation for late subscribers and cannot lose a wakeup.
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
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct RuntimeEvent {
    pub sequence: u64,
    pub identity: RunIdentity,
    pub kind: String,
    pub call_id: Option<String>,
    #[serde(default)]
    pub payload: Value,
}
pub trait EventSink: Send + Sync {
    fn emit(&self, event: &RuntimeEvent);
}
#[derive(Clone)]
pub struct ToolExecutionContext {
    pub identity: RunIdentity,
    pub workspace: WorkspaceBinding,
    pub allowed_tools: BTreeSet<String>,
    pub deadline: Option<tokio::time::Instant>,
    pub cancel: Cancellation,
    pub events: Option<Arc<dyn EventSink>>,
}
