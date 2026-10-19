//! Durable child registry. Workspace leases are supplied by B; execution by
//! the core runtime adapter. Observing a child never invokes a model.
use crate::runtime::*;
mod scheduler;
use rusqlite::{params, OptionalExtension};
pub use scheduler::*;
use serde::{Deserialize, Serialize};
use std::{collections::BTreeSet, sync::Mutex};

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct ChildSnapshot {
    pub identity: RunIdentity,
    pub parent: RunIdentity,
    pub workspace: WorkspaceBinding,
    pub lease_id: Option<String>,
    pub allowed_tools: BTreeSet<String>,
    pub depth: u32,
    pub state: RunState,
    pub result: Option<serde_json::Value>,
    pub result_consumed: bool,
    pub pending: Option<PendingInterrupt>,
}
pub struct SubagentRegistry {
    conn: Mutex<rusqlite::Connection>,
    max_depth: u32,
    max_parallel: usize,
    changes: tokio::sync::watch::Sender<u64>,
}
fn storage() -> RuntimeError {
    RuntimeError::new(ErrorKind::Storage, "child registry operation failed")
}
impl SubagentRegistry {
    pub fn open(
        path: impl AsRef<std::path::Path>,
        max_depth: u32,
        max_parallel: usize,
    ) -> Result<Self> {
        if max_depth == 0 || max_parallel == 0 {
            return Err(RuntimeError::new(
                ErrorKind::InvalidInput,
                "limits must be positive",
            ));
        }
        let conn = rusqlite::Connection::open(path).map_err(|_| storage())?;
        conn.busy_timeout(std::time::Duration::from_secs(5))
            .map_err(|_| storage())?;
        conn.execute_batch("PRAGMA journal_mode=WAL; CREATE TABLE IF NOT EXISTS coding_children(run_id TEXT PRIMARY KEY, parent_id TEXT NOT NULL, data TEXT NOT NULL); CREATE TABLE IF NOT EXISTS coding_closed(identity TEXT PRIMARY KEY); CREATE TABLE IF NOT EXISTS coding_child_cancellations(identity TEXT PRIMARY KEY); CREATE TABLE IF NOT EXISTS coding_child_claims(run_id TEXT PRIMARY KEY, generation INTEGER NOT NULL); CREATE TABLE IF NOT EXISTS coding_child_releases(run_id TEXT PRIMARY KEY); CREATE TABLE IF NOT EXISTS coding_budgets(identity TEXT PRIMARY KEY, capacity INTEGER NOT NULL, used INTEGER NOT NULL); CREATE TABLE IF NOT EXISTS coding_budget_charges(identity TEXT NOT NULL, request TEXT NOT NULL, amount INTEGER NOT NULL, PRIMARY KEY(identity,request));").map_err(|_| storage())?;
        Ok(Self {
            conn: Mutex::new(conn),
            max_depth,
            max_parallel,
            changes: tokio::sync::watch::channel(0).0,
        })
    }
    pub fn spawn(
        &self,
        parent: &ToolExecutionContext,
        mut child: ChildSnapshot,
    ) -> Result<ChildSnapshot> {
        if parent.cancel.is_cancelled() {
            return Err(RuntimeError::new(ErrorKind::Cancelled, "parent cancelled"));
        }
        if [
            &child.identity.session_id,
            &child.identity.run_id,
            &child.identity.agent_id,
        ]
        .iter()
        .any(|id| id.trim().is_empty())
            || child.parent != parent.identity
            || child.identity.parent_run_id.as_deref() != Some(&parent.identity.run_id)
            || child.identity.session_id == parent.identity.session_id
            || child.identity.run_id == parent.identity.run_id
            || child.workspace.backend != parent.workspace.backend
            || child.workspace.project_id != parent.workspace.project_id
            || child.workspace.repo_id != parent.workspace.repo_id
        {
            return Err(RuntimeError::new(
                ErrorKind::InvalidInput,
                "invalid child ownership or workspace",
            ));
        }
        let mut conn = self.conn.lock().map_err(|_| storage())?;
        let tx = conn
            .transaction_with_behavior(rusqlite::TransactionBehavior::Immediate)
            .map_err(|_| storage())?;
        let parent_json: Option<String> = tx
            .query_row(
                "SELECT data FROM coding_children WHERE run_id=?1",
                [&parent.identity.run_id],
                |r| r.get(0),
            )
            .optional()
            .map_err(|_| storage())?;
        let inherited: Option<ChildSnapshot> = parent_json
            .map(|v| serde_json::from_str(&v).map_err(|_| storage()))
            .transpose()?;
        if parent.identity.parent_run_id.is_some() && inherited.is_none() {
            return Err(RuntimeError::new(
                ErrorKind::InvalidInput,
                "unknown parent child",
            ));
        }
        if inherited.as_ref().is_some_and(|p| {
            p.identity != parent.identity
                || p.workspace != parent.workspace
                || matches!(
                    p.state,
                    RunState::Completed | RunState::Cancelled | RunState::Failed
                )
        }) {
            return Err(RuntimeError::new(
                ErrorKind::InvalidInput,
                "parent identity/state mismatch",
            ));
        }
        // Check every ancestor inside the admission transaction: closing a tree
        // fences future descendants even across registry connections.
        let mut ancestor = parent.identity.clone();
        loop {
            if child.identity.run_id == ancestor.run_id
                || child.identity.session_id == ancestor.session_id
            {
                return Err(RuntimeError::new(
                    ErrorKind::Conflict,
                    "child reuses an ancestor identity",
                ));
            }
            let key = serde_json::to_string(&ancestor).map_err(|_| storage())?;
            let closed: bool = tx
                .query_row(
                    "SELECT EXISTS(SELECT 1 FROM coding_closed WHERE identity=?1)",
                    [&key],
                    |r| r.get(0),
                )
                .map_err(|_| storage())?;
            if closed {
                return Err(RuntimeError::new(
                    ErrorKind::Cancelled,
                    "parent tree closed",
                ));
            }
            let data: Option<String> = tx
                .query_row(
                    "SELECT data FROM coding_children WHERE run_id=?1",
                    [&ancestor.run_id],
                    |r| r.get(0),
                )
                .optional()
                .map_err(|_| storage())?;
            match data {
                Some(data) => {
                    let node: ChildSnapshot = serde_json::from_str(&data).map_err(|_| storage())?;
                    ancestor = node.parent;
                }
                None => break,
            }
        }
        child.depth = inherited.as_ref().map(|p| p.depth + 1).unwrap_or(1);
        if child.depth > self.max_depth {
            return Err(RuntimeError::new(
                ErrorKind::Conflict,
                "subagent depth limit",
            ));
        }
        let mut statement = tx
            .prepare("SELECT data FROM coding_children")
            .map_err(|_| storage())?;
        let rows = statement
            .query_map([], |r| r.get::<_, String>(0))
            .map_err(|_| storage())?;
        let mut active = 0;
        for row in rows {
            let s: ChildSnapshot =
                serde_json::from_str(&row.map_err(|_| storage())?).map_err(|_| storage())?;
            if s.identity.session_id == child.identity.session_id
                || s.parent.session_id == child.identity.session_id
                || s.parent.run_id == child.identity.run_id
                || s.identity.run_id == child.identity.run_id
            {
                return Err(RuntimeError::new(
                    ErrorKind::Conflict,
                    "child identity already registered",
                ));
            }
            if matches!(
                s.state,
                RunState::Queued
                    | RunState::Running
                    | RunState::WaitingInput
                    | RunState::RecoveryRequired
            ) {
                active += 1;
            }
        }
        drop(statement);
        if active >= self.max_parallel {
            return Err(RuntimeError::new(
                ErrorKind::Conflict,
                "subagent concurrency limit",
            ));
        }
        child.allowed_tools = child
            .allowed_tools
            .intersection(&parent.allowed_tools)
            .cloned()
            .collect();
        if let Some(p) = inherited {
            child.allowed_tools = child
                .allowed_tools
                .intersection(&p.allowed_tools)
                .cloned()
                .collect();
        }
        child.state = RunState::Queued;
        child.result = None;
        child.result_consumed = false;
        child.pending = None;
        tx.execute(
            "INSERT INTO coding_children VALUES (?1,?2,?3)",
            params![
                child.identity.run_id,
                parent.identity.run_id,
                serde_json::to_string(&child).map_err(|_| storage())?
            ],
        )
        .map_err(|_| RuntimeError::new(ErrorKind::Conflict, "child id already exists"))?;
        tx.commit().map_err(|_| storage())?;
        self.changes.send_modify(|v| *v += 1);
        Ok(child)
    }
    pub fn list(&self, parent: &RunIdentity) -> Result<Vec<ChildSnapshot>> {
        let conn = self.conn.lock().map_err(|_| storage())?;
        let mut stmt = conn
            .prepare("SELECT data FROM coding_children WHERE parent_id=?1 ORDER BY run_id")
            .map_err(|_| storage())?;
        let rows = stmt
            .query_map([&parent.run_id], |r| r.get::<_, String>(0))
            .map_err(|_| storage())?;
        let mut children = vec![];
        for row in rows {
            let child: ChildSnapshot =
                serde_json::from_str(&row.map_err(|_| storage())?).map_err(|_| storage())?;
            if child.parent == *parent {
                children.push(child);
            }
        }
        Ok(children)
    }
    /// A runtime snapshot is the authority for execution state; do not reconstruct futures.
    pub fn update(&self, snapshot: &ExecutionSnapshot) -> Result<()> {
        self.mutate_owned(&snapshot.identity.run_id, Some(0), |child| {
            if child.identity != snapshot.identity
                || child.workspace != snapshot.workspace
                || !snapshot.allowed_tools.is_subset(&child.allowed_tools)
            {
                return Err(RuntimeError::new(
                    ErrorKind::InvalidInput,
                    "child identity mismatch",
                ));
            }
            if matches!(
                child.state,
                RunState::Completed | RunState::Cancelled | RunState::Failed
            ) {
                return Err(RuntimeError::new(ErrorKind::Conflict, "child is terminal"));
            }
            child.state = snapshot.state;
            child.pending = snapshot.pending.clone();
            if snapshot.state == RunState::Completed {
                child.result =
                    Some(serde_json::to_value(&snapshot.completed).map_err(|_| storage())?);
            }
            Ok(())
        })
    }
    pub fn take_result(
        &self,
        parent: &RunIdentity,
        run_id: &str,
    ) -> Result<Option<serde_json::Value>> {
        let mut result = None;
        self.mutate(run_id, |child| {
            if child.parent != *parent {
                return Err(RuntimeError::new(
                    ErrorKind::InvalidInput,
                    "parent ownership mismatch",
                ));
            }
            if child.state == RunState::Completed && !child.result_consumed {
                result = child.result.clone();
                child.result_consumed = true;
            }
            Ok(())
        })?;
        Ok(result)
    }
    fn mutate(&self, run_id: &str, f: impl FnOnce(&mut ChildSnapshot) -> Result<()>) -> Result<()> {
        self.mutate_owned(run_id, None, f)
    }
    fn mutate_owned(
        &self,
        run_id: &str,
        generation: Option<u64>,
        f: impl FnOnce(&mut ChildSnapshot) -> Result<()>,
    ) -> Result<()> {
        let mut conn = self.conn.lock().map_err(|_| storage())?;
        let tx = conn
            .transaction_with_behavior(rusqlite::TransactionBehavior::Immediate)
            .map_err(|_| storage())?;
        if let Some(generation) = generation {
            let current: Option<u64> = tx
                .query_row(
                    "SELECT generation FROM coding_child_claims WHERE run_id=?1",
                    [run_id],
                    |r| r.get(0),
                )
                .optional()
                .map_err(|_| storage())?;
            if (generation == 0 && current.is_some())
                || (generation != 0 && current != Some(generation))
            {
                return Err(RuntimeError::new(
                    ErrorKind::Conflict,
                    "obsolete child worker",
                ));
            }
        }
        let data: Option<String> = tx
            .query_row(
                "SELECT data FROM coding_children WHERE run_id=?1",
                [run_id],
                |r| r.get(0),
            )
            .optional()
            .map_err(|_| storage())?;
        let mut child: ChildSnapshot = serde_json::from_str(
            &data.ok_or_else(|| RuntimeError::new(ErrorKind::NotFound, "child not found"))?,
        )
        .map_err(|_| storage())?;
        f(&mut child)?;
        tx.execute(
            "UPDATE coding_children SET data=?2 WHERE run_id=?1",
            params![
                run_id,
                serde_json::to_string(&child).map_err(|_| storage())?
            ],
        )
        .map_err(|_| storage())?;
        tx.commit().map_err(|_| storage())?;
        self.changes.send_modify(|v| *v += 1);
        Ok(())
    }
    /// Wait is bounded and observes only. Polling also observes another process's commits.
    pub async fn wait(
        &self,
        parent: &RunIdentity,
        run_id: &str,
        timeout: std::time::Duration,
    ) -> Result<ChildSnapshot> {
        let mut changes = self.changes.subscribe();
        let until = tokio::time::Instant::now() + timeout;
        loop {
            let child = self
                .list(parent)?
                .into_iter()
                .find(|s| s.identity.run_id == run_id)
                .ok_or_else(|| RuntimeError::new(ErrorKind::NotFound, "child not found"))?;
            if !matches!(child.state, RunState::Queued | RunState::Running) {
                return Ok(child);
            }
            tokio::select! {
                _ = tokio::time::sleep_until(until) => return Err(RuntimeError::new(ErrorKind::Deadline, "wait timed out")),
                _ = changes.changed() => {},
                _ = tokio::time::sleep(std::time::Duration::from_millis(200)) => {},
            }
        }
    }
}

