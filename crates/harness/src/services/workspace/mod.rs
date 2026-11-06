//! Immutable run bindings and cooperative filesystem boundaries (not an OS sandbox).
use crate::runtime::*;
use crate::security::SandboxPolicy;
use ring::digest::{digest, SHA256};
use serde::{Deserialize, Serialize};
use std::{
    collections::BTreeMap,
    fs,
    path::{Component, Path, PathBuf},
    sync::{Arc, Mutex},
};

pub(crate) fn error(kind: ErrorKind, message: &str) -> RuntimeError {
    RuntimeError::new(kind, message)
}
pub(crate) fn io(e: std::io::Error) -> RuntimeError {
    error(
        if e.kind() == std::io::ErrorKind::NotFound {
            ErrorKind::NotFound
        } else {
            ErrorKind::Storage
        },
        "filesystem operation failed",
    )
}

/// Flush a directory entry. Windows cannot `File::open` a directory for
/// `sync_all` (that returns access denied). File contents are already flushed
/// by the caller, and NTFS commits the directory entry with the file flush.
pub(crate) fn sync_directory(path: &Path) -> std::io::Result<()> {
    #[cfg(windows)]
    {
        let _ = path;
        Ok(())
    }
    #[cfg(not(windows))]
    {
        fs::File::open(path)?.sync_all()
    }
}
pub fn revision(bytes: &[u8]) -> String {
    digest(&SHA256, bytes)
        .as_ref()
        .iter()
        .map(|b| format!("{b:02x}"))
        .collect()
}
pub(crate) fn key(identity: &RunIdentity) -> String {
    serde_json::to_string(identity).expect("identity serializes")
}
pub fn check(ctx: &ToolExecutionContext) -> Result<()> {
    if ctx.cancel.is_cancelled() {
        return Err(error(ErrorKind::Cancelled, "operation cancelled"));
    }
    if ctx
        .deadline
        .is_some_and(|d| d <= tokio::time::Instant::now())
    {
        return Err(error(ErrorKind::Deadline, "deadline exceeded"));
    }
    if ctx.workspace.backend != ExecutionBackend::LocalControlled {
        return Err(error(
            ErrorKind::Unsupported,
            "backend requires a sandbox adapter; local fallback forbidden",
        ));
    }
    Ok(())
}
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct WorkspaceSnapshot {
    pub binding: WorkspaceBinding,
    pub additional_roots: Vec<PathBuf>,
    pub root_revision: String,
}
#[derive(Clone, Default)]
pub struct WorkspaceService {
    runs: Arc<Mutex<BTreeMap<String, WorkspaceSnapshot>>>,
    pub(crate) sandbox: Arc<Mutex<Option<SandboxPolicy>>>,
}

