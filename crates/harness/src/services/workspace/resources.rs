use super::*;
use crate::{
    services::lsp::LspService,
    services::worktree::WorktreeService,
    subagents::{ChildResources, ChildSnapshot},
    tools::process::ProcessService,
};
use async_trait::async_trait;
#[derive(Clone)]
pub struct WorkspaceResources {
    pub workspace: WorkspaceService,
    pub process: ProcessService,
    pub lsp: LspService,
    pub worktrees: WorktreeService,
    parents: Arc<Mutex<BTreeMap<String, ToolExecutionContext>>>,
    retained: Arc<Mutex<BTreeMap<String, WorkspaceBinding>>>,
    quiesced: Arc<Mutex<std::collections::BTreeSet<String>>>,
    stopped_workers: Arc<Mutex<BTreeMap<String, String>>>,
}
impl WorkspaceResources {
    pub fn new(
        workspace: WorkspaceService,
        process: ProcessService,
        lsp: LspService,
        worktrees: WorktreeService,
    ) -> Self {
        Self {
            workspace,
            process,
            lsp,
            worktrees,
            parents: Arc::new(Mutex::new(BTreeMap::new())),
            retained: Arc::new(Mutex::new(BTreeMap::new())),
            quiesced: Arc::new(Mutex::new(std::collections::BTreeSet::new())),
            stopped_workers: Arc::new(Mutex::new(BTreeMap::new())),
        }
    }
    pub fn register_parent(&self, ctx: ToolExecutionContext) -> Result<()> {
        self.workspace.snapshot(&ctx)?;
        self.parents.lock().unwrap().insert(key(&ctx.identity), ctx);
        Ok(())
    }
    /// Trusted host assertion, after stopping/joining the old runtime worker.
    /// Process ownership alone cannot prove a model/agent worker has stopped.
    pub fn confirm_worker_stopped(&self, identity: &RunIdentity, evidence: &str) -> Result<()> {
        if evidence.trim().is_empty() {
            return Err(error(
                ErrorKind::InvalidInput,
                "worker shutdown evidence required",
            ));
        }
        self.stopped_workers
            .lock()
            .unwrap()
            .insert(key(identity), evidence.into());
        Ok(())
    }
    /// Restore a lease after the host has verified a clean durable detach.
    /// This is a trusted host assertion, never inferred from a stale PID or TTL.
    pub async fn restore_detached(&self, child: &ChildSnapshot, evidence: &str) -> Result<()> {
        if child.state != RunState::WaitingInput
            || child.pending.is_none()
            || evidence.trim().is_empty()
        {
            return Err(error(
                ErrorKind::RecoveryRequired,
                "durable detach evidence required",
            ));
        }
        self.retain(child).await?;
        self.confirm_worker_stopped(&child.identity, evidence)?;
        self.quiesce(child).await
    }
    fn parent(&self, child: &ChildSnapshot) -> Result<ToolExecutionContext> {
        self.parents
            .lock()
            .unwrap()
            .get(&key(&child.parent))
            .cloned()
            .ok_or_else(|| error(ErrorKind::NotFound, "child resource parent not registered"))
    }
}
#[async_trait]
impl ChildResources for WorkspaceResources {
    async fn retain(&self, child: &ChildSnapshot) -> Result<()> {
        let parent = self.parent(child)?;
        let parent_workspace = self.workspace.snapshot(&parent)?;
        if child.identity.parent_run_id.as_deref() != Some(&parent.identity.run_id)
            || !child.allowed_tools.is_subset(&parent.allowed_tools)
            || child.workspace.backend != parent.workspace.backend
            || child.workspace.project_id != parent.workspace.project_id
            || child.workspace.repo_id != parent.workspace.repo_id
            || child.workspace.data_dir != parent.workspace.data_dir
            || child.workspace.temp_dir != parent.workspace.temp_dir
        {
            return Err(error(
                ErrorKind::Conflict,
                "child resource ownership mismatch",
            ));
        }
        if let Some(id) = &child.lease_id {
            self.worktrees
                .retain(&parent, id, &child.identity, &child.workspace)?;
        } else if child.workspace.root != parent.workspace.root {
            return Err(error(
                ErrorKind::Conflict,
                "isolated child workspace needs a lease",
            ));
        }
        self.workspace.bind(
            &child.identity,
            child.workspace.clone(),
            parent_workspace.additional_roots,
        )?;
        if self.quiesced.lock().unwrap().remove(&key(&child.identity)) {
            self.process.reopen_after_quiesce(&child.identity)?;
            self.stopped_workers
                .lock()
                .unwrap()
                .remove(&key(&child.identity));
        }
        self.retained
            .lock()
            .unwrap()
            .insert(key(&child.identity), child.workspace.clone());
        Ok(())
    }
    async fn release(&self, child: &ChildSnapshot) -> Result<()> {
        self.process.quiesce(&child.identity).await?;
        self.lsp.quiesce(&child.identity).await?;
        if let Some(id) = &child.lease_id {
            self.worktrees
                .release(&self.parent(child)?, id, &child.identity)
                .await?;
        }
        self.retained.lock().unwrap().remove(&key(&child.identity));
        self.quiesced.lock().unwrap().remove(&key(&child.identity));
        Ok(())
    }
    async fn quiesce(&self, child: &ChildSnapshot) -> Result<()> {
        if !self
            .stopped_workers
            .lock()
            .unwrap()
            .contains_key(&key(&child.identity))
        {
            return Err(error(
                ErrorKind::RecoveryRequired,
                "host must confirm old runtime worker shutdown before resource recovery",
            ));
        }
        if self.retained.lock().unwrap().get(&key(&child.identity)) != Some(&child.workspace) {
            return Err(error(ErrorKind::RecoveryRequired,"previous worker is not owned by this host instance; external identity verification required"));
        }
        self.process.quiesce(&child.identity).await?;
        self.lsp.quiesce(&child.identity).await?;
        self.quiesced.lock().unwrap().insert(key(&child.identity));
        Ok(())
    }
}
