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
/// 一次批量读的规模上限：条目数与正文总量。工具结果会原样进模型上下文，
/// 单个碎片再小，几十个拼起来也能把一步的入参撑到几十 KB。
pub const MAX_BATCH_FILES: usize = 20;
pub const MAX_BATCH_CHARS: usize = 64 * 1024;
/// 剩余预算低于这个数就不再读：一屏都放不下的内容对模型没有用，占的却是
/// 结果里的一个条目位。模型看到 `batch budget exhausted` 可以分批发下一批。
pub const MIN_BATCH_READ_CHARS: usize = 512;
/// 批量读的一项：成功带完整 `FileRead`，失败只带路径与原因。
///
/// 一项失败不拖垮整批——模型要的是「把这些碎片都看一遍」，缺一个就让整批
/// 报错，它只会把同一条命令重跑一遍，比不批量还慢。
#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(untagged)]
pub enum FileReadEntry {
    Read(FileRead),
    Failed { path: String, error: String },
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
    /// 一次读多个文件。逐个读、逐项返回，正文总量封顶 `MAX_BATCH_CHARS`。
    ///
    /// 存在的理由是一轮往返的成本：`file_read` 一次只收一个路径，读 40 个碎片
    /// 就是 40 次模型往返（实测平均每步约 10 秒）。批量把这一段压成一次调用，
    /// 而每个文件的读取语义（版本号、行号前缀、截断标记）与单个读完全一致。
    pub fn read_many(
        &self,
        ctx: &ToolExecutionContext,
        paths: &[&str],
        start: usize,
        lines: usize,
        limit: usize,
    ) -> Result<Vec<FileReadEntry>> {
        if paths.is_empty() {
            return Err(error(ErrorKind::InvalidInput, "no files to read"));
        }
        if paths.len() > MAX_BATCH_FILES {
            return Err(error(
                ErrorKind::InvalidInput,
                "batch exceeds file count budget",
            ));
        }
        let mut used = 0;
        let mut entries = Vec::with_capacity(paths.len());
        for path in paths {
            let remaining = MAX_BATCH_CHARS.saturating_sub(used);
            if remaining < MIN_BATCH_READ_CHARS {
                entries.push(FileReadEntry::Failed {
                    path: (*path).to_string(),
                    error: "InvalidInput: batch budget exhausted".into(),
                });
                continue;
            }
            match self.read(ctx, Path::new(path), start, lines, limit.min(remaining)) {
                Ok(read) => {
                    used += read.content.len();
                    entries.push(FileReadEntry::Read(read));
                }
                Err(e) => entries.push(FileReadEntry::Failed {
                    path: (*path).to_string(),
                    error: format!("{:?}: {}", e.kind, e.message),
                }),
            }
        }
        Ok(entries)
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
        // `resolve(create = true)` 只允许叶子缺失；父目录不存在时它在
        // `parent().canonicalize()` 就返回 NotFound，于是「写到新目录下的新文件」
        // 必然失败，模型只能先绕一条 shell `mkdir` 再写回来。
        self.workspace.ensure_parent(ctx, path)?;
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
