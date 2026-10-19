//! Durable leases. Recovery never treats a stored PID or expired lease as proof of quiescence.
use crate::{
    runtime::*,
    services::git::GitService,
    services::workspace::{error, repository},
    tools::files::FileLock,
};
use rusqlite::{params, OptionalExtension};
use serde::{Deserialize, Serialize};
use std::{
    path::{Path, PathBuf},
    sync::{Arc, Mutex},
};
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct WorktreeLease {
    pub id: String,
    pub owner: RunIdentity,
    pub repository: String,
    pub path: PathBuf,
    pub state: String,
    pub references: Vec<RunIdentity>,
    pub commit: String,
    pub branch: Option<String>,
}
#[derive(Clone)]
pub struct WorktreeService {
    pub git: GitService,
    db: Arc<Mutex<rusqlite::Connection>>,
}
impl WorktreeService {
    pub fn open(git: GitService, path: &Path) -> Result<Self> {
        let db = rusqlite::Connection::open(path)
            .map_err(|_| error(ErrorKind::Storage, "lease database unavailable"))?;
        db.busy_timeout(std::time::Duration::from_secs(5))
            .map_err(|_| error(ErrorKind::Storage, "lease timeout setup failed"))?;
        db.execute_batch("PRAGMA journal_mode=WAL; CREATE TABLE IF NOT EXISTS workspace_leases(id TEXT PRIMARY KEY,path TEXT UNIQUE,data TEXT NOT NULL);").map_err(|_|error(ErrorKind::Storage,"lease schema failed"))?;
        Ok(Self {
            git,
            db: Arc::new(Mutex::new(db)),
        })
    }
    fn save(&self, l: &WorktreeLease) -> Result<()> {
        self.db.lock().unwrap().execute("INSERT INTO workspace_leases(id,path,data) VALUES(?1,?2,?3) ON CONFLICT(id) DO UPDATE SET data=excluded.data",params![l.id,l.path.to_string_lossy(),serde_json::to_string(l).unwrap()]).map_err(|_|error(ErrorKind::Conflict,"lease persistence conflict"))?;
        Ok(())
    }
    pub fn get(&self, id: &str) -> Result<WorktreeLease> {
        let data: Option<String> = self
            .db
            .lock()
            .unwrap()
            .query_row("SELECT data FROM workspace_leases WHERE id=?1", [id], |r| {
                r.get(0)
            })
            .optional()
            .map_err(|_| error(ErrorKind::Storage, "lease lookup failed"))?;
        serde_json::from_str(
            &data.ok_or_else(|| error(ErrorKind::NotFound, "unknown worktree lease"))?,
        )
        .map_err(|_| error(ErrorKind::Storage, "invalid lease record"))
    }
    fn lock(&self, ctx: &ToolExecutionContext) -> Result<FileLock> {
        self.git.process.workspace.snapshot(ctx)?;
        let common = repository(&ctx.workspace.root)?
            .ok_or_else(|| error(ErrorKind::InvalidInput, "repository required"))?
            .0;
        FileLock::acquire(&common.join("jiuwen-worktree.lock"))
    }
    pub async fn create(
        &self,
        ctx: &ToolExecutionContext,
        path: &Path,
        commit: &str,
    ) -> Result<WorktreeLease> {
        self.create_branch(ctx, path, commit, None).await
    }
    pub async fn create_branch(
        &self,
        ctx: &ToolExecutionContext,
        path: &Path,
        commit: &str,
        branch: Option<&str>,
    ) -> Result<WorktreeLease> {
        self.git.process.workspace.snapshot(ctx)?;
        if !ctx.allowed_tools.contains("worktree_create") {
            return Err(error(
                ErrorKind::InvalidInput,
                "worktree mutation not authorized",
            ));
        }
        if commit.is_empty() || commit.len() > 64 || !commit.bytes().all(|b| b.is_ascii_hexdigit())
        {
            return Err(error(
                ErrorKind::InvalidInput,
                "worktree requires a resolved commit id",
            ));
        }
        let path = self.git.process.workspace.resolve(ctx, path, true)?;
        if path.exists() {
            return Err(error(ErrorKind::Conflict, "worktree target already exists"));
        }
        let _lock = self.lock(ctx)?;
        let mut l = WorktreeLease {
            id: uuid::Uuid::new_v4().to_string(),
            owner: ctx.identity.clone(),
            repository: ctx.workspace.repo_id.clone().unwrap(),
            path: path.clone(),
            state: "creating".into(),
            references: vec![],
            commit: commit.into(),
            branch: branch.map(str::to_owned),
        };
        if let Some(branch) = branch {
            self.git
                .required(
                    ctx,
                    vec!["check-ref-format".into(), "--branch".into(), branch.into()],
                )
                .await?;
        }
        let mut args = vec!["worktree".into(), "add".into()];
        if let Some(branch) = branch {
            args.extend(["-b".into(), branch.into()]);
        } else {
            args.push("--detach".into());
        }
        args.extend(["--".into(), path.to_string_lossy().into(), commit.into()]);
        self.save(&l)?; // Intent survives a crash between Git creation and activation.
        if self.git.required(ctx, args).await.is_err() {
            l.state = "recovery_required".into();
            self.save(&l)?;
            return Err(error(
                ErrorKind::RecoveryRequired,
                "worktree creation requires reconciliation",
            ));
        }
        l.state = "ready".into();
        self.save(&l)?;
        Ok(l)
    }
    pub fn enter(
        &self,
        ctx: &ToolExecutionContext,
        id: &str,
        child: &RunIdentity,
    ) -> Result<WorkspaceBinding> {
        let lease = self.get(id)?;
        let binding = self.git.process.workspace.open(
            ctx.workspace.project_id.clone(),
            &lease.path,
            &ctx.workspace.data_dir,
            &ctx.workspace.temp_dir,
            ctx.workspace.backend.clone(),
        )?;
        self.retain(ctx, id, child, &binding)?;
        self.git
            .process
            .workspace
            .bind(child, binding.clone(), vec![])?;
        Ok(binding)
    }
    pub fn retain(
        &self,
        ctx: &ToolExecutionContext,
        id: &str,
        child: &RunIdentity,
        binding: &WorkspaceBinding,
    ) -> Result<WorktreeLease> {
        let _lock = self.lock(ctx)?;
        let mut l = self.get(id)?;
        if l.owner != ctx.identity
            || l.repository != binding.repo_id.clone().unwrap_or_default()
            || l.path != binding.root
            || l.state != "ready"
        {
            return Err(error(
                ErrorKind::Conflict,
                "worktree lease ownership/binding mismatch",
            ));
        }
        self.git.process.workspace.validate(binding)?;
        if !l.references.contains(child) {
            l.references.push(child.clone());
            self.save(&l)?;
        }
        Ok(l)
    }
    pub async fn release(
        &self,
        ctx: &ToolExecutionContext,
        id: &str,
        child: &RunIdentity,
    ) -> Result<WorktreeLease> {
        self.git.process.quiesce(child).await?;
        let _lock = self.lock(ctx)?;
        let mut l = self.get(id)?;
        if l.owner != ctx.identity {
            return Err(error(ErrorKind::Conflict, "worktree owner mismatch"));
        }
        l.references.retain(|r| r != child);
        self.save(&l)?;
        Ok(l)
    }
    pub fn recover(&self, ctx: &ToolExecutionContext, id: &str) -> Result<WorktreeLease> {
        let _lock = self.lock(ctx)?;
        let mut l = self.get(id)?;
        if l.owner != ctx.identity {
            return Err(error(ErrorKind::Conflict, "worktree owner mismatch"));
        }
        if l.state == "removed" && !l.path.exists() {
            return Ok(l);
        }
        l.state = match repository(&l.path) {
            Ok(Some((_, repo, _))) if repo == l.repository => {
                if l.references.is_empty() {
                    "ready"
                } else {
                    "recovery_required"
                }
            }
            _ => "recovery_required",
        }
        .into();
        self.save(&l)?;
        Ok(l)
    }
    /// Explicit deletion only. Reject dirty trees, active references, and commits absent from the parent HEAD.
    pub async fn remove(&self, ctx: &ToolExecutionContext, id: &str) -> Result<()> {
        if !ctx.allowed_tools.contains("worktree_remove") {
            return Err(error(
                ErrorKind::InvalidInput,
                "worktree removal not authorized",
            ));
        }
        let _lock = self.lock(ctx)?;
        let mut l = self.get(id)?;
        if l.owner == ctx.identity && l.state == "removed" && !l.path.exists() {
            return Ok(());
        }
        if l.owner != ctx.identity || !l.references.is_empty() || l.state != "ready" {
            return Err(error(ErrorKind::Conflict, "worktree is owned or not ready"));
        }
        let b = self.git.process.workspace.open(
            ctx.workspace.project_id.clone(),
            &l.path,
            &ctx.workspace.data_dir,
            &ctx.workspace.temp_dir,
            ctx.workspace.backend.clone(),
        )?;
        let mut child = ctx.clone();
        child.identity.run_id = format!("{}:remove:{}", ctx.identity.run_id, id);
        child.workspace = b;
        self.git
            .process
            .workspace
            .bind(&child.identity, child.workspace.clone(), vec![])?;
        let status = self.git.status(&child).await?;
        if !status.entries.is_empty() {
            return Err(error(
                ErrorKind::Conflict,
                "dirty/untracked worktree preserved",
            ));
        }
        let head = status
            .head
            .ok_or_else(|| error(ErrorKind::Conflict, "unborn worktree preserved"))?;
        let reachable = self
            .git
            .command(
                ctx,
                vec![
                    "merge-base".into(),
                    "--is-ancestor".into(),
                    head,
                    "HEAD".into(),
                ],
            )
            .await?;
        if !matches!(
            reachable.status,
            crate::tools::process::ProcessStatus::Exited(0)
        ) {
            return Err(error(ErrorKind::Conflict, "unmerged worktree preserved"));
        }
        self.git
            .required(
                ctx,
                vec![
                    "worktree".into(),
                    "remove".into(),
                    "--".into(),
                    l.path.to_string_lossy().into(),
                ],
            )
            .await?;
        l.state = "removed".into();
        self.save(&l)
    }
}
