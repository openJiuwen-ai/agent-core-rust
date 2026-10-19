//! Supervised child workers. Adapters use the core model loop and tool gates.
//! Recovery is explicit: a host must quiesce the previous worker/process owner.
use super::*;
use crate::{runtime::HarnessRuntimeFactory, schema::HarnessBindOptions};
use std::{collections::BTreeMap, sync::Arc, time::Duration};
use tokio::sync::{mpsc, oneshot, watch};

fn conflict(message: &str) -> RuntimeError {
    RuntimeError::new(ErrorKind::Conflict, message)
}
fn terminal(state: RunState) -> bool {
    matches!(
        state,
        RunState::Completed | RunState::Cancelled | RunState::Failed
    )
}

/// A durable, shared model-call budget. Charge before every provider attempt,
/// including parent calls and explicit retries. Stable request IDs make replay idempotent.
#[derive(Clone)]
pub struct ModelCallBudget {
    registry: Arc<SubagentRegistry>,
    root: RunIdentity,
}
impl ModelCallBudget {
    pub fn open(registry: Arc<SubagentRegistry>, root: RunIdentity, limit: u64) -> Result<Self> {
        if root.parent_run_id.is_some() || limit == 0 || limit > i64::MAX as u64 {
            return Err(RuntimeError::new(
                ErrorKind::InvalidInput,
                "invalid root budget",
            ));
        }
        let key = serde_json::to_string(&root).map_err(|_| storage())?;
        let conn = registry.conn.lock().map_err(|_| storage())?;
        conn.execute(
            "INSERT OR IGNORE INTO coding_budgets VALUES (?1,?2,0)",
            params![key, limit],
        )
        .map_err(|_| storage())?;
        let saved: u64 = conn
            .query_row(
                "SELECT capacity FROM coding_budgets WHERE identity=?1",
                [&key],
                |r| r.get(0),
            )
            .map_err(|_| storage())?;
        if saved != limit {
            return Err(conflict("budget already configured"));
        }
        drop(conn);
        Ok(Self { registry, root })
    }
    pub fn charge(&self, identity: &RunIdentity, request: &str, amount: u64) -> Result<u64> {
        if request.is_empty() || amount == 0 || amount > i64::MAX as u64 {
            return Err(RuntimeError::new(
                ErrorKind::InvalidInput,
                "invalid budget charge",
            ));
        }
        if self.registry.root(identity)? != self.root {
            return Err(conflict("budget ownership mismatch"));
        }
        let key = serde_json::to_string(&self.root).map_err(|_| storage())?;
        let request = serde_json::to_string(&(identity, request)).map_err(|_| storage())?;
        let mut conn = self.registry.conn.lock().map_err(|_| storage())?;
        let tx = conn
            .transaction_with_behavior(rusqlite::TransactionBehavior::Immediate)
            .map_err(|_| storage())?;
        let previous: Option<u64> = tx
            .query_row(
                "SELECT amount FROM coding_budget_charges WHERE identity=?1 AND request=?2",
                params![key, request],
                |r| r.get(0),
            )
            .optional()
            .map_err(|_| storage())?;
        let (limit, used): (u64, u64) = tx
            .query_row(
                "SELECT capacity,used FROM coding_budgets WHERE identity=?1",
                [&key],
                |r| Ok((r.get(0)?, r.get(1)?)),
            )
            .map_err(|_| storage())?;
        if let Some(previous) = previous {
            if previous != amount {
                return Err(conflict("changed budget charge"));
            }
            return Ok(limit - used);
        }
        if amount > limit - used {
            return Err(conflict("model call budget exhausted"));
        }
        tx.execute(
            "UPDATE coding_budgets SET used=used+?2 WHERE identity=?1",
            params![key, amount],
        )
        .map_err(|_| storage())?;
        tx.execute(
            "INSERT INTO coding_budget_charges VALUES (?1,?2,?3)",
            params![key, request, amount],
        )
        .map_err(|_| storage())?;
        tx.commit().map_err(|_| storage())?;
        Ok(limit - used - amount)
    }
}

