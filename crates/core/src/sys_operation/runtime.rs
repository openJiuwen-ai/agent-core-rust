//! SysOperation runtime — local fs / code / shell execution.
//!
//! Rust implementation of agent-core-java's `sysop.local.*` operations.
//! The Java side (`com.openjiuwen.core.sysop.SysOperation`) holds a native
//! handle to a `SysOperationRuntime` (registered in the JNI layer) and calls
//! these methods through JNI; results are returned as JSON shaped like
//! agent-core-java's `BaseResult` (`{code, message, data}`) so the copied
//! harness tools (`CodeTool`/`ReadFileTool`/`SkillTool`) — which read
//! `code`/`message`/`data` reflectively — work unchanged.
//!
//! Design mirrors Java `LocalCodeOperation` / `LocalFsOperation`:
//! - `read_file`: std::fs::read + decode
//! - `write_file`: std::fs::write
//! - `list_files` / `search_files`: std::fs::read_dir walk
//! - `execute_code`: write tmp `.py`/`.js` file, run interpreter, capture
//!   stdout/stderr/exit, delete tmpfile (finally). `python -u -c <code>`
//!   inline fallback for single-line snippets.
//! - `execute_cmd`: `sh -c <command>` with cwd + env + timeout.
//!
//! All methods are `async` (fs wrapped in spawn_blocking; subprocess uses
//! tokio::process). The JNI layer drives them on its `TOKIO_RUNTIME`.

use std::path::{Path, PathBuf};
use std::time::Duration;

use crate::common::exception::{build_error, BaseError, StatusCode};
use crate::sys_operation::card::SysOperationCard;

#[derive(Debug, Clone, serde::Serialize)]
pub struct CodeOutcome {
    pub code_content: String,
    pub language: String,
    pub exit_code: Option<i32>,
    #[serde(default)]
    pub stdout: String,
    #[serde(default)]
    pub stderr: String,
}

#[derive(Debug, Clone, serde::Serialize)]
pub struct CmdOutcome {
    pub command: String,
    pub exit_code: Option<i32>,
    #[serde(default)]
    pub stdout: String,
    #[serde(default)]
    pub stderr: String,
}

#[derive(Debug, Clone, serde::Serialize)]
pub struct ReadFileOutcome {
    pub path: String,
    pub content: String,
    pub mode: String,
}

#[derive(Debug, Clone, serde::Serialize)]
pub struct WriteFileOutcome {
    pub path: String,
    pub size: usize,
    pub mode: String,
}

#[derive(Debug, Clone, serde::Serialize)]
pub struct FileEntry {
    pub path: String,
    pub name: String,
    pub is_dir: bool,
    pub size: u64,
}

/// SysOperation runtime — owns the card + resolved work_dir.
pub struct SysOperationRuntime {
    pub card: SysOperationCard,
    work_dir: Option<PathBuf>,
}

impl SysOperationRuntime {
    pub fn new(card: SysOperationCard) -> Self {
        let work_dir = card
            .work_config
            .get("work_dir")
            .and_then(|v| v.as_str())
            .filter(|s| !s.is_empty())
            .map(PathBuf::from);
        Self { card, work_dir }
    }

    pub fn work_dir(&self) -> Option<&Path> {
        self.work_dir.as_deref()
    }

    pub async fn read_file(
        &self,
        path: &str,
        _encoding: &str,
    ) -> Result<ReadFileOutcome, BaseError> {
        if path.is_empty() {
            return Err(build_error(
                StatusCode::SysOperationError,
                "path cannot be empty",
            ));
        }
        let resolved = self.resolve_path(path);
        let path_str = path.to_string();
        let resolved_clone = resolved.clone();
        let bytes = tokio::task::spawn_blocking(move || std::fs::read(&resolved_clone))
            .await
            .map_err(|e| build_error(StatusCode::SysOperationError, format!("join failed: {}", e)))?
            .map_err(|e| {
                build_error(
                    StatusCode::SysOperationError,
                    format!("read_file failed for {}: {}", path_str, e),
                )
            })?;
        let content = String::from_utf8_lossy(&bytes).into_owned();
        Ok(ReadFileOutcome {
            path: resolved.to_string_lossy().into_owned(),
            content,
            mode: "text".to_string(),
        })
    }