/// Resolve repository identity without running repository-controlled hooks or tools.
pub fn repository(root: &Path) -> Result<Option<(PathBuf, String, Option<String>)>> {
    let marker = root.join(".git");
    if !marker.exists() {
        return Ok(None);
    }
    let git_dir = if marker.is_dir() {
        marker
    } else {
        let text = fs::read_to_string(&marker).map_err(io)?;
        let target = text
            .trim()
            .strip_prefix("gitdir: ")
            .ok_or_else(|| error(ErrorKind::InvalidInput, "invalid gitdir file"))?;
        root.join(target)
    }
    .canonicalize()
    .map_err(io)?;
    let common = if git_dir.join("commondir").exists() {
        git_dir
            .join(
                fs::read_to_string(git_dir.join("commondir"))
                    .map_err(io)?
                    .trim(),
            )
            .canonicalize()
            .map_err(io)?
    } else {
        git_dir.clone()
    };
    let mut identity = common.to_string_lossy().as_bytes().to_vec();
    #[cfg(unix)]
    {
        use std::os::unix::fs::MetadataExt;
        let m = fs::metadata(&common).map_err(io)?;
        identity.extend_from_slice(&m.dev().to_le_bytes());
        identity.extend_from_slice(&m.ino().to_le_bytes());
    }
    let head = fs::read_to_string(git_dir.join("HEAD")).map_err(io)?;
    let branch = head
        .trim()
        .strip_prefix("ref: refs/heads/")
        .map(str::to_owned);
    Ok(Some((common, revision(&identity), branch)))
}
fn root_revision(path: &Path) -> Result<String> {
    let m = fs::metadata(path).map_err(io)?;
    #[cfg(unix)]
    {
        use std::os::unix::fs::MetadataExt;
        Ok(format!("{}:{}", m.dev(), m.ino()))
    }
    #[cfg(not(unix))]
    {
        Ok(format!("{:?}", m.created().map_err(io)?))
    }
}
impl WorkspaceService {
    /// Host configuration only. Data/temp directories must already exist outside the project.
    pub fn open(
        &self,
        project_id: String,
        cwd: &Path,
        data: &Path,
        temp: &Path,
        backend: ExecutionBackend,
    ) -> Result<WorkspaceBinding> {
        if project_id.trim().is_empty() || backend != ExecutionBackend::LocalControlled {
            return Err(error(
                ErrorKind::Unsupported,
                "explicit local backend and project identity required",
            ));
        }
        let cwd = cwd.canonicalize().map_err(io)?;
        if !cwd.is_dir() {
            return Err(error(ErrorKind::InvalidInput, "cwd must be a directory"));
        }
        let root = cwd
            .ancestors()
            .find(|p| p.join(".git").exists())
            .unwrap_or(&cwd)
            .to_path_buf();
        let data_dir = data.canonicalize().map_err(io)?;
        let temp_dir = temp.canonicalize().map_err(io)?;
        if !data_dir.is_dir()
            || !temp_dir.is_dir()
            || data_dir.starts_with(&root)
            || temp_dir.starts_with(&root)
            || root.starts_with(&data_dir)
            || root.starts_with(&temp_dir)
            || data_dir.starts_with(&temp_dir)
            || temp_dir.starts_with(&data_dir)
        {
            return Err(error(
                ErrorKind::InvalidInput,
                "project, data and temporary roots must be disjoint directories",
            ));
        }
        let repo = repository(&root)?;
        Ok(WorkspaceBinding {
            backend,
            project_id,
            repo_id: repo.as_ref().map(|r| r.1.clone()),
            worktree_id: repo
                .as_ref()
                .map(|_| revision(root.to_string_lossy().as_bytes())),
            root,
            cwd,
            data_dir,
            temp_dir,
            branch: repo.and_then(|r| r.2),
        })
    }
    pub fn bind(
        &self,
        identity: &RunIdentity,
        binding: WorkspaceBinding,
        roots: Vec<PathBuf>,
    ) -> Result<()> {
        if identity.session_id.is_empty()
            || identity.run_id.is_empty()
            || identity.agent_id.is_empty()
        {
            return Err(error(ErrorKind::InvalidInput, "empty run identity"));
        }
        self.validate(&binding)?;
        let roots = roots
            .into_iter()
            .map(|p| p.canonicalize().map_err(io))
            .collect::<Result<Vec<_>>>()?;
        if roots.iter().any(|p| {
            !p.is_dir()
                || p.starts_with(&binding.data_dir)
                || binding.data_dir.starts_with(p)
                || p.starts_with(&binding.temp_dir)
                || binding.temp_dir.starts_with(p)
        }) {
            return Err(error(
                ErrorKind::InvalidInput,
                "additional root exposes service data",
            ));
        }
        let mut runs = self
            .runs
            .lock()
            .map_err(|_| error(ErrorKind::Storage, "binding lock poisoned"))?;
        if let Some(old) = runs.get(&key(identity)) {
            if old.binding != binding || old.additional_roots != roots {
                return Err(error(ErrorKind::Conflict, "run binding is immutable"));
            }
        } else {
            let snapshot = WorkspaceSnapshot {
                root_revision: root_revision(&binding.root)?,
                binding,
                additional_roots: roots,
            };
            let directory = snapshot.binding.data_dir.join("workspace-bindings");
            fs::create_dir_all(&directory).map_err(io)?;
            let record = directory.join(revision(key(identity).as_bytes()));
            let bytes = serde_json::to_vec(&snapshot).unwrap();
            match fs::OpenOptions::new()
                .write(true)
                .create_new(true)
                .open(&record)
            {
                Ok(mut f) => {
                    use std::io::Write;
                    f.write_all(&bytes).map_err(io)?;
                    f.sync_all().map_err(io)?;
                }
                Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => {
                    if fs::read(&record).map_err(io)? != bytes {
                        return Err(error(
                            ErrorKind::Conflict,
                            "persisted run workspace identity changed",
                        ));
                    }
                }
                Err(e) => return Err(io(e)),
            }
            runs.insert(key(identity), snapshot);
        }
        Ok(())
    }
    pub fn validate(&self, b: &WorkspaceBinding) -> Result<()> {
        if b.backend != ExecutionBackend::LocalControlled {
            return Err(error(ErrorKind::Unsupported, "no local fallback"));
        }
        for p in [&b.root, &b.cwd, &b.data_dir, &b.temp_dir] {
            if p.canonicalize().map_err(io)? != *p || !p.is_dir() {
                return Err(error(
                    ErrorKind::Conflict,
                    "workspace path identity changed",
                ));
            }
        }
        let repo = repository(&b.root)?;
        if b.data_dir.starts_with(&b.root)
            || b.temp_dir.starts_with(&b.root)
            || b.root.starts_with(&b.data_dir)
            || b.root.starts_with(&b.temp_dir)
            || b.data_dir.starts_with(&b.temp_dir)
            || b.temp_dir.starts_with(&b.data_dir)
        {
            return Err(error(
                ErrorKind::InvalidInput,
                "workspace service roots overlap",
            ));
        }
        if !b.cwd.starts_with(&b.root)
            || repo.as_ref().map(|r| r.1.clone()) != b.repo_id
            || repo.and_then(|r| r.2) != b.branch
        {
            return Err(error(ErrorKind::Conflict, "repository identity changed"));
        }
        Ok(())
    }
    pub fn snapshot(&self, ctx: &ToolExecutionContext) -> Result<WorkspaceSnapshot> {
        check(ctx)?;
        let snapshot = self
            .runs
            .lock()
            .map_err(|_| error(ErrorKind::Storage, "binding lock poisoned"))?
            .get(&key(&ctx.identity))
            .cloned()
            .ok_or_else(|| error(ErrorKind::NotFound, "run has no trusted workspace binding"))?;
        if snapshot.binding != ctx.workspace {
            return Err(error(ErrorKind::Conflict, "execution binding mismatch"));
        }
        self.validate(&snapshot.binding)?;
        if root_revision(&snapshot.binding.root)? != snapshot.root_revision {
            return Err(error(
                ErrorKind::Conflict,
                "workspace directory was replaced",
            ));
        }
        Ok(snapshot)
    }
    /// 写文件之前把缺失的父目录补齐。
    ///
    /// `resolve(create = true)` 只对**已存在**的父目录做 `canonicalize`；父目录
    /// 缺失时它直接返回 NotFound，于是「往一个新目录里写文件」永远失败，模型只能
    /// 先绕一条 shell `mkdir` 再写回来——每次多一次模型往返。
    ///
    /// 顺序不能反过来。先建目录再校验，等于允许绝对路径在授权根之外造出目录，
    /// 而符号链接可以让那条路径躲过后面的 `starts_with` 判断。所以：找出最近的
    /// 已存在祖先 → `canonicalize` 它 → 确认它落在授权根内 → 才补建缺失的各级
    /// 目录。返回后仍交给 `resolve` 做完整校验。
    pub fn ensure_parent(&self, ctx: &ToolExecutionContext, path: &Path) -> Result<()> {
        let s = self.snapshot(ctx)?;
        if path.components().any(|c| matches!(c, Component::ParentDir)) {
            return Err(error(ErrorKind::InvalidInput, "parent traversal rejected"));
        }
        let requested = if path.is_absolute() {
            path.to_path_buf()
        } else {
            s.binding.cwd.join(path)
        };
        let parent = requested
            .parent()
            .ok_or_else(|| error(ErrorKind::InvalidInput, "missing parent"))?;
        if parent.is_dir() {
            return Ok(());
        }
        let mut ancestor = parent;
        loop {
            match fs::symlink_metadata(ancestor) {
                // 悬空链接看起来「不存在」，顺着它补目录会落到链接目标上。
                Ok(meta) if meta.file_type().is_symlink() && !ancestor.exists() => {
                    return Err(error(ErrorKind::InvalidInput, "dangling symlink rejected"));
                }
                Ok(_) => break,
                Err(_) => {
                    ancestor = ancestor
                        .parent()
                        .ok_or_else(|| error(ErrorKind::InvalidInput, "missing parent"))?;
                }
            }
        }
        let resolved = ancestor.canonicalize().map_err(io)?;
        if !std::iter::once(&s.binding.root)
            .chain(s.additional_roots.iter())
            .any(|r| resolved.starts_with(r))
        {
            return Err(error(
                ErrorKind::InvalidInput,
                "path outside authorized roots",
            ));
        }
        if requested.components().any(|c| c.as_os_str() == ".git") {
            return Err(error(
                ErrorKind::InvalidInput,
                "git administrative path rejected",
            ));
        }
        fs::create_dir_all(parent).map_err(io)
    }
    pub fn resolve(
        &self,
        ctx: &ToolExecutionContext,
        path: &Path,
        create: bool,
    ) -> Result<PathBuf> {
        let s = self.snapshot(ctx)?;
        if path.components().any(|c| matches!(c, Component::ParentDir)) {
            return Err(error(ErrorKind::InvalidInput, "parent traversal rejected"));
        }
        let requested = if path.is_absolute() {
            path.to_path_buf()
        } else {
            s.binding.cwd.join(path)
        };
        let resolved = if create && !requested.exists() {
            // Only the leaf may be absent. Dangling symlinks are never new files.
            if fs::symlink_metadata(&requested).is_ok() {
                return Err(error(ErrorKind::InvalidInput, "dangling symlink rejected"));
            }
            requested
                .parent()
                .ok_or_else(|| error(ErrorKind::InvalidInput, "missing parent"))?
                .canonicalize()
                .map_err(io)?
                .join(
                    requested
                        .file_name()
                        .ok_or_else(|| error(ErrorKind::InvalidInput, "missing filename"))?,
                )
        } else {
            requested.canonicalize().map_err(io)?
        };
        if !std::iter::once(&s.binding.root)
            .chain(s.additional_roots.iter())
            .any(|r| resolved.starts_with(r))
        {
            return Err(error(
                ErrorKind::InvalidInput,
                "path outside authorized roots",
            ));
        }
        // Git administrative files are managed only by GitService.
        if resolved.components().any(|c| c.as_os_str() == ".git") {
            return Err(error(
                ErrorKind::InvalidInput,
                "git administrative path rejected",
            ));
        }
        Ok(resolved)
    }
}
pub mod resources;