/// B's owner-aware workspace/process/LSP boundary. Operations are idempotent by
/// child identity; retain validates the supplied lease and exact workspace/owner.
/// Release waits for owned processes/LSP teardown, drops references, and never
/// deletes a dirty worktree. Neither operation may leave untracked async work.
#[async_trait::async_trait]
pub trait ChildResources: Send + Sync {
    async fn retain(&self, child: &ChildSnapshot) -> Result<()>;
    async fn release(&self, child: &ChildSnapshot) -> Result<()>;
    /// Verify the old worker and its processes are stopped before takeover.
    /// Ordinary leases expiring are insufficient proof of process termination.
    async fn quiesce(&self, _child: &ChildSnapshot) -> Result<()> {
        Err(RuntimeError::new(
            ErrorKind::Unsupported,
            "host must verify old worker shutdown",
        ))
    }
}

/// C routes this envelope to parent_session while replying with child identity
/// and the original interrupt/call IDs. Reading this never drives execution.
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct ChildInteraction {
    pub parent_session: String,
    pub child: RunIdentity,
    pub parent: RunIdentity,
    pub interrupt: PendingInterrupt,
}

impl SubagentRegistry {
    fn get(&self, run_id: &str) -> Result<ChildSnapshot> {
        let conn = self.conn.lock().map_err(|_| storage())?;
        let data: Option<String> = conn
            .query_row(
                "SELECT data FROM coding_children WHERE run_id=?1",
                [run_id],
                |r| r.get(0),
            )
            .optional()
            .map_err(|_| storage())?;
        serde_json::from_str(
            &data.ok_or_else(|| RuntimeError::new(ErrorKind::NotFound, "child not found"))?,
        )
        .map_err(|_| storage())
    }
    fn owned(&self, parent: &RunIdentity, run_id: &str) -> Result<ChildSnapshot> {
        let child = self.get(run_id)?;
        if child.parent != *parent {
            return Err(conflict("parent ownership mismatch"));
        }
        Ok(child)
    }
    fn root(&self, identity: &RunIdentity) -> Result<RunIdentity> {
        let mut current = identity.clone();
        while current.parent_run_id.is_some() {
            let child = self.get(&current.run_id)?;
            if child.identity != current {
                return Err(conflict("child ownership mismatch"));
            }
            current = child.parent;
        }
        Ok(current)
    }
    fn claim(&self, run_id: &str, recover: Option<Option<u64>>) -> Result<u64> {
        let mut conn = self.conn.lock().map_err(|_| storage())?;
        let tx = conn
            .transaction_with_behavior(rusqlite::TransactionBehavior::Immediate)
            .map_err(|_| storage())?;
        if let Some(expected) = recover {
            let current: Option<u64> = tx
                .query_row(
                    "SELECT generation FROM coding_child_claims WHERE run_id=?1",
                    [run_id],
                    |r| r.get(0),
                )
                .optional()
                .map_err(|_| storage())?;
            if current != expected {
                return Err(conflict("competing child recovery"));
            }
            tx.execute("INSERT INTO coding_child_claims VALUES (?1,1) ON CONFLICT(run_id) DO UPDATE SET generation=generation+1", [run_id]).map_err(|_| storage())?;
        } else {
            tx.execute("INSERT INTO coding_child_claims VALUES (?1,1)", [run_id])
                .map_err(|_| conflict("child already has a worker"))?;
        }
        let generation = tx
            .query_row(
                "SELECT generation FROM coding_child_claims WHERE run_id=?1",
                [run_id],
                |r| r.get(0),
            )
            .map_err(|_| storage())?;
        tx.commit().map_err(|_| storage())?;
        Ok(generation)
    }