    pub async fn write_file(
        &self,
        path: &str,
        content: String,
    ) -> Result<WriteFileOutcome, BaseError> {
        if path.is_empty() {
            return Err(build_error(
                StatusCode::SysOperationError,
                "path cannot be empty",
            ));
        }
        let resolved = self.resolve_path(path);
        let size = content.len();
        let resolved_clone = resolved.clone();
        let path_str = path.to_string();
        tokio::task::spawn_blocking(move || -> std::io::Result<()> {
            if let Some(parent) = resolved_clone.parent() {
                if !parent.as_os_str().is_empty() {
                    std::fs::create_dir_all(parent)?;
                }
            }
            std::fs::write(&resolved_clone, content)
        })
        .await
        .map_err(|e| build_error(StatusCode::SysOperationError, format!("join failed: {}", e)))?
        .map_err(|e| {
            build_error(
                StatusCode::SysOperationError,
                format!("write_file failed for {}: {}", path_str, e),
            )
        })?;
        Ok(WriteFileOutcome {
            path: resolved.to_string_lossy().into_owned(),
            size,
            mode: "overwrite".to_string(),
        })
    }

    /// Synchronous variant of `write_file` for non-async call sites (e.g. the
    /// context-processor offload path, which is invoked synchronously from
    /// `ContextEngine::build_processors` and cannot `block_on` — the runtime
    /// lives in the jni crate, not in core). Mirrors Java
    /// `ContextProcessor.writeOffloadToFile`'s `Files.writeString` semantics:
    /// resolves the path against `work_dir`, creates parent dirs, writes
    /// content, returns the outcome. On IO error returns the same
    /// `SysOperationError` shape as the async variant.
    pub fn write_file_sync(
        &self,
        path: &str,
        content: String,
    ) -> Result<WriteFileOutcome, BaseError> {
        if path.is_empty() {
            return Err(build_error(
                StatusCode::SysOperationError,
                "path cannot be empty",
            ));
        }
        let resolved = self.resolve_path(path);
        if let Some(parent) = resolved.parent() {
            if !parent.as_os_str().is_empty() {
                if let Err(e) = std::fs::create_dir_all(parent) {
                    return Err(build_error(
                        StatusCode::SysOperationError,
                        format!("write_file_sync mkdir failed for {}: {}", path, e),
                    ));
                }
            }
        }
        let size = content.len();
        if let Err(e) = std::fs::write(&resolved, content) {
            return Err(build_error(
                StatusCode::SysOperationError,
                format!("write_file_sync failed for {}: {}", path, e),
            ));
        }
        Ok(WriteFileOutcome {
            path: resolved.to_string_lossy().into_owned(),
            size,
            mode: "overwrite".to_string(),
        })
    }

    pub async fn list_files(
        &self,
        path: &str,
        recursive: bool,
        max_depth: usize,
    ) -> Result<Vec<FileEntry>, BaseError> {
        let resolved = self.resolve_path(path);
        let path_str = path.to_string();
        let resolved_clone = resolved.clone();
        let collected: Result<Vec<FileEntry>, BaseError> =
            tokio::task::spawn_blocking(move || -> Result<Vec<FileEntry>, BaseError> {
                let mut v = Vec::new();
                walk_dir(&resolved_clone, &mut v, recursive, max_depth, 1, &path_str)?;
                Ok(v)
            })
            .await
            .map_err(|e| {
                build_error(StatusCode::SysOperationError, format!("join failed: {}", e))
            })?;
        collected
    }

    pub async fn search_files(
        &self,
        path: &str,
        pattern: &str,
    ) -> Result<Vec<FileEntry>, BaseError> {
        let glob = glob_pattern_matcher(pattern)?;
        let resolved = self.resolve_path(path);
        let path_str = path.to_string();
        let resolved_clone = resolved.clone();
        let collected =
            tokio::task::spawn_blocking(move || -> Result<Vec<FileEntry>, BaseError> {
                let mut all = Vec::new();
                walk_dir(&resolved_clone, &mut all, true, 8, 1, &path_str)?;
                Ok(all
                    .into_iter()
                    .filter(|e| glob.matches(&e.name) || glob.matches(&e.path))
                    .collect())
            })
            .await
            .map_err(|e| {
                build_error(StatusCode::SysOperationError, format!("join failed: {}", e))
            })??;
        Ok(collected)
    }

