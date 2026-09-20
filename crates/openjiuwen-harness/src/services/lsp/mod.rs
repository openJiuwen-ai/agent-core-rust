//! Bounded LSP JSON-RPC sessions, explicit document versions and owned teardown.
use crate::{
    runtime::*,
    services::workspace::{error, io, key, revision, WorkspaceService},
    tools::process::{grouped, ProcessGroup},
};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::{
    collections::BTreeMap,
    path::{Path, PathBuf},
    process::Stdio,
    sync::{
        atomic::{AtomicU64, Ordering},
        Arc, Mutex,
    },
    time::Duration,
};
use tokio::{
    io::{AsyncReadExt, AsyncWriteExt},
    process::{ChildStdin, ChildStdout, Command},
    sync::{oneshot, watch},
};
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct LspConfig {
    pub executable: PathBuf,
    pub args: Vec<String>,
    pub env: BTreeMap<String, String>,
    pub root: PathBuf,
    pub language: String,
    pub initialization_options: Value,
    #[serde(default)]
    pub settings: Value,
}
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Diagnostics {
    pub uri: String,
    pub version: Option<i64>,
    pub current: bool,
    pub items: Vec<Value>,
    pub truncated: bool,
}
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Document {
    pub version: i64,
    pub content_revision: String,
    pub language: String,
}
struct State {
    logs: Mutex<std::collections::VecDeque<String>>,
    pending: Mutex<BTreeMap<u64, oneshot::Sender<Result<Value>>>>,
    documents: Mutex<BTreeMap<String, Document>>,
    diagnostics: Mutex<BTreeMap<String, Diagnostics>>,
    writer: tokio::sync::Mutex<ChildStdin>,
    next: AtomicU64,
    sync_lock: tokio::sync::Mutex<()>,
    capabilities: Mutex<Value>,
    workspace: WorkspaceService,
    ctx: ToolExecutionContext,
    root: PathBuf,
    settings: Value,
}
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct LspServerStatus {
    pub key: String,
    pub language: String,
    pub root: PathBuf,
    pub running: bool,
    pub open_documents: usize,
    pub pending_requests: usize,
    pub client_references: usize,
}
pub struct LspSession {
    state: Arc<State>,
    stop: Cancellation,
    done: watch::Receiver<bool>,
    pub key: String,
    pub language: String,
}
struct PendingGuard(Arc<State>, u64);
impl Drop for PendingGuard {
    fn drop(&mut self) {
        self.0.pending.lock().unwrap().remove(&self.1);
    }
}
impl Drop for LspSession {
    fn drop(&mut self) {
        self.stop.cancel();
    }
}
async fn send(state: &State, value: Value) -> Result<()> {
    let bytes = serde_json::to_vec(&value).unwrap();
    if bytes.len() > 4 * 1024 * 1024 {
        return Err(error(ErrorKind::InvalidInput, "LSP message exceeds budget"));
    }
    let mut writer = state.writer.lock().await;
    writer
        .write_all(format!("Content-Length: {}\r\n\r\n", bytes.len()).as_bytes())
        .await
        .map_err(io)?;
    writer.write_all(&bytes).await.map_err(io)?;
    writer.flush().await.map_err(io)
}
async fn frame(reader: &mut ChildStdout) -> Result<Value> {
    let mut header = Vec::new();
    while !header.ends_with(b"\r\n\r\n") {
        if header.len() >= 8192 {
            return Err(error(ErrorKind::Tool, "LSP header exceeds budget"));
        }
        header.push(reader.read_u8().await.map_err(io)?);
    }
    let text =
        std::str::from_utf8(&header).map_err(|_| error(ErrorKind::Tool, "invalid LSP header"))?;
    let lengths = text
        .lines()
        .filter_map(|l| l.split_once(':'))
        .filter(|(k, _)| k.eq_ignore_ascii_case("Content-Length"))
        .collect::<Vec<_>>();
    if lengths.len() != 1 {
        return Err(error(ErrorKind::Tool, "LSP frame needs one content length"));
    }
    let n: usize = lengths[0]
        .1
        .trim()
        .parse()
        .map_err(|_| error(ErrorKind::Tool, "invalid LSP length"))?;
    if n > 4 * 1024 * 1024 {
        return Err(error(ErrorKind::Tool, "LSP frame exceeds budget"));
    }
    let mut bytes = vec![0; n];
    reader.read_exact(&mut bytes).await.map_err(io)?;
    serde_json::from_slice(&bytes).map_err(|_| error(ErrorKind::Tool, "invalid LSP JSON"))
}
fn fail_pending(state: &State) {
    for (_, tx) in std::mem::take(&mut *state.pending.lock().unwrap()) {
        let _ = tx.send(Err(error(ErrorKind::Tool, "LSP server exited")));
    }
}
async fn receive(state: Arc<State>, mut reader: ChildStdout) -> Result<()> {
    loop {
        let message = frame(&mut reader).await?;
        if let Some(method) = message["method"].as_str() {
            {
                let mut logs = state.logs.lock().unwrap();
                if logs.len() >= 128 {
                    logs.pop_front();
                }
                logs.push_back(format!("server method {method} id={}", message["id"]));
            }
            if method == "window/logMessage" || method == "window/showMessage" {
                let mut logs = state.logs.lock().unwrap();
                if logs.len() >= 128 {
                    logs.pop_front();
                }
                logs.push_back(
                    message["params"]["message"]
                        .as_str()
                        .unwrap_or("")
                        .chars()
                        .take(4096)
                        .collect(),
                );
            }
            if !message["id"].is_null() {
                let result = match method {
                    "workspace/configuration" => json!(message["params"]["items"]
                        .as_array()
                        .map(|v| v
                            .iter()
                            .map(|item| {
                                let mut value = &state.settings;
                                if let Some(section) = item["section"].as_str() {
                                    for key in section.split('.') {
                                        value = &value[key];
                                    }
                                }
                                if value.is_null() {
                                    json!({})
                                } else {
                                    value.clone()
                                }
                            })
                            .collect::<Vec<_>>())
                        .unwrap_or_default()),
                    "workspace/workspaceFolders" => {
                        json!([{"uri":url::Url::from_directory_path(&state.root).unwrap().to_string(),"name":"workspace"}])
                    }
                    "window/workDoneProgress/create" => Value::Null,
                    "workspace/applyEdit" => {
                        json!({"applied":false,"failureReason":"server edits require the coding file tool gate"})
                    }
                    _ => {
                        send(&state,json!({"jsonrpc":"2.0","id":message["id"],"error":{"code":-32601,"message":"unsupported client request"}})).await?;
                        continue;
                    }
                };
                send(
                    &state,
                    json!({"jsonrpc":"2.0","id":message["id"],"result":result}),
                )
                .await?;
            } else if method == "textDocument/publishDiagnostics" {
                let p = &message["params"];
                if let Some(uri) = p["uri"].as_str() {
                    if valid_uri(&state, uri).is_err() {
                        continue;
                    }
                    let version = p["version"].as_i64();
                    let current = state
                        .documents
                        .lock()
                        .unwrap()
                        .get(uri)
                        .is_some_and(|d| Some(d.version) == version);
                    // Stale diagnostics never replace an accepted current version.
                    if version.is_some() && !current {
                        continue;
                    }
                    let all = p["diagnostics"].as_array().cloned().unwrap_or_default();
                    let mut cache = state.diagnostics.lock().unwrap();
                    if cache.len() >= 256 && !cache.contains_key(uri) {
                        if let Some(first) = cache.keys().next().cloned() {
                            cache.remove(&first);
                        }
                    }
                    cache.insert(
                        uri.into(),
                        Diagnostics {
                            uri: uri.into(),
                            version,
                            current,
                            items: all.iter().take(1000).cloned().collect(),
                            truncated: all.len() > 1000,
                        },
                    );
                }
            }
        } else if let Some(id) = message["id"].as_u64() {
            if let Some(tx) = state.pending.lock().unwrap().remove(&id) {
                let _ = tx.send(if message.get("error").is_some() {
                    Err(error(ErrorKind::Tool, "LSP request rejected"))
                } else {
                    Ok(message["result"].clone())
                });
            }
        }
    }
}
fn valid_uri(state: &State, uri: &str) -> Result<PathBuf> {
    let path = url::Url::parse(uri)
        .ok()
        .and_then(|u| u.to_file_path().ok())
        .ok_or_else(|| error(ErrorKind::InvalidInput, "local file URI required"))?;
    state.workspace.resolve(&state.ctx, &path, true)
}
impl LspSession {
    async fn start(
        workspace: WorkspaceService,
        ctx: &ToolExecutionContext,
        config: LspConfig,
        k: String,
    ) -> Result<Arc<Self>> {
        let root = workspace.resolve(ctx, &config.root, false)?;
        if !root.is_dir() || !config.executable.is_absolute() {
            return Err(error(
                ErrorKind::InvalidInput,
                "invalid LSP executable/root",
            ));
        }
        let (program, args) = workspace.command(ctx, &config.executable, &config.args)?;
        let mut command = Command::new(&program);
        command
            .args(&args)
            .current_dir(&root)
            .env_clear()
            .envs(&config.env)
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .kill_on_drop(true);
        grouped(&mut command)?;
        let mut child = command.spawn().map_err(io)?;
        let group = ProcessGroup::new(child.id().unwrap());
        let state = Arc::new(State {
            logs: Mutex::new(std::collections::VecDeque::new()),
            pending: Mutex::new(BTreeMap::new()),
            documents: Mutex::new(BTreeMap::new()),
            diagnostics: Mutex::new(BTreeMap::new()),
            writer: tokio::sync::Mutex::new(child.stdin.take().unwrap()),
            next: AtomicU64::new(1),
            sync_lock: tokio::sync::Mutex::new(()),
            capabilities: Mutex::new(Value::Null),
            workspace,
            ctx: ctx.clone(),
            root: root.clone(),
            settings: config.settings.clone(),
        });
        let reader = child.stdout.take().unwrap();
        let mut stderr = child.stderr.take().unwrap();
        let stop = Cancellation::default();
        let worker_stop = stop.clone();
        let (done, rx) = watch::channel(false);
        let shared = state.clone();
        tokio::spawn(async move {
            let mut read = tokio::spawn(receive(shared.clone(), reader));
            let log_state = shared.clone();
            let drain = tokio::spawn(async move {
                let mut b = [0; 8192];
                while let Ok(n) = stderr.read(&mut b).await {
                    if n == 0 {
                        break;
                    }
                    let mut logs = log_state.logs.lock().unwrap();
                    if logs.len() >= 128 {
                        logs.pop_front();
                    }
                    logs.push_back(String::from_utf8_lossy(&b[..n]).into());
                }
            });
            let reader_ended = tokio::select! {_=worker_stop.cancelled()=>false,_=shared.ctx.cancel.cancelled()=>false,_=child.wait()=>false,_=&mut read=>true};
            group.kill();
            let _ = child.wait().await;
            if !reader_ended {
                read.abort();
                let _ = read.await;
            }
            drain.abort();
            let _ = drain.await;
            fail_pending(&shared);
            done.send_replace(true);
        });
        let session = Arc::new(Self {
            state,
            stop,
            done: rx,
            key: k,
            language: config.language.clone(),
        });
        let initialized=session.request(ctx,"initialize",json!({"processId":std::process::id(),"rootUri":url::Url::from_directory_path(&root).unwrap().to_string(),"workspaceFolders":[{"uri":url::Url::from_directory_path(&root).unwrap().to_string(),"name":"workspace"}],"capabilities":{"general":{"positionEncodings":["utf-16"]},"textDocument":{"synchronization":{"dynamicRegistration":false},"publishDiagnostics":{"versionSupport":true},"diagnostic":{"dynamicRegistration":false,"relatedDocumentSupport":false}},"workspace":{"configuration":true,"workspaceFolders":true}},"initializationOptions":config.initialization_options}),Duration::from_secs(20)).await;
        match initialized {
            Ok(v) => {
                if v["capabilities"]["positionEncoding"]
                    .as_str()
                    .is_some_and(|s| s != "utf-16")
                {
                    session.close().await?;
                    return Err(error(
                        ErrorKind::Unsupported,
                        "LSP position encoding must be UTF-16",
                    ));
                }
                *session.state.capabilities.lock().unwrap() = v["capabilities"].clone();
                session.notify("initialized", json!({})).await?;
                session
                    .notify(
                        "workspace/didChangeConfiguration",
                        json!({"settings":config.settings}),
                    )
                    .await?;
                Ok(session)
            }
            Err(e) => {
                session.close().await?;
                Err(e)
            }
        }
    }
    fn validate(&self, ctx: &ToolExecutionContext) -> Result<()> {
        self.state.workspace.snapshot(ctx)?;
        if ctx.identity != self.state.ctx.identity || ctx.workspace != self.state.ctx.workspace {
            return Err(error(ErrorKind::Conflict, "LSP session ownership mismatch"));
        }
        if *self.done.borrow() {
            return Err(error(ErrorKind::Tool, "LSP server stopped"));
        }
        Ok(())
    }
    pub async fn request(
        &self,
        ctx: &ToolExecutionContext,
        method: &str,
        params: Value,
        timeout: Duration,
    ) -> Result<Value> {
        self.validate(ctx)?;
        let deadline = tokio::time::Instant::now()
            .checked_add(timeout)
            .ok_or_else(|| error(ErrorKind::InvalidInput, "invalid LSP deadline"))?;
        let deadline = ctx.deadline.map_or(deadline, |d| d.min(deadline));
        let id = self.state.next.fetch_add(1, Ordering::Relaxed);
        let (tx, rx) = oneshot::channel();
        {
            let mut pending = self.state.pending.lock().unwrap();
            if pending.len() >= 128 {
                return Err(error(
                    ErrorKind::Conflict,
                    "LSP pending request budget exceeded",
                ));
            }
            pending.insert(id, tx);
        }
        let _pending = PendingGuard(self.state.clone(), id);
        let result = async {
            send(
                &self.state,
                json!({"jsonrpc":"2.0","id":id,"method":method,"params":params}),
            )
            .await?;
            rx.await
                .map_err(|_| error(ErrorKind::Tool, "LSP response channel closed"))?
        };
        let result = tokio::select! {biased;_=ctx.cancel.cancelled()=>Err(error(ErrorKind::Cancelled,"LSP request cancelled")),_=tokio::time::sleep_until(deadline)=>Err(error(ErrorKind::Deadline,"LSP request timed out")),v=result=>v};
        self.state.pending.lock().unwrap().remove(&id);
        if result.is_err() {
            let _ = tokio::time::timeout(
                Duration::from_millis(250),
                self.notify("$/cancelRequest", json!({"id":id})),
            )
            .await;
        }
        result
    }
    async fn notify(&self, method: &str, params: Value) -> Result<()> {
        tokio::time::timeout(
            Duration::from_secs(5),
            send(
                &self.state,
                json!({"jsonrpc":"2.0","method":method,"params":params}),
            ),
        )
        .await
        .map_err(|_| error(ErrorKind::Deadline, "LSP write timeout"))?
    }
    pub fn logs(&self) -> Vec<String> {
        self.state.logs.lock().unwrap().iter().cloned().collect()
    }
    pub fn capabilities(&self) -> Value {
        self.state.capabilities.lock().unwrap().clone()
    }
    pub async fn sync(
        &self,
        ctx: &ToolExecutionContext,
        path: &Path,
        language: &str,
        text: &str,
    ) -> Result<Document> {
        let caps = self.capabilities();
        let sync = &caps["textDocumentSync"];
        if sync.is_null() || *sync == json!(0) || sync["change"] == json!(0) {
            return Err(error(
                ErrorKind::Unsupported,
                "server does not advertise document synchronization",
            ));
        }
        let _sync = self.state.sync_lock.lock().await;
        self.validate(ctx)?;
        let path = self.state.workspace.resolve(ctx, path, true)?;
        let uri = url::Url::from_file_path(path)
            .map_err(|_| error(ErrorKind::InvalidInput, "invalid document URI"))?
            .to_string();
        let previous = self.state.documents.lock().unwrap().get(&uri).cloned();
        let document = Document {
            version: previous.as_ref().map_or(1, |d| d.version + 1),
            content_revision: revision(text.as_bytes()),
            language: language.into(),
        };
        if self.state.documents.lock().unwrap().len() >= 256 && previous.is_none() {
            return Err(error(
                ErrorKind::InvalidInput,
                "LSP open document budget exceeded",
            ));
        }
        self.state
            .documents
            .lock()
            .unwrap()
            .insert(uri.clone(), document.clone());
        self.state.diagnostics.lock().unwrap().remove(&uri);
        let sent = if previous.is_none() {
            self.notify("textDocument/didOpen",json!({"textDocument":{"uri":uri,"languageId":language,"version":document.version,"text":text}})).await
        } else {
            self.notify("textDocument/didChange",json!({"textDocument":{"uri":uri,"version":document.version},"contentChanges":[{"text":text}]})).await
        };
        if let Err(e) = sent {
            self.state.documents.lock().unwrap().remove(&uri);
            return Err(e);
        }
        Ok(document)
    }
    pub async fn saved(&self, ctx: &ToolExecutionContext, path: &Path) -> Result<()> {
        self.validate(ctx)?;
        let uri = self.uri(ctx, path)?;
        self.notify("textDocument/didSave", json!({"textDocument":{"uri":uri}}))
            .await
    }
    fn uri(&self, ctx: &ToolExecutionContext, path: &Path) -> Result<String> {
        self.validate(ctx)?;
        url::Url::from_file_path(self.state.workspace.resolve(ctx, path, true)?)
            .map(|u| u.to_string())
            .map_err(|_| error(ErrorKind::InvalidInput, "invalid URI"))
    }
    pub async fn close_document(&self, ctx: &ToolExecutionContext, path: &Path) -> Result<()> {
        let uri = self.uri(ctx, path)?;
        self.notify("textDocument/didClose", json!({"textDocument":{"uri":uri}}))
            .await?;
        self.state.documents.lock().unwrap().remove(&uri);
        self.state.diagnostics.lock().unwrap().remove(&uri);
        Ok(())
    }
    pub async fn query(
        &self,
        ctx: &ToolExecutionContext,
        kind: &str,
        path: &Path,
        line: u32,
        utf16_character: u32,
    ) -> Result<Value> {
        let (method, cap) = match kind {
            "definition" => ("textDocument/definition", "definitionProvider"),
            "references" => ("textDocument/references", "referencesProvider"),
            "hover" => ("textDocument/hover", "hoverProvider"),
            "symbol" => ("textDocument/documentSymbol", "documentSymbolProvider"),
            _ => return Err(error(ErrorKind::InvalidInput, "unknown LSP query")),
        };
        if self
            .capabilities()
            .get(cap)
            .is_none_or(|v| v.is_null() || *v == Value::Bool(false))
        {
            return Err(error(
                ErrorKind::Unsupported,
                "server does not advertise this query",
            ));
        }
        let uri = self.uri(ctx, path)?;
        let value=self.request(ctx,method,json!({"textDocument":{"uri":uri},"position":{"line":line,"character":utf16_character},"context":{"includeDeclaration":true}}),Duration::from_secs(15)).await?;
        fn validate_locations(state: &State, v: &Value) -> Result<()> {
            match v {
                Value::Object(m) => {
                    for (k, v) in m {
                        if (k == "uri" || k == "targetUri") && v.is_string() {
                            valid_uri(state, v.as_str().unwrap())?;
                        } else {
                            validate_locations(state, v)?;
                        }
                    }
                }
                Value::Array(a) => {
                    for v in a {
                        validate_locations(state, v)?;
                    }
                }
                _ => {}
            }
            Ok(())
        }
        validate_locations(&self.state, &value)?;
        Ok(value)
    }
    /// Pull diagnostics when advertised (LSP 3.17). Associate the response only
    /// with the document version that was current when the request started.
    pub async fn pull_diagnostics(
        &self,
        ctx: &ToolExecutionContext,
        path: &Path,
    ) -> Result<Option<Diagnostics>> {
        if self.capabilities()["diagnosticProvider"].is_null() {
            return Ok(None);
        }
        let uri = self.uri(ctx, path)?;
        let version = self
            .state
            .documents
            .lock()
            .unwrap()
            .get(&uri)
            .map(|d| d.version)
            .ok_or_else(|| {
                error(
                    ErrorKind::InvalidInput,
                    "open document before pulling diagnostics",
                )
            })?;
        let result=self.request(ctx,"textDocument/diagnostic",json!({"textDocument":{"uri":uri},"identifier":self.capabilities()["diagnosticProvider"]["identifier"]}),Duration::from_secs(15)).await?;
        if self
            .state
            .documents
            .lock()
            .unwrap()
            .get(&uri)
            .map(|d| d.version)
            != Some(version)
        {
            return Err(error(
                ErrorKind::Conflict,
                "document changed during diagnostics request",
            ));
        }
        if result["kind"] == "unchanged" {
            return Ok(self.state.diagnostics.lock().unwrap().get(&uri).cloned());
        }
        let items = result["items"]
            .as_array()
            .ok_or_else(|| error(ErrorKind::Tool, "invalid pull diagnostics report"))?;
        let d = Diagnostics {
            uri: uri.clone(),
            version: Some(version),
            current: true,
            items: items.iter().take(1000).cloned().collect(),
            truncated: items.len() > 1000,
        };
        self.state
            .diagnostics
            .lock()
            .unwrap()
            .insert(uri, d.clone());
        Ok(Some(d))
    }
    pub fn diagnostics(&self, ctx: &ToolExecutionContext) -> Result<Vec<Diagnostics>> {
        self.validate(ctx)?;
        Ok(self
            .state
            .diagnostics
            .lock()
            .unwrap()
            .values()
            .cloned()
            .collect())
    }
    pub async fn cancel_for(&self, ctx: &ToolExecutionContext) -> Result<()> {
        if ctx.identity != self.state.ctx.identity || ctx.workspace != self.state.ctx.workspace {
            return Err(error(
                ErrorKind::Conflict,
                "LSP cancellation owner mismatch",
            ));
        }
        self.close().await
    }
    pub async fn close(&self) -> Result<()> {
        self.stop.cancel();
        let mut done = self.done.clone();
        if !*done.borrow() {
            done.wait_for(|v| *v)
                .await
                .map_err(|_| error(ErrorKind::RecoveryRequired, "LSP teardown unconfirmed"))?;
        }
        Ok(())
    }
    pub async fn shutdown(&self, ctx: &ToolExecutionContext) -> Result<()> {
        let _ = self
            .request(ctx, "shutdown", Value::Null, Duration::from_secs(2))
            .await;
        let _ = self.notify("exit", Value::Null).await;
        self.close().await
    }
}
#[derive(Clone)]
pub struct LspService {
    workspace: WorkspaceService,
    sessions: Arc<tokio::sync::Mutex<BTreeMap<String, Arc<LspSession>>>>,
}
impl LspService {
    pub fn new(workspace: WorkspaceService) -> Self {
        Self {
            workspace,
            sessions: Arc::new(tokio::sync::Mutex::new(BTreeMap::new())),
        }
    }
    pub async fn acquire(
        &self,
        ctx: &ToolExecutionContext,
        config: LspConfig,
    ) -> Result<Arc<LspSession>> {
        self.workspace.snapshot(ctx)?;
        let k = format!(
            "{}:{}",
            key(&ctx.identity),
            revision(&serde_json::to_vec(&config).unwrap())
        );
        let mut sessions = self.sessions.lock().await;
        if let Some(s) = sessions.get(&k) {
            if !*s.done.borrow() {
                return Ok(s.clone());
            }
            sessions.remove(&k);
        }
        let session = LspSession::start(self.workspace.clone(), ctx, config, k.clone()).await?;
        sessions.insert(k, session.clone());
        Ok(session)
    }
    pub async fn status(&self, ctx: &ToolExecutionContext) -> Result<Vec<LspServerStatus>> {
        self.workspace.snapshot(ctx)?;
        let sessions = self.sessions.lock().await;
        Ok(sessions
            .values()
            .filter(|s| s.state.ctx.identity == ctx.identity)
            .map(|s| LspServerStatus {
                key: s.key.clone(),
                language: s.language.clone(),
                root: s.state.root.clone(),
                running: !*s.done.borrow(),
                open_documents: s.state.documents.lock().unwrap().len(),
                pending_requests: s.state.pending.lock().unwrap().len(),
                client_references: Arc::strong_count(s).saturating_sub(1),
            })
            .collect())
    }
    pub async fn sync_file(
        &self,
        ctx: &ToolExecutionContext,
        path: &Path,
    ) -> Result<Vec<Document>> {
        let (_, bytes) =
            crate::tools::files::FileService::new(self.workspace.clone()).bytes(ctx, path)?;
        let text = std::str::from_utf8(&bytes)
            .map_err(|_| error(ErrorKind::Unsupported, "LSP document must be UTF-8"))?;
        let sessions = self
            .sessions
            .lock()
            .await
            .values()
            .filter(|s| s.state.ctx.identity == ctx.identity && path.starts_with(&s.state.root))
            .cloned()
            .collect::<Vec<_>>();
        let mut versions = vec![];
        for s in sessions {
            versions.push(s.sync(ctx, path, &s.language, text).await?);
            s.saved(ctx, path).await?;
            s.pull_diagnostics(ctx, path).await?;
        }
        Ok(versions)
    }
    pub async fn quiesce(&self, identity: &RunIdentity) -> Result<()> {
        let mut sessions = self.sessions.lock().await;
        let keys = sessions
            .iter()
            .filter(|(_, s)| s.state.ctx.identity == *identity)
            .map(|(k, _)| k.clone())
            .collect::<Vec<_>>();
        for k in keys {
            if let Some(s) = sessions.remove(&k) {
                s.close().await?;
            }
        }
        Ok(())
    }
}