    fn worker_state(&self, run_id: &str, generation: u64, state: RunState) -> Result<()> {
        self.mutate_owned(run_id, Some(generation), |child| {
            child.state = state;
            if terminal(state) {
                child.pending = None;
            }
            Ok(())
        })
    }
    fn worker_snapshot(&self, generation: u64, snapshot: &ExecutionSnapshot) -> Result<()> {
        self.mutate_owned(&snapshot.identity.run_id, Some(generation), |child| {
            if child.identity != snapshot.identity
                || child.workspace != snapshot.workspace
                || !snapshot.allowed_tools.is_subset(&child.allowed_tools)
            {
                return Err(conflict("runtime changed child binding"));
            }
            child.state = snapshot.state;
            child.pending = snapshot.pending.clone();
            if snapshot.state == RunState::Completed {
                child.result = Some(match &snapshot.react {
                    Some(position) => position.output.clone().unwrap_or(serde_json::Value::Null),
                    None => serde_json::to_value(&snapshot.completed).map_err(|_| storage())?,
                });
            }
            Ok(())
        })
    }
    /// The fence and admission use SQLite immediate transactions. A descendant
    /// cannot be admitted after this returns, even by another registry instance.
    fn fence(&self, identity: &RunIdentity) -> Result<()> {
        let conn = self.conn.lock().map_err(|_| storage())?;
        conn.execute(
            "INSERT OR IGNORE INTO coding_closed VALUES (?1)",
            [serde_json::to_string(identity).map_err(|_| storage())?],
        )
        .map_err(|_| storage())?;
        Ok(())
    }
    fn request_close(&self, identity: &RunIdentity) -> Result<()> {
        self.fence(identity)?;
        self.conn
            .lock()
            .map_err(|_| storage())?
            .execute(
                "INSERT OR IGNORE INTO coding_child_cancellations VALUES (?1)",
                [serde_json::to_string(identity).map_err(|_| storage())?],
            )
            .map_err(|_| storage())?;
        Ok(())
    }
    fn is_closed(&self, identity: &RunIdentity) -> Result<bool> {
        let conn = self.conn.lock().map_err(|_| storage())?;
        conn.query_row(
            "SELECT EXISTS(SELECT 1 FROM coding_child_cancellations WHERE identity=?1)",
            [serde_json::to_string(identity).map_err(|_| storage())?],
            |r| r.get(0),
        )
        .map_err(|_| storage())
    }
    fn subtree(&self, identity: &RunIdentity) -> Result<Vec<ChildSnapshot>> {
        let mut frontier = vec![identity.clone()];
        let mut children = vec![];
        while let Some(parent) = frontier.pop() {
            for child in self.list(&parent)? {
                frontier.push(child.identity.clone());
                children.push(child);
            }
        }
        children.reverse(); // deepest descendants first
        Ok(children)
    }
    pub fn interactions(&self, parent: &RunIdentity) -> Result<Vec<ChildInteraction>> {
        Ok(self
            .subtree(parent)?
            .into_iter()
            .filter_map(|c| {
                c.pending.map(|interrupt| ChildInteraction {
                    parent_session: parent.session_id.clone(),
                    child: c.identity,
                    parent: c.parent,
                    interrupt,
                })
            })
            .collect())
    }
}