    /// Execute a code snippet. Multi-line → tmpfile; single-line python →
    /// `python -u -c <code>`; node always uses tmpfile.
    pub async fn execute_code(
        &self,
        code: &str,
        language: &str,
        timeout_secs: u64,
    ) -> Result<CodeOutcome, BaseError> {
        if code.is_empty() {
            return Err(build_error(
                StatusCode::SysOperationError,
                "code cannot be empty",
            ));
        }
        let lang = language.to_lowercase();
        let (interpreter, suffix): (&str, &str) = match lang.as_str() {
            "python" | "python3" => ("python", ".py"),
            "javascript" | "js" | "node" => ("node", ".js"),
            other => {
                return Err(build_error(
                    StatusCode::SysOperationError,
                    format!("{} is not supported", other),
                ))
            }
        };

        let multiline = code.contains('\n');
        let use_tmpfile = multiline || interpreter == "node";

        let tmp_path: Option<PathBuf> = if use_tmpfile {
            let p = self.make_tmpfile(suffix).map_err(|e| {
                build_error(
                    StatusCode::SysOperationError,
                    format!("create tmpfile failed: {}", e),
                )
            })?;
            std::fs::write(&p, code).map_err(|e| {
                let _ = std::fs::remove_file(&p);
                build_error(
                    StatusCode::SysOperationError,
                    format!("write tmpfile failed: {}", e),
                )
            })?;
            Some(p)
        } else {
            None
        };

        let (program, args): (String, Vec<String>) = match &tmp_path {
            Some(p) => (
                interpreter.to_string(),
                vec![p.to_string_lossy().into_owned()],
            ),
            None => (
                interpreter.to_string(),
                vec!["-u".to_string(), "-c".to_string(), code.to_string()],
            ),
        };

        let outcome = self
            .run_subprocess(&program, &args, None, timeout_secs)
            .await;

        if let Some(p) = tmp_path {
            let _ = std::fs::remove_file(&p);
        }

        let (exit_code, stdout, stderr) = outcome?;
        Ok(CodeOutcome {
            code_content: code.to_string(),
            language: lang,
            exit_code,
            stdout,
            stderr,
        })
    }

    pub async fn execute_cmd(
        &self,
        command: &str,
        cwd: Option<&str>,
        timeout_secs: u64,
    ) -> Result<CmdOutcome, BaseError> {
        if command.is_empty() {
            return Err(build_error(
                StatusCode::SysOperationError,
                "command cannot be empty",
            ));
        }
        let cwd_path = cwd.map(|c| self.resolve_path(c).to_string_lossy().into_owned());
        let (exit_code, stdout, stderr) = self
            .run_subprocess(
                "sh",
                &["-c".to_string(), command.to_string()],
                cwd_path.as_deref(),
                timeout_secs,
            )
            .await?;
        Ok(CmdOutcome {
            command: command.to_string(),
            exit_code,
            stdout,
            stderr,
        })
    }

    fn resolve_path(&self, path: &str) -> PathBuf {
        let p = Path::new(path);
        if p.is_absolute() {
            p.to_path_buf()
        } else if let Some(wd) = &self.work_dir {
            wd.join(p)
        } else {
            p.to_path_buf()
        }
    }

    fn make_tmpfile(&self, suffix: &str) -> std::io::Result<PathBuf> {
        let dir = self
            .work_dir
            .clone()
            .unwrap_or_else(|| std::env::temp_dir());
        std::fs::create_dir_all(&dir)?;
        let mut name = uuid::Uuid::new_v4().to_string();
        name.push_str(suffix);
        Ok(dir.join(name))
    }

    async fn run_subprocess(
        &self,
        program: &str,
        args: &[String],
        cwd: Option<&str>,
        timeout_secs: u64,
    ) -> Result<(Option<i32>, String, String), BaseError> {
        let mut cmd = tokio::process::Command::new(program);
        cmd.args(args);
        if let Some(c) = cwd {
            cmd.current_dir(c);
        } else if let Some(wd) = &self.work_dir {
            cmd.current_dir(wd);
        }
        cmd.stdin(std::process::Stdio::null());
        cmd.stdout(std::process::Stdio::piped());
        cmd.stderr(std::process::Stdio::piped());
        cmd.kill_on_drop(true);

        let child = cmd.spawn().map_err(|e| {
            build_error(
                StatusCode::SysOperationError,
                format!("spawn '{}' failed: {}", program, e),
            )
        })?;
        let timeout = Duration::from_secs(timeout_secs.max(1));

        match tokio::time::timeout(timeout, child.wait_with_output()).await {
            Ok(Ok(output)) => {
                let stdout = String::from_utf8_lossy(&output.stdout).into_owned();
                let stderr = String::from_utf8_lossy(&output.stderr).into_owned();
                Ok((output.status.code(), stdout, stderr))
            }
            Ok(Err(e)) => Err(build_error(
                StatusCode::SysOperationError,
                format!("'{}' wait failed: {}", program, e),
            )),
            Err(_) => Err(build_error(
                StatusCode::SysOperationError,
                format!(
                    "'{}' execution timeout after {} seconds",
                    program, timeout_secs
                ),
            )),
        }
    }
}

