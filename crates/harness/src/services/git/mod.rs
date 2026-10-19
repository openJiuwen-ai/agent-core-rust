use crate::{
    runtime::*,
    services::workspace::{error, repository},
    tools::{
        artifact::{self, ArtifactRef},
        files::{FileChange, FileService},
        process::*,
    },
};
use serde::{Deserialize, Serialize};
use std::path::PathBuf;
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct StatusEntry {
    pub index: char,
    pub worktree: char,
    pub path: Vec<u8>,
    pub original_path: Option<Vec<u8>>,
}
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct GitStatus {
    pub entries: Vec<StatusEntry>,
    pub branch: Option<String>,
    pub head: Option<String>,
}
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct GitOutput {
    pub content: String,
    pub truncated: bool,
    pub artifact: Option<ArtifactRef>,
}
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct GitBaseline {
    pub owner: RunIdentity,
    pub workspace: WorkspaceBinding,
    pub status: GitStatus,
    pub staged: GitOutput,
    pub unstaged: GitOutput,
    pub attribution: String,
}
#[derive(Clone)]
pub struct GitService {
    pub process: ProcessService,
    pub executable: PathBuf,
}
impl GitService {
    pub fn new(process: ProcessService, executable: PathBuf) -> Result<Self> {
        if !executable.is_absolute() {
            return Err(error(
                ErrorKind::InvalidInput,
                "absolute Git executable required",
            ));
        }
        Ok(Self {
            process,
            executable,
        })
    }
    pub(crate) async fn command(
        &self,
        ctx: &ToolExecutionContext,
        args: Vec<String>,
    ) -> Result<ProcessResult> {
        self.process.workspace.snapshot(ctx)?;
        if repository(&ctx.workspace.root)?.is_none() {
            return Err(error(
                ErrorKind::InvalidInput,
                "workspace is not a Git repository",
            ));
        }
        let mut options = vec![
            "--no-pager".into(),
            "--no-optional-locks".into(),
            "-c".into(),
            "core.hooksPath=/dev/null".into(),
            "-c".into(),
            "core.fsmonitor=false".into(),
            "-c".into(),
            "diff.external=".into(),
        ];
        // Disable configured clean/smudge/process filters even when .gitattributes requests them.
        // status/diff can otherwise execute repository-configured commands.
        let mut probe = ProcessRequest::argv(
            &self.executable,
            vec![
                "--no-pager".into(),
                "-c".into(),
                "core.fsmonitor=false".into(),
                "config".into(),
                "--null".into(),
                "--get-regexp".into(),
                "^filter\\..*\\.(clean|smudge|process|required)$".into(),
            ],
            ctx.workspace.root.clone(),
        );
        probe.env.insert("GIT_CONFIG_NOSYSTEM".into(), "1".into());
        probe
            .env
            .insert("GIT_CONFIG_GLOBAL".into(), "/dev/null".into());
        let filters = self.process.run(ctx, probe, None).await?;
        if !matches!(
            filters.status,
            ProcessStatus::Exited(0) | ProcessStatus::Exited(1)
        ) || filters.truncated
        {
            return Err(error(
                ErrorKind::Tool,
                "Git filter policy inspection failed",
            ));
        }
        for entry in filters.stdout.split(|b| *b == 0).filter(|s| !s.is_empty()) {
            let key = entry.split(|b| *b == b'\n').next().unwrap();
            let key = std::str::from_utf8(key)
                .map_err(|_| error(ErrorKind::InvalidInput, "invalid filter name"))?;
            options.push("-c".into());
            options.push(format!(
                "{key}={}",
                if key.ends_with(".required") {
                    "false"
                } else {
                    ""
                }
            ));
        }
        options.extend(args);
        let mut request =
            ProcessRequest::argv(&self.executable, options, ctx.workspace.root.clone());
        request.max_output = 4 * 1024 * 1024;
        request.max_artifact = 16 * 1024 * 1024;
        request.env.insert("GIT_CONFIG_NOSYSTEM".into(), "1".into());
        request
            .env
            .insert("GIT_CONFIG_GLOBAL".into(), "/dev/null".into());
        request.env.insert("GIT_TERMINAL_PROMPT".into(), "0".into());
        self.process.run(ctx, request, None).await
    }
    pub(crate) async fn required(
        &self,
        ctx: &ToolExecutionContext,
        args: Vec<String>,
    ) -> Result<ProcessResult> {
        let r = self.command(ctx, args).await?;
        if !matches!(r.status, ProcessStatus::Exited(0)) {
            return Err(error(
                match r.status {
                    ProcessStatus::Cancelled => ErrorKind::Cancelled,
                    ProcessStatus::TimedOut => ErrorKind::Deadline,
                    _ => ErrorKind::Tool,
                },
                "Git command did not complete successfully",
            ));
        }
        Ok(r)
    }
    pub async fn status(&self, ctx: &ToolExecutionContext) -> Result<GitStatus> {
        let result = self
            .required(
                ctx,
                vec![
                    "status".into(),
                    "--porcelain=v1".into(),
                    "-z".into(),
                    "--untracked-files=all".into(),
                    "--ignore-submodules=none".into(),
                ],
            )
            .await?;
        if result.truncated {
            return Err(error(
                ErrorKind::InvalidInput,
                "Git status exceeds budget; narrow workspace",
            ));
        }
        let mut fields = result.stdout.split(|b| *b == 0).filter(|p| !p.is_empty());
        let mut entries = vec![];
        while let Some(field) = fields.next() {
            if field.len() < 4 || field[2] != b' ' {
                return Err(error(ErrorKind::Tool, "invalid Git status record"));
            }
            let rename = field[..2].iter().any(|b| *b == b'R' || *b == b'C');
            let original_path = if rename {
                Some(
                    fields
                        .next()
                        .ok_or_else(|| error(ErrorKind::Tool, "missing rename source"))?
                        .to_vec(),
                )
            } else {
                None
            };
            entries.push(StatusEntry {
                index: field[0] as char,
                worktree: field[1] as char,
                path: field[3..].to_vec(),
                original_path,
            });
        }
        let head = self
            .command(
                ctx,
                vec![
                    "rev-parse".into(),
                    "--verify".into(),
                    "--quiet".into(),
                    "HEAD".into(),
                ],
            )
            .await?;
        let head = if matches!(head.status, ProcessStatus::Exited(0)) {
            Some(String::from_utf8_lossy(&head.stdout).trim().into())
        } else if matches!(head.status, ProcessStatus::Exited(1)) {
            None
        } else {
            return Err(error(ErrorKind::Tool, "HEAD lookup failed"));
        };
        Ok(GitStatus {
            entries,
            branch: repository(&ctx.workspace.root)?.and_then(|r| r.2),
            head,
        })
    }
    pub async fn diff(
        &self,
        ctx: &ToolExecutionContext,
        staged: bool,
        path: Option<PathBuf>,
    ) -> Result<GitOutput> {
        let mut args = vec![
            "diff".into(),
            "--no-ext-diff".into(),
            "--no-textconv".into(),
            "--binary".into(),
        ];
        if staged {
            args.push("--cached".into());
        }
        args.push("--".into());
        if let Some(path) = path {
            let resolved = self.process.workspace.resolve(ctx, &path, true)?;
            if !resolved.starts_with(&ctx.workspace.root) {
                return Err(error(
                    ErrorKind::InvalidInput,
                    "Git path is outside repository",
                ));
            }
            args.push(resolved.to_string_lossy().into());
        }
        let r = self.required(ctx, args).await?;
        Ok(GitOutput {
            content: String::from_utf8_lossy(&r.stdout).into(),
            truncated: r.truncated,
            artifact: r.artifact,
        })
    }
    pub async fn log(
        &self,
        ctx: &ToolExecutionContext,
        limit: usize,
    ) -> Result<Vec<serde_json::Value>> {
        if limit == 0 || limit > 200 {
            return Err(error(ErrorKind::InvalidInput, "invalid Git log limit"));
        }
        let r = self
            .required(
                ctx,
                vec![
                    "log".into(),
                    format!("-{limit}"),
                    "--format=%H%x00%P%x00%an%x00%at%x00%s%x00".into(),
                    "--no-show-signature".into(),
                ],
            )
            .await?;
        if r.truncated {
            return Err(error(ErrorKind::InvalidInput, "Git log exceeds budget"));
        }
        let fields = r.stdout.split(|b| *b == 0).collect::<Vec<_>>();
        let mut out = vec![];
        for f in fields.chunks(5) {
            if f.len() == 5 {
                out.push(serde_json::json!({"commit":String::from_utf8_lossy(f[0]).trim(),"parents":String::from_utf8_lossy(f[1]),"author":String::from_utf8_lossy(f[2]),"timestamp":String::from_utf8_lossy(f[3]),"subject":String::from_utf8_lossy(f[4])}));
            }
        }
        Ok(out)
    }
    pub async fn show(&self, ctx: &ToolExecutionContext, commit: &str) -> Result<GitOutput> {
        if commit.is_empty() || !commit.bytes().all(|b| b.is_ascii_hexdigit()) || commit.len() > 64
        {
            return Err(error(
                ErrorKind::InvalidInput,
                "show requires a hexadecimal commit id",
            ));
        }
        let r = self
            .required(
                ctx,
                vec![
                    "show".into(),
                    "--no-ext-diff".into(),
                    "--no-textconv".into(),
                    "--no-show-signature".into(),
                    commit.into(),
                    "--".into(),
                ],
            )
            .await?;
        Ok(GitOutput {
            content: String::from_utf8_lossy(&r.stdout).into(),
            truncated: r.truncated,
            artifact: r.artifact,
        })
    }
    pub async fn baseline(&self, ctx: &ToolExecutionContext) -> Result<GitBaseline> {
        Ok(GitBaseline{owner:ctx.identity.clone(),workspace:ctx.workspace.clone(),status:self.status(ctx).await?,staged:self.diff(ctx,true,None).await?,unstaged:self.diff(ctx,false,None).await?,attribution:"uncertain: repository snapshots are not atomic; existing dirty changes belong to the user; file receipts identify only individual verified writes".into()})
    }
    pub fn verify_change(&self, ctx: &ToolExecutionContext, change: &FileChange) -> Result<bool> {
        if change.owner != ctx.identity {
            return Err(error(ErrorKind::Conflict, "change owner mismatch"));
        }
        let (_, bytes) =
            FileService::new(self.process.workspace.clone()).bytes(ctx, &change.path)?;
        Ok(crate::services::workspace::revision(&bytes) == change.after)
    }
    pub async fn save_baseline(&self, ctx: &ToolExecutionContext) -> Result<ArtifactRef> {
        artifact::save(
            ctx,
            &serde_json::to_vec(&self.baseline(ctx).await?).unwrap(),
            true,
        )
    }
}
