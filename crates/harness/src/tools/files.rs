use crate::{
    runtime::*,
    services::workspace::{error, io, revision, sync_directory, WorkspaceService},
};
use serde::{Deserialize, Serialize};
use std::{
    fs::{self, File, OpenOptions},
    io::{Read, Write},
    path::{Path, PathBuf},
};
#[derive(Clone)]
pub struct FileService {
    pub workspace: WorkspaceService,
    pub max_bytes: usize,
}
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct FileRead {
    pub path: PathBuf,
    pub version: String,
    pub encoding: String,
    pub content: String,
    pub start_line: usize,
    pub total_lines: usize,
    pub bytes: usize,
    pub truncated: bool,
}
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct FileChange {
    pub path: PathBuf,
    pub before: Option<String>,
    pub after: String,
    pub owner: RunIdentity,
}
/// Cross-process advisory lock. All harness writers cooperate; external writers do not.
pub(crate) struct FileLock(File);
impl FileLock {
    pub(crate) fn acquire(path: &Path) -> Result<Self> {
        let file = OpenOptions::new()
            .create(true)
            .truncate(false)
            .read(true)
            .write(true)
            .open(path)
            .map_err(io)?;
        #[cfg(unix)]
        {
            use std::os::fd::AsRawFd;
            if unsafe { libc::flock(file.as_raw_fd(), libc::LOCK_EX | libc::LOCK_NB) } != 0 {
                return Err(error(ErrorKind::Conflict, "resource is locked"));
            }
        }
        #[cfg(not(unix))]
        {
            return Err(error(
                ErrorKind::Unsupported,
                "file locking requires platform adapter",
            ));
        }
        Ok(Self(file))
    }
}
impl Drop for FileLock {
    fn drop(&mut self) {
        #[cfg(unix)]
        {
            use std::os::fd::AsRawFd;
            unsafe {
                libc::flock(self.0.as_raw_fd(), libc::LOCK_UN);
            }
        }
    }
}
struct Temporary(PathBuf);
impl Drop for Temporary {
    fn drop(&mut self) {
        let _ = fs::remove_file(&self.0);
    }
}
impl FileService {
    pub fn new(workspace: WorkspaceService) -> Self {
        Self {
            workspace,
            max_bytes: 8 * 1024 * 1024,
        }
    }
    pub fn bytes(&self, ctx: &ToolExecutionContext, path: &Path) -> Result<(PathBuf, Vec<u8>)> {
        let path = self.workspace.resolve(ctx, path, false)?;
        if !fs::metadata(&path).map_err(io)?.is_file() {
            return Err(error(ErrorKind::InvalidInput, "regular file required"));
        }
        let mut options = OpenOptions::new();
        options.read(true);
        #[cfg(unix)]
        {
            use std::os::unix::fs::OpenOptionsExt;
            options.custom_flags(libc::O_NONBLOCK | libc::O_NOFOLLOW);
        }
        let f = options.open(&path).map_err(io)?;
        if !f.metadata().map_err(io)?.is_file() {
            return Err(error(ErrorKind::InvalidInput, "regular file required"));
        }
        let mut bytes = Vec::new();
        f.take(self.max_bytes as u64 + 1)
            .read_to_end(&mut bytes)
            .map_err(io)?;
        if bytes.len() > self.max_bytes {
            return Err(error(ErrorKind::InvalidInput, "file exceeds size budget"));
        }
        Ok((path, bytes))
    }
    pub fn read(
        &self,
        ctx: &ToolExecutionContext,
        path: &Path,
        start: usize,
        lines: usize,
        limit: usize,
    ) -> Result<FileRead> {
        if start == 0 || lines == 0 || limit == 0 || limit > self.max_bytes {
            return Err(error(ErrorKind::InvalidInput, "invalid read range/budget"));
        }
        let (path, bytes) = self.bytes(ctx, path)?;
        let version = revision(&bytes);
        let text = std::str::from_utf8(&bytes)
            .ok()
            .filter(|_| !bytes.contains(&0));
        let Some(text) = text else {
            return Ok(FileRead {
                path,
                version,
                encoding: "binary-or-non-utf8".into(),
                content: String::new(),
                start_line: start,
                total_lines: 0,
                bytes: bytes.len(),
                truncated: false,
            });
        };
        let total_lines = text.lines().count();
        let mut content = String::new();
        let mut truncated = false;
        for (i, line) in text.lines().enumerate().skip(start - 1).take(lines) {
            let formatted = format!("{}: {}\n", i + 1, line);
            if content.len() + formatted.len() > limit {
                truncated = true;
                break;
            }
            content.push_str(&formatted);
        }
        truncated |= start.saturating_sub(1).saturating_add(lines) < total_lines;
        Ok(FileRead {
            path,
            version,
            encoding: "utf-8".into(),
            content,
            start_line: start,
            total_lines,
            bytes: bytes.len(),
            truncated,
        })
    }
    pub fn write(
        &self,
        ctx: &ToolExecutionContext,
        path: &Path,
        content: &str,
        expected: Option<&str>,
    ) -> Result<FileChange> {
        // Compatible providers may fill optional string arguments with "".
        // Treat a blank version as create-only, preserving the existing-file
        // conflict check below instead of allowing an unconditional overwrite.
        let expected = expected.filter(|version| !version.trim().is_empty());
        if content.len() > self.max_bytes {
            return Err(error(ErrorKind::InvalidInput, "write size budget exceeded"));
        }
        let path = self.workspace.resolve(ctx, path, true)?;
        let lockdir = ctx.workspace.data_dir.join("file-locks");
        fs::create_dir_all(&lockdir).map_err(io)?;
        let _lock = FileLock::acquire(&lockdir.join(revision(path.to_string_lossy().as_bytes())))?;
        let before = if path.exists() {
            Some(revision(&self.bytes(ctx, &path)?.1))
        } else {
            None
        };
        if before.as_deref() != expected {
            return Err(error(
                ErrorKind::Conflict,
                "file version changed; read before overwriting",
            ));
        }
        let temp = Temporary(path.with_file_name(format!(".jiuwen-{}.tmp", uuid::Uuid::new_v4())));
        let mut f = OpenOptions::new()
            .write(true)
            .create_new(true)
            .open(&temp.0)
            .map_err(io)?;
        if before.is_some() {
            f.set_permissions(fs::metadata(&path).map_err(io)?.permissions())
                .map_err(io)?;
        }
        f.write_all(content.as_bytes()).map_err(io)?;
        f.sync_all().map_err(io)?;
        // Windows refuses hard_link while this handle is still open.
        drop(f);
        self.workspace.resolve(ctx, &path, true)?;
        let current = if path.exists() {
            Some(revision(&self.bytes(ctx, &path)?.1))
        } else {
            None
        };
        if current != before {
            return Err(error(
                ErrorKind::Conflict,
                "external write detected before publication",
            ));
        }
        if before.is_none() {
            fs::hard_link(&temp.0, &path).map_err(|e| {
                if e.kind() == std::io::ErrorKind::AlreadyExists {
                    error(ErrorKind::Conflict, "file created concurrently")
                } else {
                    io(e)
                }
            })?;
        } else {
            fs::rename(&temp.0, &path).map_err(io)?;
        }
        sync_directory(path.parent().unwrap()).map_err(|_| {
            error(
                ErrorKind::RecoveryRequired,
                "file published but directory sync failed",
            )
        })?;
        let change = FileChange {
            path,
            before,
            after: revision(content.as_bytes()),
            owner: ctx.identity.clone(),
        };
        // Persist provenance only after publication; a receipt failure is an uncertain effect.
        super::artifact::save(ctx, &serde_json::to_vec(&change).unwrap(), true).map_err(|_| {
            error(
                ErrorKind::RecoveryRequired,
                "file written but provenance receipt failed",
            )
        })?;
        Ok(change)
    }
    pub fn edit(
        &self,
        ctx: &ToolExecutionContext,
        path: &Path,
        expected: &str,
        old: &str,
        new: &str,
    ) -> Result<FileChange> {
        if old.is_empty() {
            return Err(error(ErrorKind::InvalidInput, "empty edit target"));
        }
        let (_, bytes) = self.bytes(ctx, path)?;
        if revision(&bytes) != expected {
            return Err(error(ErrorKind::Conflict, "edit version changed"));
        }
        let text = String::from_utf8(bytes)
            .map_err(|_| error(ErrorKind::Unsupported, "edit requires UTF-8"))?;
        if text.match_indices(old).count() != 1 {
            return Err(error(
                ErrorKind::Conflict,
                "edit target must match exactly once",
            ));
        }
        self.write(ctx, path, &text.replacen(old, new, 1), Some(expected))
    }
}