fn walk_dir(
    root: &Path,
    out: &mut Vec<FileEntry>,
    recursive: bool,
    max_depth: usize,
    depth: usize,
    root_path_str: &str,
) -> Result<(), BaseError> {
    let rd = std::fs::read_dir(root).map_err(|e| {
        build_error(
            StatusCode::SysOperationError,
            format!("list_files: {}: {}", root_path_str, e),
        )
    })?;
    for entry in rd.flatten() {
        let path = entry.path();
        let meta = match entry.metadata() {
            Ok(m) => m,
            Err(_) => continue,
        };
        out.push(FileEntry {
            path: path.to_string_lossy().into_owned(),
            name: entry.file_name().to_string_lossy().into_owned(),
            is_dir: meta.is_dir(),
            size: meta.len(),
        });
        if recursive && meta.is_dir() && depth < max_depth {
            let _ = walk_dir(&path, out, true, max_depth, depth + 1, root_path_str);
        }
    }
    Ok(())
}

struct GlobMatcher {
    patterns: Vec<String>,
}

fn glob_pattern_matcher(pattern: &str) -> Result<GlobMatcher, BaseError> {
    let patterns = pattern
        .split(',')
        .map(|s| s.trim().to_string())
        .filter(|s| !s.is_empty())
        .collect::<Vec<_>>();
    if patterns.is_empty() {
        return Err(build_error(
            StatusCode::SysOperationError,
            "search pattern cannot be empty",
        ));
    }
    Ok(GlobMatcher { patterns })
}

impl GlobMatcher {
    fn matches(&self, s: &str) -> bool {
        self.patterns.iter().any(|p| glob_match(p, s))
    }
}

fn glob_match(pat: &str, s: &str) -> bool {
    fn rec(pat: &[char], s: &[char]) -> bool {
        if pat.is_empty() {
            return s.is_empty();
        }
        match pat[0] {
            '*' => {
                for i in 0..=s.len() {
                    if rec(&pat[1..], &s[i..]) {
                        return true;
                    }
                }
                false
            }
            '?' => !s.is_empty() && rec(&pat[1..], &s[1..]),
            c => !s.is_empty() && s[0] == c && rec(&pat[1..], &s[1..]),
        }
    }
    rec(
        &pat.chars().collect::<Vec<_>>(),
        &s.chars().collect::<Vec<_>>(),
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn glob_basic() {
        assert!(glob_match("*.py", "foo.py"));
        assert!(!glob_match("*.py", "foo.js"));
        assert!(glob_match("foo*", "foobar"));
        assert!(glob_match("f?o", "foo"));
        assert!(!glob_match("f?o", "fooo"));
        assert!(glob_match("*", "anything"));
    }

    #[test]
    fn glob_matcher_csv() {
        let m = glob_pattern_matcher("*.py, *.js").unwrap();
        assert!(m.matches("a.py"));
        assert!(m.matches("b.js"));
        assert!(!m.matches("c.rs"));
    }

    fn dummy_card() -> SysOperationCard {
        SysOperationCard::new(
            crate::sys_operation::card::OperationMode::Local,
            serde_json::json!({}),
        )
    }

    #[test]
    fn runtime_resolve_relative_no_workdir() {
        let rt = SysOperationRuntime::new(dummy_card());
        assert_eq!(rt.resolve_path("foo.txt"), PathBuf::from("foo.txt"));
    }

    #[test]
    fn runtime_resolve_relative_with_workdir() {
        let card = SysOperationCard::new(
            crate::sys_operation::card::OperationMode::Local,
            serde_json::json!({"work_dir": "/tmp"}),
        );
        let rt = SysOperationRuntime::new(card);
        assert_eq!(rt.resolve_path("foo.txt"), PathBuf::from("/tmp/foo.txt"));
        assert_eq!(rt.resolve_path("/abs/foo"), PathBuf::from("/abs/foo"));
    }
}
