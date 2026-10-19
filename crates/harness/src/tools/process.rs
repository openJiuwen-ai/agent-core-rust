//! Supervised bounded process execution. Unix process groups are cooperative containment.
use super::artifact::{self, ArtifactRef};
use crate::{
    runtime::*,
    services::workspace::{error, io, key, WorkspaceService},
};
use serde::{Deserialize, Serialize};
use std::{
    collections::{BTreeMap, BTreeSet},
    path::PathBuf,
    process::Stdio,
    sync::{Arc, Mutex},
    time::Duration,
};
use tokio::{
    io::{AsyncRead, AsyncReadExt},
    process::Command,
    sync::{mpsc, watch, Semaphore},
};
#[derive(Clone, Debug)]
pub struct ProcessRequest {
    pub program: PathBuf,
    pub args: Vec<String>,
    pub cwd: PathBuf,
    /// Explicit environment only; callers must consciously allow inheritance.
    pub env: BTreeMap<String, String>,
    pub max_output: usize,
    pub max_artifact: usize,
    pub timeout: Duration,
}
impl ProcessRequest {
    pub fn argv(program: impl Into<PathBuf>, args: Vec<String>, cwd: PathBuf) -> Self {
        Self {
            program: program.into(),
            args,
            cwd,
            env: BTreeMap::from([
                ("PATH".into(), "/usr/bin:/bin".into()),
                ("LANG".into(), "C.UTF-8".into()),
            ]),
            max_output: 64 * 1024,
            max_artifact: 8 * 1024 * 1024,
            timeout: Duration::from_secs(30),
        }
    }
}
#[derive(Clone, Debug, Serialize, Deserialize)]
pub enum ProcessStatus {
    Exited(i32),
    Signalled,
    Cancelled,
    TimedOut,
    OutputLimit,
    SpawnFailed,
}
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct OutputChunk {
    pub execution_id: String,
    pub owner: RunIdentity,
    pub workspace_root: PathBuf,
    pub stream: String,
    pub bytes: Vec<u8>,
}
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct ProcessResult {
    pub execution_id: String,
    pub owner: RunIdentity,
    pub pid: Option<u32>,
    pub status: ProcessStatus,
    pub stdout: Vec<u8>,
    pub stderr: Vec<u8>,
    pub truncated: bool,
    pub dropped_events: u64,
    pub artifact: Option<ArtifactRef>,
    pub elapsed_ms: u64,
}
struct Active {
    cancel: Cancellation,
    done: watch::Receiver<bool>,
}
#[derive(Default)]
struct Registry {
    active: BTreeMap<String, BTreeMap<String, Active>>,
    closed: BTreeSet<String>,
}
#[derive(Clone)]
pub struct ProcessService {
    pub workspace: WorkspaceService,
    registry: Arc<Mutex<Registry>>,
    slots: Arc<Semaphore>,
}
struct CancelOnDrop(Cancellation);
impl Drop for CancelOnDrop {
    fn drop(&mut self) {
        self.0.cancel();
    }
}
pub(crate) struct ProcessGroup(std::sync::atomic::AtomicU32);
impl ProcessGroup {
    pub(crate) fn new(pid: u32) -> Self {
        Self(std::sync::atomic::AtomicU32::new(pid))
    }
    pub(crate) fn id(&self) -> u32 {
        self.0.load(std::sync::atomic::Ordering::SeqCst)
    }
    pub(crate) fn kill(&self) {
        // Signal once only. A retained closed handle must never kill a recycled PID/PGID.
        let pid = self.0.swap(0, std::sync::atomic::Ordering::SeqCst);
        #[cfg(unix)]
        if pid != 0 {
            unsafe {
                libc::kill(-(pid as i32), libc::SIGKILL);
            }
        }
    }
}
impl Drop for ProcessGroup {
    fn drop(&mut self) {
        self.kill();
    }
}
pub(crate) fn grouped(command: &mut Command) -> Result<()> {
    #[cfg(unix)]
    {
        command.process_group(0);
        Ok(())
    }
    #[cfg(not(unix))]
    {
        let _ = command;
        Err(error(
            ErrorKind::Unsupported,
            "process-tree backend is available only on Unix",
        ))
    }
}
async fn pump(
    mut reader: impl AsyncRead + Unpin,
    stream: &'static str,
    tx: mpsc::Sender<OutputChunk>,
    owner: RunIdentity,
    workspace_root: PathBuf,
    execution_id: String,
) -> std::io::Result<()> {
    let mut bytes = vec![0; 8192];
    loop {
        let n = reader.read(&mut bytes).await?;
        if n == 0 {
            return Ok(());
        }
        if tx
            .send(OutputChunk {
                execution_id: execution_id.clone(),
                owner: owner.clone(),
                workspace_root: workspace_root.clone(),
                stream: stream.into(),
                bytes: bytes[..n].to_vec(),
            })
            .await
            .is_err()
        {
            return Ok(());
        }
    }
}
impl ProcessService {
    pub fn new(workspace: WorkspaceService, parallel: usize) -> Result<Self> {
        if parallel == 0 {
            return Err(error(
                ErrorKind::InvalidInput,
                "process concurrency must be positive",
            ));
        }
        Ok(Self {
            workspace,
            registry: Arc::new(Mutex::new(Registry::default())),
            slots: Arc::new(Semaphore::new(parallel)),
        })
    }
    pub async fn run(
        &self,
        ctx: &ToolExecutionContext,
        request: ProcessRequest,
        events: Option<mpsc::Sender<OutputChunk>>,
    ) -> Result<ProcessResult> {
        self.run_observed(ctx, request, events, None).await
    }
    pub async fn run_observed(
        &self,
        ctx: &ToolExecutionContext,
        request: ProcessRequest,
        events: Option<mpsc::Sender<OutputChunk>>,
        observer: Option<Arc<dyn Fn(&OutputChunk) -> bool + Send + Sync>>,
    ) -> Result<ProcessResult> {
        self.workspace.snapshot(ctx)?;
        let cwd = self.workspace.resolve(ctx, &request.cwd, false)?;
        if !cwd.is_dir()
            || !request.program.is_absolute()
            || request.max_output == 0
            || request.max_output > 8 * 1024 * 1024
            || request.max_artifact > 64 * 1024 * 1024
            || request.timeout.is_zero()
        {
            return Err(error(
                ErrorKind::InvalidInput,
                "invalid process configuration",
            ));
        }
        let deadline = tokio::time::Instant::now()
            .checked_add(request.timeout)
            .ok_or_else(|| error(ErrorKind::InvalidInput, "invalid process timeout"))?;
        let deadline = ctx.deadline.map_or(deadline, |d| d.min(deadline));
        let id = uuid::Uuid::new_v4().to_string();
        let run = key(&ctx.identity);
        let cancel = Cancellation::default();
        let guard = CancelOnDrop(cancel.clone());
        let (done, rx) = watch::channel(false);
        {
            let mut registry = self.registry.lock().unwrap();
            if registry.closed.contains(&run) {
                return Err(error(ErrorKind::Cancelled, "run processes are quiesced"));
            }
            registry.active.entry(run.clone()).or_default().insert(
                id.clone(),
                Active {
                    cancel: cancel.clone(),
                    done: rx,
                },
            );
        }
        let service = self.clone();
        let ctx = ctx.clone();
        // Supervisor owns the child even when invoke's future is dropped by the runtime.
        let task = tokio::spawn(async move {
            let result = service
                .execute(&ctx, request, cwd, events, observer, &cancel, deadline, &id)
                .await;
            let mut registry = service.registry.lock().unwrap();
            if let Some(active) = registry.active.get_mut(&run) {
                active.remove(&id);
                if active.is_empty() {
                    registry.active.remove(&run);
                }
            }
            // Acknowledgement also guarantees recovery can reopen an empty registry.
            done.send_replace(true);
            result
        });
        let result = task
            .await
            .map_err(|_| error(ErrorKind::RecoveryRequired, "process supervisor failed"))?;
        drop(guard);
        result
    }
    async fn execute(
        &self,
        ctx: &ToolExecutionContext,
        request: ProcessRequest,
        cwd: PathBuf,
        events: Option<mpsc::Sender<OutputChunk>>,
        observer: Option<Arc<dyn Fn(&OutputChunk) -> bool + Send + Sync>>,
        cancel: &Cancellation,
        deadline: tokio::time::Instant,
        id: &str,
    ) -> Result<ProcessResult> {
        let start = std::time::Instant::now();
        let _permit = tokio::select! { biased;
            _ = ctx.cancel.cancelled() => return Err(error(ErrorKind::Cancelled,"cancelled before spawn")),
            _ = cancel.cancelled() => return Err(error(ErrorKind::Cancelled,"cancelled before spawn")),
            _ = tokio::time::sleep_until(deadline) => return Err(error(ErrorKind::Deadline,"process queue deadline")),
            p = self.slots.acquire() => p.map_err(|_| error(ErrorKind::Storage,"process service closed"))?,
        };
        self.workspace.snapshot(ctx)?;
        let (program, args) = self
            .workspace
            .command(ctx, &request.program, &request.args)?;
        let mut command = Command::new(&program);
        command
            .args(&args)
            .current_dir(cwd)
            .env_clear()
            .envs(&request.env)
            .stdin(Stdio::null())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .kill_on_drop(true);
        grouped(&mut command)?;
        let mut result = ProcessResult {
            execution_id: id.into(),
            owner: ctx.identity.clone(),
            pid: None,
            status: ProcessStatus::SpawnFailed,
            stdout: vec![],
            stderr: vec![],
            truncated: false,
            dropped_events: 0,
            artifact: None,
            elapsed_ms: 0,
        };
        let mut child = match command.spawn() {
            Ok(c) => c,
            Err(_) => return Ok(result),
        };
        let group = ProcessGroup::new(
            child
                .id()
                .ok_or_else(|| error(ErrorKind::RecoveryRequired, "missing process identity"))?,
        );
        result.pid = Some(group.id());
        // PID is evidence only, never a restart kill authority.
        let evidence = serde_json::json!({"execution_id":id,"owner":ctx.identity,"pid":group.id(),"started_at":artifact::now(),"recovery":"verify original worker and OS identity before cleanup"});
        if artifact::save(ctx, &serde_json::to_vec(&evidence).unwrap(), true).is_err() {
            group.kill();
            let _ = child.wait().await;
            return Err(error(
                ErrorKind::RecoveryRequired,
                "process started but execution receipt failed",
            ));
        }
        let (tx, mut rx) = mpsc::channel(8);
        let out = tokio::spawn(pump(
            child.stdout.take().unwrap(),
            "stdout",
            tx.clone(),
            ctx.identity.clone(),
            ctx.workspace.root.clone(),
            id.into(),
        ));
        let err = tokio::spawn(pump(
            child.stderr.take().unwrap(),
            "stderr",
            tx,
            ctx.identity.clone(),
            ctx.workspace.root.clone(),
            id.into(),
        ));
        let mut full = Vec::new();
        let mut exited = false;
        let mut eof = false;
        let mut drain_until = None;
        while !exited || !eof {
            if exited && drain_until.is_none() {
                drain_until = Some(tokio::time::Instant::now() + Duration::from_secs(2));
            }
            tokio::select! { biased;
                _ = tokio::time::sleep_until(drain_until.unwrap_or(deadline)), if exited && !eof => { out.abort(); err.abort(); let _=out.await; let _=err.await; return Err(error(ErrorKind::RecoveryRequired,"process exited but output pipes remain owned outside the process group")); }
                _ = ctx.cancel.cancelled(), if !exited => { group.kill(); child.wait().await.map_err(io)?; result.status = ProcessStatus::Cancelled; exited = true; }
                _ = cancel.cancelled(), if !exited => { group.kill(); child.wait().await.map_err(io)?; result.status = ProcessStatus::Cancelled; exited = true; }
                _ = tokio::time::sleep_until(deadline), if !exited => { group.kill(); child.wait().await.map_err(io)?; result.status = ProcessStatus::TimedOut; exited = true; }
                status = child.wait(), if !exited => { result.status = status.map_err(io)?.code().map_or(ProcessStatus::Signalled,ProcessStatus::Exited); exited = true; group.kill(); }
                chunk = rx.recv(), if !eof => match chunk {
                    None => eof = true,
                    Some(chunk) => {
                        if observer.as_ref().is_some_and(|f| !f(&chunk)) && !exited { group.kill(); child.wait().await.map_err(io)?; result.status = ProcessStatus::OutputLimit; result.truncated = true; exited = true; }
                        let remaining = request.max_output.saturating_sub(result.stdout.len()+result.stderr.len());
                        let n = remaining.min(chunk.bytes.len()); result.truncated |= n < chunk.bytes.len();
                        if chunk.stream == "stdout" { result.stdout.extend_from_slice(&chunk.bytes[..n]); } else { result.stderr.extend_from_slice(&chunk.bytes[..n]); }
                        let line = serde_json::to_vec(&chunk).unwrap();
                        if full.len()+line.len()+1 <= request.max_artifact { full.extend_from_slice(&line); full.push(b'\n'); } else { result.truncated = true; }
                        if let Some(tx) = &events { if tx.try_send(chunk).is_err() { result.dropped_events += 1; } }
                    }
                }
            }
        }
        out.await
            .map_err(|_| error(ErrorKind::Tool, "stdout reader failed"))?
            .map_err(io)?;
        err.await
            .map_err(|_| error(ErrorKind::Tool, "stderr reader failed"))?
            .map_err(io)?;
        result.artifact = Some(
            artifact::save(
                ctx,
                &full,
                !result.truncated && matches!(result.status, ProcessStatus::Exited(_)),
            )
            .map_err(|_| {
                error(
                    ErrorKind::RecoveryRequired,
                    "process completed but output receipt failed",
                )
            })?,
        );
        result.elapsed_ms = start.elapsed().as_millis() as u64;
        Ok(result)
    }
    /// Trusted host recovery only, after fencing the previous runtime worker.
    /// This cannot verify a different host's processes.
    pub fn reopen_after_quiesce(&self, identity: &RunIdentity) -> Result<()> {
        let mut registry = self.registry.lock().unwrap();
        let k = key(identity);
        if registry.active.get(&k).is_some_and(|a| !a.is_empty()) || !registry.closed.remove(&k) {
            return Err(error(ErrorKind::Conflict, "run is not locally quiesced"));
        }
        Ok(())
    }
    pub async fn quiesce(&self, identity: &RunIdentity) -> Result<()> {
        let active = {
            let mut r = self.registry.lock().unwrap();
            let k = key(identity);
            r.closed.insert(k.clone());
            r.active
                .get(&k)
                .map(|m| {
                    m.values()
                        .map(|a| {
                            a.cancel.cancel();
                            a.done.clone()
                        })
                        .collect::<Vec<_>>()
                })
                .unwrap_or_default()
        };
        for mut done in active {
            if !*done.borrow() {
                done.wait_for(|v| *v)
                    .await
                    .map_err(|_| error(ErrorKind::RecoveryRequired, "supervisor disappeared"))?;
            }
        }
        Ok(())
    }
}