enum Command {
    Suspend(oneshot::Sender<Result<()>>),
    Input(String, serde_json::Value, oneshot::Sender<Result<()>>),
    Resume(String, String, bool, oneshot::Sender<Result<ChildSnapshot>>),
    Reply(InteractionReply, oneshot::Sender<Result<ChildSnapshot>>),
}
#[derive(Clone)]
struct Worker {
    cancel: Cancellation,
    commands: mpsc::Sender<Command>,
    done: watch::Receiver<Option<Result<()>>>,
}
struct Shared {
    registry: Arc<SubagentRegistry>,
    resources: Arc<dyn ChildResources>,
    workers: Mutex<BTreeMap<String, Worker>>,
}
/// Dropping a scheduler requests cancellation; call shutdown/finish_parent and
/// await the result to verify process termination and resource release.
pub struct SubagentScheduler {
    shared: Arc<Shared>,
    factory: Arc<dyn HarnessRuntimeFactory>,
    budget: ModelCallBudget,
}
impl Drop for SubagentScheduler {
    fn drop(&mut self) {
        if let Ok(workers) = self.shared.workers.lock() {
            for worker in workers.values() {
                worker.cancel.cancel();
            }
        }
    }
}
impl SubagentScheduler {
    pub fn new(
        registry: Arc<SubagentRegistry>,
        factory: Arc<dyn HarnessRuntimeFactory>,
        resources: Arc<dyn ChildResources>,
        budget: ModelCallBudget,
    ) -> Result<Self> {
        if !Arc::ptr_eq(&registry, &budget.registry) {
            return Err(conflict("budget uses another registry"));
        }
        Ok(Self {
            shared: Arc::new(Shared {
                registry,
                resources,
                workers: Mutex::new(BTreeMap::new()),
            }),
            factory,
            budget,
        })
    }
    fn worker(&self, run_id: &str) -> Result<Worker> {
        self.shared
            .workers
            .lock()
            .map_err(|_| storage())?
            .get(run_id)
            .cloned()
            .ok_or_else(|| {
                RuntimeError::new(
                    ErrorKind::RecoveryRequired,
                    "child needs explicit reattachment",
                )
            })
    }
    fn launch(
        &self,
        parent: &ToolExecutionContext,
        child: ChildSnapshot,
        input: Option<serde_json::Value>,
        generation: u64,
    ) -> Result<()> {
        let ctx = ToolExecutionContext {
            identity: child.identity.clone(),
            workspace: child.workspace.clone(),
            allowed_tools: child.allowed_tools.clone(),
            deadline: parent.deadline,
            cancel: Cancellation::default(),
            events: parent.events.clone(),
        };
        if self.shared.registry.is_closed(&child.identity)?
            || self.shared.registry.is_closed(&self.budget.root)?
        {
            ctx.cancel.cancel();
        }
        let runtime = self.factory.bind(
            ctx.clone(),
            HarnessBindOptions::default().with_model_budget(self.budget.clone()),
        )?;
        let (commands, receiver) = mpsc::channel(16);
        let (done_tx, done) = watch::channel(None);
        let worker = Worker {
            cancel: ctx.cancel.clone(),
            commands,
            done,
        };
        let mut workers = self.shared.workers.lock().map_err(|_| storage())?;
        if workers
            .get(&child.identity.run_id)
            .is_some_and(|w| w.done.borrow().is_none())
        {
            return Err(conflict("worker already attached"));
        }
        workers.retain(|_, worker| worker.done.borrow().is_none());
        workers.insert(child.identity.run_id.clone(), worker);
        let shared = self.shared.clone();
        let parent_cancel = parent.cancel.clone();
        tokio::spawn(async move {
            let result = supervise(
                shared.clone(),
                runtime,
                ctx,
                parent_cancel,
                child.clone(),
                input,
                receiver,
                generation,
            )
            .await;
            // Do not discard shutdown/storage failures: close/shutdown report them.
            done_tx.send_replace(Some(result));
        });
        Ok(())
    }
    /// Explicit restart integration. Never replays start, even for Queued rows:
    /// admission/start may straddle a crash. Quiesce is required before fencing.
    pub async fn reattach(
        &self,
        parent: &ToolExecutionContext,
        run_id: &str,
    ) -> Result<ChildSnapshot> {
        let child = self.shared.registry.owned(&parent.identity, run_id)?;
        if !child.allowed_tools.is_subset(&parent.allowed_tools)
            || child.workspace.backend != parent.workspace.backend
            || child.workspace.project_id != parent.workspace.project_id
            || child.workspace.repo_id != parent.workspace.repo_id
        {
            return Err(conflict(
                "parent policy/workspace changed; explicit migration required",
            ));
        }
        if self.shared.registry.root(&parent.identity)? != self.budget.root {
            return Err(conflict("wrong budget root"));
        }
        if self
            .shared
            .workers
            .lock()
            .map_err(|_| storage())?
            .get(run_id)
            .is_some_and(|w| w.done.borrow().is_none())
        {
            return Err(conflict("worker still attached"));
        }
        let expected: Option<u64> = self
            .shared
            .registry
            .conn
            .lock()
            .map_err(|_| storage())?
            .query_row(
                "SELECT generation FROM coding_child_claims WHERE run_id=?1",
                [run_id],
                |r| r.get(0),
            )
            .optional()
            .map_err(|_| storage())?;
        self.shared.resources.quiesce(&child).await?;
        let generation = self.shared.registry.claim(run_id, Some(expected))?;
        if terminal(child.state) {
            close_descendants(self.shared.clone(), child.identity.clone()).await?;
            release(&self.shared, &child).await?;
            return Ok(child);
        }
        self.shared
            .registry
            .worker_state(run_id, generation, RunState::Queued)?;
        if let Err(error) = self.launch(parent, child, None, generation) {
            self.shared
                .registry
                .worker_state(run_id, generation, RunState::RecoveryRequired)?;
            return Err(error);
        }
        self.shared
            .registry
            .wait(&parent.identity, run_id, Duration::from_secs(30))
            .await
    }
    /// Parent completion must await this, just like cancellation. Fences future
    /// spawn, cancels all descendants and awaits process/resource acknowledgments.
    pub async fn finish_parent(&self, parent: &RunIdentity) -> Result<()> {
        if self.shared.registry.root(parent)? != self.budget.root {
            return Err(conflict("wrong parent root"));
        }
        self.shared.registry.request_close(parent)?;
        close_descendants(self.shared.clone(), parent.clone()).await
    }
    /// Detach durable approval waits without closing their registry or leases.
    /// Active/recovery workers are cancelled and joined, never silently replayed.
    pub async fn suspend_pending(&self) -> Result<Vec<ChildSnapshot>> {
        let children = self.shared.registry.subtree(&self.budget.root)?;
        let mut detached = Vec::new();
        for child in children {
            let Ok(mut worker) = self.worker(&child.identity.run_id) else {
                continue;
            };
            if worker.done.borrow().is_some() {
                continue;
            }
            let (tx, rx) = oneshot::channel();
            worker
                .commands
                .send(Command::Suspend(tx))
                .await
                .map_err(|_| conflict("worker command channel closed"))?;
            if rx
                .await
                .map_err(|_| conflict("worker suspend not acknowledged"))?
                .is_ok()
            {
                loop {
                    if let Some(result) = worker.done.borrow().clone() {
                        result?;
                        break;
                    }
                    worker
                        .done
                        .changed()
                        .await
                        .map_err(|_| conflict("worker exited without acknowledgment"))?;
                }
                self.shared
                    .workers
                    .lock()
                    .map_err(|_| storage())?
                    .remove(&child.identity.run_id);
                detached.push(self.shared.registry.get(&child.identity.run_id)?);
            } else {
                close_tree(self.shared.clone(), child).await?;
            }
        }
        Ok(detached)
    }
    pub async fn shutdown(&self) -> Result<()> {
        self.finish_parent(&self.budget.root).await
    }
    pub async fn spawn_foreground(
        &self,
        parent: &ToolExecutionContext,
        child: ChildSnapshot,
        input: serde_json::Value,
        timeout: Duration,
    ) -> Result<ChildSnapshot> {
        let child = self.spawn(parent, child, input).await?;
        self.wait(&parent.identity, &child.identity.run_id, timeout)
            .await
    }
}

