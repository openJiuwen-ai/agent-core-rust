//! Host-provisioned ripgrep, incremental machine output, immutable result artifacts.
use crate::{
    runtime::*,
    services::workspace::{error, io, revision},
    tools::{
        artifact::{self, ArtifactRef},
        process::*,
    },
};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::{
    fs,
    path::PathBuf,
    sync::{Arc, Mutex},
    time::Duration,
};
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct RgManifest {
    pub executable: PathBuf,
    pub version: String,
    pub sha256: String,
    pub platform: String,
    pub license: String,
}
#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "snake_case")]
pub enum SearchMode {
    Files,
    Matches,
    Count,
}
#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct SearchRequest {
    pub mode: SearchMode,
    pub path: PathBuf,
    pub query: Option<String>,
    pub fixed: bool,
    pub case_sensitive: bool,
    pub include: Vec<String>,
    pub exclude: Vec<String>,
    pub hidden: bool,
    pub ignored: bool,
    pub context: usize,
    pub max_results: usize,
    pub max_bytes: usize,
    pub max_file_bytes: usize,
    pub timeout_ms: u64,
}
impl Default for SearchRequest {
    fn default() -> Self {
        Self {
            mode: SearchMode::Matches,
            path: ".".into(),
            query: None,
            fixed: false,
            case_sensitive: true,
            include: vec![],
            exclude: vec![],
            hidden: false,
            ignored: false,
            context: 0,
            max_results: 200,
            max_bytes: 1024 * 1024,
            max_file_bytes: 2 * 1024 * 1024,
            timeout_ms: 30000,
        }
    }
}
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct SearchResponse {
    pub query_id: String,
    pub workspace: WorkspaceBinding,
    pub request: SearchRequest,
    pub records: Vec<Value>,
    pub preview_truncated: bool,
    pub matched_lines: u64,
    pub matches: u64,
    pub truncated: bool,
    pub reason: Option<String>,
    pub artifact: ArtifactRef,
    pub process: ProcessStatus,
    pub first_result_ms: Option<u64>,
    pub elapsed_ms: u64,
}
#[derive(Clone)]
pub struct SearchService {
    process: ProcessService,
    manifest: RgManifest,
}
struct Parser {
    buffer: Vec<u8>,
    records: Vec<Value>,
    bytes: usize,
    lines: u64,
    matches: u64,
    stopped: Option<String>,
    files: bool,
    limit: usize,
    budget: usize,
    started: std::time::Instant,
    first_result_ms: Option<u64>,
}
impl Parser {
    fn push(&mut self, chunk: &OutputChunk) -> bool {
        if chunk.stream != "stdout" {
            return true;
        }
        if self.stopped.is_some() {
            return false;
        }
        for byte in &chunk.bytes {
            if *byte == if self.files { 0 } else { b'\n' } {
                let raw = std::mem::take(&mut self.buffer);
                let record = if self.files {
                    json!({"path_bytes":raw})
                } else {
                    let v: Value = match serde_json::from_slice(&raw) {
                        Ok(v) => v,
                        Err(_) => {
                            self.stopped = Some("invalid_rg_json".into());
                            return false;
                        }
                    };
                    match v["type"].as_str() {
                        Some("match") => {
                            self.lines += 1;
                            self.matches +=
                                v["data"]["submatches"].as_array().map_or(0, |m| m.len()) as u64;
                        }
                        Some("context") => {}
                        _ => continue,
                    };
                    v
                };
                let n = serde_json::to_vec(&record).unwrap().len() + 1;
                if self.records.len() >= self.limit || self.bytes + n > self.budget {
                    self.stopped = Some("result_budget".into());
                    return false;
                }
                self.bytes += n;
                if self.first_result_ms.is_none() {
                    self.first_result_ms = Some(self.started.elapsed().as_millis() as u64);
                }
                self.records.push(record);
            } else {
                self.buffer.push(*byte);
                if self.buffer.len() > 256 * 1024 {
                    self.stopped = Some("record_size_budget".into());
                    return false;
                }
            }
        }
        true
    }
}
impl SearchService {
    pub async fn quiesce(&self, identity: &RunIdentity) -> Result<()> {
        self.process.quiesce(identity).await
    }
    pub fn new(process: ProcessService, manifest: RgManifest) -> Result<Self> {
        if !manifest.executable.is_absolute()
            || manifest.version.is_empty()
            || manifest.license.is_empty()
            || manifest.platform != format!("{}-{}", std::env::consts::OS, std::env::consts::ARCH)
        {
            return Err(error(
                ErrorKind::InvalidInput,
                "invalid RG sidecar manifest",
            ));
        }
        let bytes = fs::read(&manifest.executable).map_err(io)?;
        if revision(&bytes) != manifest.sha256 {
            return Err(error(ErrorKind::Conflict, "RG sidecar checksum mismatch"));
        }
        Ok(Self { process, manifest })
    }
    pub async fn verify(&self, ctx: &ToolExecutionContext) -> Result<()> {
        let r = self
            .process
            .run(
                ctx,
                ProcessRequest::argv(
                    &self.manifest.executable,
                    vec!["--version".into()],
                    ctx.workspace.cwd.clone(),
                ),
                None,
            )
            .await?;
        if !matches!(r.status, ProcessStatus::Exited(0))
            || !String::from_utf8_lossy(&r.stdout)
                .lines()
                .next()
                .is_some_and(|l| {
                    l.split_whitespace().take(2).collect::<Vec<_>>()
                        == vec!["ripgrep", self.manifest.version.as_str()]
                })
        {
            return Err(error(ErrorKind::Conflict, "RG sidecar version mismatch"));
        }
        Ok(())
    }
    pub async fn search(
        &self,
        ctx: &ToolExecutionContext,
        request: SearchRequest,
    ) -> Result<SearchResponse> {
        if request.max_results == 0
            || request.max_results > 100000
            || request.max_bytes == 0
            || request.max_bytes > 16 * 1024 * 1024
            || request.context > 10
            || request.max_file_bytes == 0
            || request.max_file_bytes > 64 * 1024 * 1024
            || request.timeout_ms == 0
            || request.timeout_ms > 300000
        {
            return Err(error(ErrorKind::InvalidInput, "invalid search budget"));
        }
        let path = self.process.workspace.resolve(ctx, &request.path, false)?;
        let mut args = vec![
            "--no-config".into(),
            "--color=never".into(),
            "--threads=1".into(),
        ];
        if request.mode == SearchMode::Files {
            args.extend(["--files".into(), "--null".into()]);
        } else {
            let q = request
                .query
                .as_ref()
                .ok_or_else(|| error(ErrorKind::InvalidInput, "search query required"))?;
            args.extend([
                "--json".into(),
                "-e".into(),
                q.clone(),
                "--max-filesize".into(),
                request.max_file_bytes.to_string(),
                "--context".into(),
                request.context.to_string(),
            ]);
            if request.fixed {
                args.push("--fixed-strings".into());
            }
            if !request.case_sensitive {
                args.push("--ignore-case".into());
            }
        }
        if request.hidden {
            args.push("--hidden".into());
        }
        if request.ignored {
            args.push("--no-ignore".into());
        }
        for g in &request.include {
            args.extend(["--glob".into(), g.clone()]);
        }
        for g in &request.exclude {
            args.extend(["--glob".into(), format!("!{g}")]);
        }
        args.extend(["--glob".into(), "!.git/**".into()]);
        args.push("--".into());
        args.push(
            path.to_str()
                .ok_or_else(|| error(ErrorKind::Unsupported, "non-UTF8 search root"))?
                .into(),
        );
        let parser = Arc::new(Mutex::new(Parser {
            buffer: vec![],
            records: vec![],
            bytes: 0,
            lines: 0,
            matches: 0,
            stopped: None,
            files: request.mode == SearchMode::Files,
            limit: request.max_results,
            budget: request.max_bytes,
            started: std::time::Instant::now(),
            first_result_ms: None,
        }));
        let sink = parser.clone();
        let mut command =
            ProcessRequest::argv(&self.manifest.executable, args, ctx.workspace.cwd.clone());
        command.timeout = Duration::from_millis(request.timeout_ms);
        command.max_artifact = 0;
        let process = self
            .process
            .run_observed(
                ctx,
                command,
                None,
                Some(Arc::new(move |c| sink.lock().unwrap().push(c))),
            )
            .await?;
        let mut p = parser.lock().unwrap();
        let completed = matches!(
            process.status,
            ProcessStatus::Exited(0) | ProcessStatus::Exited(1)
        );
        if completed && !p.buffer.is_empty() {
            p.stopped = Some("incomplete_record".into());
        }
        let reason = p.stopped.clone().or_else(|| {
            if completed {
                None
            } else {
                Some(format!("{:?}", process.status))
            }
        });
        let mut bytes = Vec::new();
        for record in &p.records {
            serde_json::to_writer(&mut bytes, record).unwrap();
            bytes.push(b'\n');
        }
        let artifact = artifact::save(ctx, &bytes, reason.is_none())?;
        let mut records = vec![];
        let mut preview_bytes = 0;
        if request.mode != SearchMode::Count {
            for record in p.records.iter().take(200) {
                let n = serde_json::to_vec(record).unwrap().len();
                if preview_bytes + n > 16384 {
                    break;
                }
                preview_bytes += n;
                records.push(record.clone());
            }
        }
        let preview_truncated =
            request.mode != SearchMode::Count && records.len() < p.records.len();
        Ok(SearchResponse {
            query_id: artifact.id.clone(),
            workspace: ctx.workspace.clone(),
            request,
            records,
            preview_truncated,
            matched_lines: p.lines,
            matches: p.matches,
            truncated: reason.is_some(),
            reason,
            artifact,
            process: process.status,
            first_result_ms: p.first_result_ms,
            elapsed_ms: process.elapsed_ms,
        })
    }
}