/// Lifecycle contract for the agent/workspace integration. The registry above
/// implements durable metadata only; a scheduler must provide these methods.
#[async_trait::async_trait]
pub trait SubagentRuntime: Send + Sync {
    async fn spawn(
        &self,
        parent: &ToolExecutionContext,
        child: ChildSnapshot,
        input: serde_json::Value,
    ) -> Result<ChildSnapshot>;
    async fn wait(
        &self,
        parent: &RunIdentity,
        run_id: &str,
        timeout: std::time::Duration,
    ) -> Result<ChildSnapshot>;
    async fn list(&self, parent: &RunIdentity) -> Result<Vec<ChildSnapshot>>;
    async fn input(
        &self,
        parent: &RunIdentity,
        run_id: &str,
        request_id: &str,
        input: serde_json::Value,
    ) -> Result<()>;
    async fn close(&self, parent: &RunIdentity, run_id: &str) -> Result<()>;
    async fn resume(
        &self,
        parent: &RunIdentity,
        run_id: &str,
        interrupt_id: &str,
        request_id: &str,
        approved: bool,
    ) -> Result<ChildSnapshot>;
    async fn reply(
        &self,
        parent: &RunIdentity,
        run_id: &str,
        reply: InteractionReply,
    ) -> Result<ChildSnapshot> {
        let approved = match reply.decision {
            InteractionDecision::Authorize => true,
            InteractionDecision::Reject { .. } => false,
            InteractionDecision::Resolve { .. } => {
                return Err(RuntimeError::new(
                    ErrorKind::Unsupported,
                    "subagent runtime does not support resolved interaction input",
                ));
            }
        };
        self.resume(
            parent,
            run_id,
            &reply.interrupt_id,
            &reply.request_id,
            approved,
        )
        .await
    }
}