#[async_trait::async_trait]
impl SubagentRuntime for SubagentScheduler {
    async fn spawn(
        &self,
        parent: &ToolExecutionContext,
        child: ChildSnapshot,
        input: serde_json::Value,
    ) -> Result<ChildSnapshot> {
        if self.shared.registry.root(&parent.identity)? != self.budget.root {
            return Err(conflict("wrong budget root"));
        }
        if parent
            .deadline
            .is_some_and(|d| d <= tokio::time::Instant::now())
        {
            return Err(RuntimeError::new(
                ErrorKind::Deadline,
                "parent deadline expired",
            ));
        }
        let child = self.shared.registry.spawn(parent, child)?;
        let generation = self.shared.registry.claim(&child.identity.run_id, None)?;
        if let Err(error) = self.launch(parent, child.clone(), Some(input), generation) {
            self.shared.registry.worker_state(
                &child.identity.run_id,
                generation,
                RunState::Failed,
            )?;
            return Err(error);
        }
        Ok(child)
    }
    async fn wait(
        &self,
        parent: &RunIdentity,
        run_id: &str,
        timeout: Duration,
    ) -> Result<ChildSnapshot> {
        self.shared.registry.wait(parent, run_id, timeout).await
    }
    async fn list(&self, parent: &RunIdentity) -> Result<Vec<ChildSnapshot>> {
        self.shared.registry.list(parent)
    }
    async fn input(
        &self,
        parent: &RunIdentity,
        run_id: &str,
        request_id: &str,
        input: serde_json::Value,
    ) -> Result<()> {
        let child = self.shared.registry.owned(parent, run_id)?;
        if terminal(child.state) || request_id.is_empty() {
            return Err(conflict("child cannot accept input"));
        }
        let (tx, rx) = oneshot::channel();
        self.worker(run_id)?
            .commands
            .send(Command::Input(request_id.into(), input, tx))
            .await
            .map_err(|_| conflict("worker stopped"))?;
        rx.await.map_err(|_| conflict("worker stopped"))?
    }
    async fn close(&self, parent: &RunIdentity, run_id: &str) -> Result<()> {
        let child = self.shared.registry.owned(parent, run_id)?;
        close_tree(self.shared.clone(), child).await
    }
    async fn resume(
        &self,
        parent: &RunIdentity,
        run_id: &str,
        interrupt_id: &str,
        request_id: &str,
        approved: bool,
    ) -> Result<ChildSnapshot> {
        let child = self.shared.registry.owned(parent, run_id)?;
        if terminal(child.state) || interrupt_id.is_empty() || request_id.is_empty() {
            return Err(conflict("child cannot resume"));
        }
        let (tx, rx) = oneshot::channel();
        self.worker(run_id)?
            .commands
            .send(Command::Resume(
                interrupt_id.into(),
                request_id.into(),
                approved,
                tx,
            ))
            .await
            .map_err(|_| conflict("worker stopped"))?;
        rx.await.map_err(|_| conflict("worker stopped"))?
    }
    async fn reply(
        &self,
        parent: &RunIdentity,
        run_id: &str,
        reply: InteractionReply,
    ) -> Result<ChildSnapshot> {
        let child = self.shared.registry.owned(parent, run_id)?;
        if terminal(child.state)
            || reply.interrupt_id.is_empty()
            || reply.request_id.is_empty()
            || reply.tool_call_id.is_empty()
        {
            return Err(conflict("child cannot accept interaction reply"));
        }
        let (tx, rx) = oneshot::channel();
        self.worker(run_id)?
            .commands
            .send(Command::Reply(reply, tx))
            .await
            .map_err(|_| conflict("worker stopped"))?;
        rx.await.map_err(|_| conflict("worker stopped"))?
    }
}

fn was_released(shared: &Shared, child: &ChildSnapshot) -> Result<bool> {
    shared
        .registry
        .conn
        .lock()
        .map_err(|_| storage())?
        .query_row(
            "SELECT EXISTS(SELECT 1 FROM coding_child_releases WHERE run_id=?1)",
            [&child.identity.run_id],
            |r| r.get(0),
        )
        .map_err(|_| storage())
}
async fn release(shared: &Shared, child: &ChildSnapshot) -> Result<()> {
    let released = was_released(shared, child)?;
    if !released {
        shared.resources.release(child).await?;
        shared
            .registry
            .conn
            .lock()
            .map_err(|_| storage())?
            .execute(
                "INSERT OR IGNORE INTO coding_child_releases VALUES (?1)",
                [&child.identity.run_id],
            )
            .map_err(|_| storage())?;
    }
    Ok(())
}
fn close_tree(
    shared: Arc<Shared>,
    child: ChildSnapshot,
) -> std::pin::Pin<Box<dyn std::future::Future<Output = Result<()>> + Send>> {
    Box::pin(async move {
        shared.registry.request_close(&child.identity)?;
        let worker = shared
            .workers
            .lock()
            .map_err(|_| storage())?
            .get(&child.identity.run_id)
            .cloned();
        if let Some(mut worker) = worker {
            worker.cancel.cancel();
            loop {
                if let Some(result) = worker.done.borrow().clone() {
                    return result;
                }
                worker.done.changed().await.map_err(|_| {
                    RuntimeError::new(
                        ErrorKind::RecoveryRequired,
                        "worker exited without acknowledgment",
                    )
                })?;
            }
        }
        if terminal(child.state) {
            close_descendants(shared.clone(), child.identity.clone()).await?;
            return release(&shared, &child).await;
        }
        Err(RuntimeError::new(
            ErrorKind::RecoveryRequired,
            "reattach child before closing its processes",
        ))
    })
}
fn close_descendants(
    shared: Arc<Shared>,
    parent: RunIdentity,
) -> std::pin::Pin<Box<dyn std::future::Future<Output = Result<()>> + Send>> {
    Box::pin(async move {
        shared.registry.fence(&parent)?;
        let children = shared.registry.subtree(&parent)?;
        // Signal the whole tree before waiting on any single worker.
        {
            let workers = shared.workers.lock().map_err(|_| storage())?;
            for child in &children {
                if let Some(w) = workers.get(&child.identity.run_id) {
                    w.cancel.cancel();
                }
            }
        }
        let mut error = None;
        for child in children {
            if let Err(e) = close_tree(shared.clone(), child).await {
                error = Some(e);
            }
        }
        error.map_or(Ok(()), Err)
    })
}

// Input remains responsive during model/tool execution. Resume cannot concurrently
// advance a running child; only input is permitted until a durable pause.
async fn drive_with_input(
    runtime: &dyn AgentRuntime,
    identity: &RunIdentity,
    operation: impl std::future::Future<Output = Result<ExecutionSnapshot>>,
    commands: &mut mpsc::Receiver<Command>,
) -> Result<ExecutionSnapshot> {
    tokio::pin!(operation);
    loop {
        tokio::select! {
            result = &mut operation => return result,
            command = commands.recv() => match command {
                Some(Command::Input(request,input,reply)) => { let _ = reply.send(runtime.input(identity,&request,input).await); }
                Some(Command::Suspend(reply)) => { let _ = reply.send(Err(conflict("child is already advancing"))); }
                Some(Command::Resume(_,_,_,reply)) => { let _ = reply.send(Err(conflict("child is already advancing"))); }
                Some(Command::Reply(_,reply)) => { let _ = reply.send(Err(conflict("child is already advancing"))); }
                None => return Err(conflict("worker command channel closed")),
            }
        }
    }
}

async fn supervise(
    shared: Arc<Shared>,
    runtime: Arc<dyn AgentRuntime>,
    ctx: ToolExecutionContext,
    parent_cancel: Cancellation,
    child: ChildSnapshot,
    input: Option<serde_json::Value>,
    mut commands: mpsc::Receiver<Command>,
    generation: u64,
) -> Result<()> {
    let run_id = &child.identity.run_id;
    let mut final_reply = None;
    let mut suspended = false;
    // Cancellation stays live while waiting for input, not only during start.
    let execution = async {
        let mut snapshot = if let Some(input) = input {
            shared.resources.retain(&child).await?;
            shared
                .registry
                .worker_state(run_id, generation, RunState::Running)?;
            drive_with_input(
                runtime.as_ref(),
                &child.identity,
                runtime.start(child.identity.clone(), input),
                &mut commands,
            )
            .await?
        } else {
            let mut saved = runtime.snapshot(&child.identity).await?;
            if !terminal(saved.state) {
                if was_released(&shared, &child)? {
                    return Err(conflict("nonterminal runtime references a released lease"));
                }
                shared.resources.retain(&child).await?;
            }
            // In-process futures are not recoverable. Never silently restart.
            if matches!(saved.state, RunState::Running | RunState::Queued) {
                saved.state = RunState::RecoveryRequired;
            }
            saved
        };
        loop {
            if snapshot.identity != child.identity
                || snapshot.workspace != child.workspace
                || !snapshot.allowed_tools.is_subset(&child.allowed_tools)
            {
                return Err(conflict("runtime changed child binding"));
            }
            if terminal(snapshot.state) {
                return Ok(snapshot);
            }
            if matches!(snapshot.state, RunState::Running | RunState::Queued) {
                snapshot.state = RunState::RecoveryRequired;
            }
            shared.registry.worker_snapshot(generation, &snapshot)?;
            match commands.recv().await {
                Some(Command::Suspend(reply)) => {
                    if snapshot.state == RunState::WaitingInput && snapshot.in_flight.is_none() {
                        shared.registry.worker_snapshot(generation, &snapshot)?;
                        suspended = true;
                        let _ = reply.send(Ok(()));
                        return Ok(snapshot);
                    }
                    let _ = reply.send(Err(conflict("child is not durably paused")));
                }
                Some(Command::Input(request, input, reply)) => {
                    let result = runtime.input(&child.identity, &request, input).await;
                    let _ = reply.send(result);
                }
                Some(Command::Resume(interrupt, request, approved, reply)) => {
                    match drive_with_input(
                        runtime.as_ref(),
                        &child.identity,
                        runtime.resume(&child.identity, &interrupt, &request, approved),
                        &mut commands,
                    )
                    .await
                    {
                        Ok(next) => {
                            snapshot = next;
                            if terminal(snapshot.state) {
                                final_reply = Some(reply);
                                continue;
                            }
                            let result = shared
                                .registry
                                .worker_snapshot(generation, &snapshot)
                                .and_then(|()| shared.registry.get(run_id));
                            let _ = reply.send(result);
                        }
                        Err(error) => {
                            let _ = reply.send(Err(error));
                        }
                    }
                }
                Some(Command::Reply(interaction, reply)) => {
                    match drive_with_input(
                        runtime.as_ref(),
                        &child.identity,
                        runtime.reply(&child.identity, interaction),
                        &mut commands,
                    )
                    .await
                    {
                        Ok(next) => {
                            snapshot = next;
                            if terminal(snapshot.state) {
                                final_reply = Some(reply);
                                continue;
                            }
                            let result = shared
                                .registry
                                .worker_snapshot(generation, &snapshot)
                                .and_then(|()| shared.registry.get(run_id));
                            let _ = reply.send(result);
                        }
                        Err(error) => {
                            let _ = reply.send(Err(error));
                        }
                    }
                }
                None => return Err(conflict("worker command channel closed")),
            }
        }
    };
    let deadline = async {
        match ctx.deadline {
            Some(d) => tokio::time::sleep_until(d).await,
            None => std::future::pending().await,
        }
    };
    let result: Result<ExecutionSnapshot> = tokio::select! {
        biased;
        _ = ctx.cancel.cancelled() => Err(RuntimeError::new(ErrorKind::Cancelled,"child closed")),
        _ = parent_cancel.cancelled() => Err(RuntimeError::new(ErrorKind::Cancelled,"parent cancelled")),
        _ = deadline => Err(RuntimeError::new(ErrorKind::Deadline,"child deadline expired")),
        result = execution => result,
    };
    if suspended {
        // No operation future is alive. Keep the checkpoint, interrupt and lease.
        return Ok(());
    }
    // Finalization is outside select: cancellation cannot skip process joins.
    let finished = async {
        let descendants = close_descendants(shared.clone(), child.identity.clone()).await;
        if let Err(error) = &result {
            if matches!(error.kind, ErrorKind::Cancelled | ErrorKind::Deadline) {
                shared.registry.request_close(&child.identity)?;
            }
            ctx.cancel.cancel();
            if let Err(cancel_error) = runtime.cancel(&child.identity).await {
                // A freshly admitted child can be cancelled before `start`
                // has committed its first runtime snapshot. In that case
                // NotFound means there is no runtime state or process to
                // cancel, so normal resource release is still safe. Other
                // cancellation failures remain recovery errors.
                if cancel_error.kind != ErrorKind::NotFound {
                    shared
                        .registry
                        .worker_state(run_id, generation, RunState::RecoveryRequired)?;
                    return Err(cancel_error);
                }
            }
            if !matches!(error.kind, ErrorKind::Cancelled | ErrorKind::Deadline) {
                shared
                    .registry
                    .worker_state(run_id, generation, RunState::RecoveryRequired)?;
                return Err(error.clone());
            }
        }
        if let Err(error) = descendants {
            shared
                .registry
                .worker_state(run_id, generation, RunState::RecoveryRequired)?;
            return Err(error);
        }
        // All children/processes have stopped; releasing only drops references.
        // Keep registry nonterminal until release succeeds so wait is truthful.
        if let Err(error) = release(&shared, &child).await {
            shared
                .registry
                .worker_state(run_id, generation, RunState::RecoveryRequired)?;
            return Err(error);
        }
        match &result {
            Ok(snapshot) => {
                if let Err(error) = shared.registry.worker_snapshot(generation, snapshot) {
                    let _ = shared.registry.worker_state(
                        run_id,
                        generation,
                        RunState::RecoveryRequired,
                    );
                    return Err(error);
                }
            }
            Err(_) => shared
                .registry
                .worker_state(run_id, generation, RunState::Cancelled)?,
        }
        Ok(())
    }
    .await;
    if let Some(reply) = final_reply {
        let response = finished.clone().and_then(|()| shared.registry.get(run_id));
        let _ = reply.send(response);
    }
    finished
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn takeover_cas_and_generation_fence_obsolete_workers() {
        let registry = SubagentRegistry::open(":memory:", 1, 3).unwrap();
        assert_eq!(registry.claim("child", None).unwrap(), 1);
        assert!(registry.claim("child", None).is_err());
        assert_eq!(registry.claim("child", Some(Some(1))).unwrap(), 2);
        assert!(registry.claim("child", Some(Some(1))).is_err());
        assert_eq!(
            registry
                .mutate_owned("child", Some(1), |_| Ok(()))
                .unwrap_err()
                .kind,
            ErrorKind::Conflict
        );
        assert_eq!(
            registry
                .mutate_owned("child", Some(0), |_| Ok(()))
                .unwrap_err()
                .kind,
            ErrorKind::Conflict
        );
    }
}
