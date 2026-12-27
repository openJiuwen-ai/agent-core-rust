//! StdioMcpClient — stdio-transport MCP client backed by the `rmcp` crate.
//!
//! Mirrors Python `openjiuwen.core.foundation.tool.mcp.client.stdio_client.StdioClient`:
//! spawns the server subprocess (npx/uvx/direct binary), establishes a JSON-RPC
//! session over the child's stdin/stdout, and exposes `list_tools` / `call_tool`.
//!
//! Lifecycle: `connect` spawns the child + starts the rmcp service; the
//! `RunningService` (and its JoinHandle) live inside an `Option` behind a
//! `Mutex` (one client = one session; concurrent calls are serialized, matching
//! the MCP request/response model). `disconnect` cancels the cancellation
//! token + waits for the service task to drop, which kills the child.

use std::sync::Mutex;

use async_trait::async_trait;
use rmcp::model::{CallToolRequestParams, TaskSupport, Tool};
use rmcp::serve_client;
use rmcp::service::{RoleClient, RunningService};
use rmcp::transport::TokioChildProcess;
use rmcp::Peer;
use tokio::process::Command;

use super::task::mcp_task_tool_cards::register_task_support;
use super::{McpClient, McpServerConfig, McpToolCard, McpToolResult};
use crate::common::exception::{build_error, BaseError, StatusCode};
use crate::common::schema::BaseCard;

/// Stdio-transport MCP client.
///
/// One `StdioMcpClient` = one server subprocess + one rmcp session. The
/// session is shared across calls via the inner `Mutex<Option<Session>>`.
pub struct StdioMcpClient {
    config: McpServerConfig,
    strict_errors: bool,
    /// The running service (owns the peer + child + JoinHandle). `None` when
    /// disconnected. Mutex because every call needs a peer clone (cheap —
    /// Peer is internally Arc-backed and Clone).
    session: Mutex<Option<Session>>,
}

/// Held session: the running service (which owns the peer, child process,
/// and the background task JoinHandle). Dropping it cancels the token +
/// reaps the child (kill_on_drop).
struct Session {
    service: RunningService<RoleClient, ()>,
}

impl StdioMcpClient {
    pub fn new(config: McpServerConfig) -> Self {
        Self {
            config,
            strict_errors: false,
            session: Mutex::new(None),
        }
    }

    /// Opt in to runtime error propagation; ordinary clients retain legacy MCP content results.
    pub fn with_strict_errors(mut self) -> Self {
        self.strict_errors = true;
        self
    }

    /// Build the tokio Command from config.params {command, args, env, cwd}.
    fn build_command(&self) -> Result<Command, BaseError> {
        let command = self
            .config
            .params
            .get("command")
            .and_then(|v| v.as_str())
            .ok_or_else(|| {
                build_error(
                    StatusCode::ConfigError,
                    format!(
                        "stdio MCP server '{}' missing params.command",
                        self.config.server_name
                    ),
                )
            })?;

        let mut cmd = Command::new(command);

        if let Some(args) = self.config.params.get("args").and_then(|v| v.as_array()) {
            for arg in args {
                if let Some(s) = arg.as_str() {
                    cmd.arg(s);
                }
            }
        }

        if let Some(env) = self.config.params.get("env").and_then(|v| v.as_object()) {
            for (k, v) in env {
                if let Some(s) = v.as_str() {
                    cmd.env(k, s);
                }
            }
        }

        if let Some(cwd) = self.config.params.get("cwd").and_then(|v| v.as_str()) {
            cmd.current_dir(cwd);
        }

        // MCP stdio: child writes JSON-RPC to stdout, reads from stdin.
        // TokioChildProcess takes stdin/stdout itself; ensure they're piped.
        cmd.stdin(std::process::Stdio::piped())
            .stdout(std::process::Stdio::piped())
            .stderr(std::process::Stdio::inherit())
            .kill_on_drop(true);

        Ok(cmd)
    }

    /// Resolve a configured server (command) by name, for diagnostics.
    fn command_summary(&self) -> String {
        self.config
            .params
            .get("command")
            .and_then(|v| v.as_str())
            .unwrap_or("<missing>")
            .to_string()
    }
}

#[async_trait]
impl McpClient for StdioMcpClient {
    async fn connect(&self, retry_times: u32, _timeout: f32) -> Result<bool, BaseError> {
        // Spawn + serve. Retries: re-attempt on spawn/serve failure, except
        // permanent errors (ENOENT / missing command) which never succeed on
        // retry and only inflate cold-start fan-out latency.
        let mut last_err: Option<String> = None;
        for attempt in 0..=retry_times {
            if attempt > 0 {
                log::debug!(
                    "MCP stdio connect retry {}/{} for server '{}'",
                    attempt,
                    retry_times,
                    self.config.server_name
                );
            }
            match self.try_connect_once().await {
                Ok(()) => return Ok(true),
                Err(e) => {
                    let msg = e.message().to_string();
                    log::warn!(
                        "MCP stdio connect attempt {} failed for server '{}': {}",
                        attempt + 1,
                        self.config.server_name,
                        msg
                    );
                    let permanent = msg.contains("No such file or directory")
                        || msg.contains("os error 2")
                        || msg.contains("program not found")
                        || msg.contains("The system cannot find the file");
                    last_err = Some(msg);
                    if permanent {
                        break;
                    }
                }
            }
        }
        Err(build_error(
            StatusCode::ToolExecutionError,
            format!(
                "MCP stdio connect failed for server '{}' (command={}): {}",
                self.config.server_name,
                self.command_summary(),
                last_err.unwrap_or_default()
            ),
        ))
    }

    async fn disconnect(&self, _timeout: f32) -> Result<bool, BaseError> {
        // Take the RunningService out of the slot (Option::take) so we own it,
        // then call `.cancel().await` — this cancels the CancellationToken AND
        // awaits the background task's JoinHandle. Awaiting the join is the
        // critical part: the transport (which owns the `tokio::process::Child`
        // with kill_on_drop=true) lives on the background task's stack, so it
        // is only dropped once that task observes cancellation and returns.
        //
        // NB: merely dropping RunningService (the old impl) does NOT work —
        // RunningService has no Drop impl; dropping it detaches the JoinHandle
        // (task keeps running) and never drops the transport, so the child is
        // never killed. That leaks one subprocess per disconnect. Caught by
        // stress_connect_disconnect_no_leak (task #109).
        let taken = {
            let mut session = self.session.lock().map_err(|e| {
                build_error(StatusCode::ToolExecutionError, format!("session lock: {e}"))
            })?;
            session.take()
        };
        if let Some(s) = taken {
            // cancel() consumes self: cancels token + awaits JoinHandle. When
            // the task ends it drops the transport → drops the Child → SIGKILL.
            if let Err(e) = s.service.cancel().await {
                log::warn!(
                    "MCP stdio cancel join error for server '{}': {}",
                    self.config.server_name,
                    e
                );
            }
            log::info!(
                "MCP stdio disconnected: server='{}'",
                self.config.server_name
            );
        }
        Ok(true)
    }

    async fn list_tools(&self, _timeout: f32) -> Result<Vec<McpToolCard>, BaseError> {
        use super::client::mcp_list_tools_meta::{list_all, snapshot_for};
        let snapshot = snapshot_for(&self.config.server_id);
        let peer = self.peer()?;
        let tools = list_all(&peer, snapshot).await.map_err(|e| {
            build_error(
                StatusCode::ToolExecutionError,
                format!(
                    "MCP list_tools failed for server '{}': {}",
                    self.config.server_name, e
                ),
            )
        })?;
        let cards = tools
            .into_iter()
            .map(|t: Tool| {
                let name = t.name.to_string();
                let description = t.description.clone().unwrap_or_default();
                register_native_task_support(
                    &self.config.server_id,
                    &self.config.server_name,
                    &name,
                    resolve_tool_task_support(&t),
                );
                McpToolCard {
                    base: BaseCard::with_id("", &name, &description),
                    server_name: self.config.server_name.clone(),
                    server_id: self.config.server_id.clone(),
                    input_params: serde_json::to_value(&*t.input_schema)
                        .unwrap_or(serde_json::Value::Null),
                }
            })
            .collect();
        Ok(cards)
    }

    async fn call_tool(
        &self,
        tool_name: &str,
        arguments: &serde_json::Value,
        _timeout: f32,
    ) -> Result<McpToolResult, BaseError> {
        let peer = self.peer()?;
        let args_obj = match arguments {
            serde_json::Value::Object(m) => Some(m.clone()),
            serde_json::Value::Null => None,
            _ => {
                // Non-object arguments: MCP tools expect a JSON object of
                // named params. Coerce by wrapping in a "value" key.
                let mut map = serde_json::Map::new();
                map.insert("value".to_string(), arguments.clone());
                Some(map)
            }
        };
        // rmcp 1.7: peer.call_tool takes CallToolRequestParams directly (the
        // method! macro wraps it in a Request internally). Builder is
        // new(name).with_arguments(args) — only attach args when present.
        let mut params = CallToolRequestParams::new(tool_name.to_string());
        if let Some(args) = args_obj {
            params = params.with_arguments(args);
        }
        let result = peer.call_tool(params).await.map_err(|e| {
            build_error(
                StatusCode::ToolExecutionError,
                format!(
                    "MCP call_tool '{}' failed on server '{}': {}",
                    tool_name, self.config.server_name, e
                ),
            )
        })?;
        if self.strict_errors && result.is_error == Some(true) {
            return Err(build_error(
                StatusCode::ToolExecutionError,
                "MCP tool returned isError",
            ));
        }
        Ok(extract_result_content(result))
    }

    fn server_path(&self) -> &str {
        &self.config.server_path
    }

    async fn send_custom_request(
        &self,
        method: &str,
        params: &serde_json::Value,
        _timeout: f32,
    ) -> Result<serde_json::Value, BaseError> {
        use rmcp::model::{ClientRequest, CustomRequest, ServerResult};

        let peer = self.peer()?;
        let req = ClientRequest::CustomRequest(CustomRequest::new(
            method.to_string(),
            if params.is_null() {
                None
            } else {
                Some(params.clone())
            },
        ));
        let result = peer.send_request(req).await.map_err(|e| {
            build_error(
                StatusCode::ToolMcpExecutionError,
                format!(
                    "MCP send_custom '{}' failed on server '{}': {}",
                    method, self.config.server_name, e
                ),
            )
        })?;
        match result {
            ServerResult::CustomResult(c) => Ok(c.0),
            other => Ok(serde_json::to_value(other).unwrap_or(serde_json::Value::Null)),
        }
    }
}

/// Register `execution.taskSupport` from an rmcp tool listing under the
/// composite tool id used by `ResourceMgr` / `McpTaskToolCards.upgrade`.
fn register_native_task_support(
    server_id: &str,
    server_name: &str,
    tool_name: &str,
    task_support: Option<TaskSupport>,
) {
    let Some(task_support) = task_support else {
        return;
    };
    let support = match task_support {
        TaskSupport::Required => "required",
        TaskSupport::Optional => "optional",
        // Java SdkMcpClient registers whatever `resolveTaskSupport` resolves
        // (unconditionally, `forbidden` string included); rust mirrors that
        // instead of pre-filtering - the registry keeps the Java-identical
        // intermediate state and consumers resolve `forbidden` downstream.
        TaskSupport::Forbidden => "forbidden",
    };
    let tool_id = format!("{server_id}.{server_name}.{tool_name}");
    register_task_support(&tool_id, support);
}

/// Resolve task support from a tool listing, mirroring Java
/// `McpTaskMetadata`: top-level `execution.taskSupport` wins, then the
/// `_meta.execution.taskSupport` fallback that some servers/Java SDKs emit.
fn resolve_tool_task_support(tool: &Tool) -> Option<TaskSupport> {
    if let Some(task_support) = tool
        .execution
        .as_ref()
        .and_then(|execution| execution.task_support)
    {
        return Some(task_support);
    }
    let meta = tool.meta.as_ref()?;
    let execution = meta.0.get("execution")?;
    let raw = execution.get("taskSupport")?;
    serde_json::from_value(raw.clone()).ok()
}

impl StdioMcpClient {
    /// One connect attempt: build command, hand to rmcp (which spawns the
    /// child + owns it), serve, store session.
    async fn try_connect_once(&self) -> Result<(), BaseError> {
        let mut cmd = self.build_command()?;
        // rmcp 1.7: TokioChildProcess::new takes an owned Command (impl
        // Into<CommandWrap>); it spawns the child itself and OWNS it (the
        // child lives inside the transport → the RunningService).
        let transport = TokioChildProcess::new(cmd).map_err(|e| {
            build_error(
                StatusCode::ToolExecutionError,
                format!(
                    "spawn MCP server '{}' (command={}): {}",
                    self.config.server_name,
                    self.command_summary(),
                    e
                ),
            )
        })?;
        self.connect_transport(transport).await
    }

    /// Connect a host-spawned transport with explicit cwd/environment and lifecycle supervision.
    /// The host retains responsibility for process-group cleanup.
    pub async fn connect_transport(&self, transport: TokioChildProcess) -> Result<(), BaseError> {
        // rmcp 1.7: serve_client((), transport) — () impls ClientHandler →
        // Service<RoleClient>. Returns RunningService<RoleClient, ()> or
        // ClientInitializeError (spawn/initialize failure).
        let service = serve_client((), transport).await.map_err(|e| {
            build_error(
                StatusCode::ToolExecutionError,
                format!(
                    "MCP serve failed for server '{}': {}",
                    self.config.server_name, e
                ),
            )
        })?;

        let mut session = self.session.lock().map_err(|e| {
            build_error(StatusCode::ToolExecutionError, format!("session lock: {e}"))
        })?;
        *session = Some(Session { service });
        log::info!(
            "MCP stdio connected: server='{}' command={}",
            self.config.server_name,
            self.command_summary()
        );
        Ok(())
    }

    /// Clone out a `Peer` (cheap — Peer is internally Arc-backed, derives Clone).
    /// Held only long enough to clone, so the Mutex is not held across .await.
    fn peer(&self) -> Result<Peer<RoleClient>, BaseError> {
        let session = self.session.lock().map_err(|e| {
            build_error(StatusCode::ToolExecutionError, format!("session lock: {e}"))
        })?;
        let sess = session.as_ref().ok_or_else(|| {
            build_error(
                StatusCode::ToolExecutionError,
                format!("MCP not connected to server '{}'", self.config.server_name),
            )
        })?;
        Ok(sess.service.peer().clone())
    }
}

/// Extract a compact value from an rmcp `CallToolResult`, mirroring Python's
/// `extract_mcp_tool_result_content`: take the last content item; if it's
/// text, return the text; if image, return a placeholder; otherwise stringify.
pub fn extract_result_content(result: rmcp::model::CallToolResult) -> McpToolResult {
    use rmcp::model::RawContent;

    let content = result.content;
    if content.is_empty() {
        return McpToolResult::Text(String::new());
    }
    let item = &content[content.len() - 1];
    match &item.raw {
        RawContent::Text(t) => McpToolResult::Text(t.text.clone()),
        RawContent::Image(img) => McpToolResult::Other(format!(
            "[image content: {}, {} base64 chars]",
            img.mime_type,
            img.data.len()
        )),
        RawContent::Resource(r) => McpToolResult::Other(format!("{:?}", r)),
        // rmcp 1.7 added Audio + ResourceLink content variants — stringify.
        RawContent::Audio(a) => McpToolResult::Other(format!(
            "[audio content: {}, {} base64 chars]",
            a.mime_type,
            a.data.len()
        )),
        RawContent::ResourceLink(r) => McpToolResult::Other(format!("{:?}", r)),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::tools::mcp::NO_TIMEOUT;
    use rmcp::model::{TaskSupport, Tool};
    use std::collections::HashMap;

    fn make_config(command: &str, args: &[&str]) -> McpServerConfig {
        let mut params = HashMap::new();
        params.insert(
            "command".to_string(),
            serde_json::Value::String(command.to_string()),
        );
        params.insert(
            "args".to_string(),
            serde_json::Value::Array(
                args.iter()
                    .map(|a| serde_json::Value::String(a.to_string()))
                    .collect(),
            ),
        );
        McpServerConfig {
            server_id: "test".to_string(),
            server_name: "test-server".to_string(),
            server_path: "".to_string(),
            client_type: "stdio".to_string(),
            params,
            auth_headers: HashMap::new(),
            auth_query_params: HashMap::new(),
            verify_ssl: true,
            ssl_cert: None,
        }
    }

    #[test]
    fn build_command_uses_params() {
        let cfg = make_config("echo", &["hello"]);
        let client = StdioMcpClient::new(cfg);
        let cmd = client.build_command().unwrap();
        // No direct assertion on Command (it doesn't expose args), but it
        // should not error. The real test is the connect round-trip below
        // (skipped unless a real MCP server is on PATH).
        let _ = cmd;
    }

    #[test]
    fn resolve_tool_task_support_reads_meta_execution_fallback() {
        let raw = r#"{
            "name": "ui_agent",
            "description": "exec ui",
            "inputSchema": { "type": "object" },
            "_meta": { "execution": { "taskSupport": "required" } }
        }"#;
        let tool: Tool = serde_json::from_str(raw).expect("tool should parse");
        assert!(tool.execution.is_none());
        assert_eq!(
            resolve_tool_task_support(&tool),
            Some(TaskSupport::Required)
        );
    }

    #[test]
    fn build_command_missing_command_errors() {
        let mut params = HashMap::new();
        params.insert("args".to_string(), serde_json::Value::Array(vec![]));
        let cfg = McpServerConfig {
            server_id: "x".into(),
            server_name: "x".into(),
            server_path: "".into(),
            client_type: "stdio".into(),
            params,
            auth_headers: HashMap::new(),
            auth_query_params: HashMap::new(),
            verify_ssl: true,
            ssl_cert: None,
        };
        let client = StdioMcpClient::new(cfg);
        assert!(client.build_command().is_err());
    }

    #[test]
    fn extract_empty_content() {
        // rmcp 1.7: CallToolResult is #[non_exhaustive], so build via Default
        // rather than a struct literal. We only care that empty content → "".
        let result = rmcp::model::CallToolResult::default();
        let r = extract_result_content(result);
        assert_eq!(r.into_string(), "");
    }

    // ========================================================================
    // Stress tests (opt-in via #[ignore]; run with `cargo test -- --ignored`).
    //
    // These exercise the StdioMcpClient under load to surface the failure
    // modes that the happy-path unit tests above do NOT cover:
    //   - concurrent call_tool against one peer (rmcp JSON-RPC multiplexing)
    //   - repeated connect/disconnect cycles (subprocess reaping, no leaks)
    //   - many calls over a long-lived session (memory / fd growth)
    //
    // They require a real MCP server binary on PATH; the cheapest local one
    // is `mcp-server-time` (no network). Tests skip gracefully if missing.
    // These are deterministic and free (no LLM) — the right layer for the
    // infrastructure-stress portion of task #109.
    // ========================================================================

    /// True if the given binary is reachable on PATH (for test gating).
    fn server_on_path(name: &str) -> bool {
        std::process::Command::new(name)
            .arg("--help")
            .stdout(std::process::Stdio::null())
            .stderr(std::process::Stdio::null())
            .status()
            .is_ok()
    }

    /// Skip the calling test if `mcp-server-time` isn't installed.
    fn skip_if_no_time_server() -> Option<()> {
        if !server_on_path("mcp-server-time") {
            return Some(());
        }
        None
    }

    /// `mcp-server-time` config (local, no network — the lightest real server).
    fn time_config() -> McpServerConfig {
        make_config("mcp-server-time", &["--local-timezone=UTC"])
    }

    /// Count direct child processes of the current test process. A stable
    /// (low) count across connect/disconnect cycles means no subprocess leak.
    /// Best-effort: parses /proc on Linux.
    fn count_child_procs() -> usize {
        let own_pid = std::process::id();
        let mut count = 0;
        let entries = match std::fs::read_dir("/proc") {
            Ok(e) => e,
            Err(_) => return 0,
        };
        for e in entries.flatten() {
            let name = e.file_name();
            let name = match name.to_str() {
                Some(s) => s,
                None => continue,
            };
            let pid: u32 = match name.parse() {
                Ok(p) => p,
                Err(_) => continue,
            };
            if pid == own_pid {
                continue;
            }
            let stat = match std::fs::read_to_string(format!("/proc/{}/stat", pid)) {
                Ok(s) => s,
                Err(_) => continue,
            };
            // Field 4 (ppid) — indices after comm (which is in parens).
            let comm_end = match stat.rfind(')') {
                Some(i) => i,
                None => continue,
            };
            let rest: Vec<&str> = stat[comm_end + 2..].split_whitespace().collect();
            if rest.len() < 2 {
                continue;
            }
            if let Ok(ppid) = rest[1].parse::<u32>() {
                if ppid == own_pid {
                    count += 1;
                }
            }
        }
        count
    }

    /// Count surviving processes whose command line contains `needle`.
    /// Used to detect leaked MCP server children specifically (rather than
    /// comparing to a fragile baseline, which `cargo test`'s own helper
    /// children perturb). Best-effort: parses /proc/*/cmdline on Linux.
    fn count_procs_matching(needle: &str) -> usize {
        let own_pid = std::process::id();
        let mut count = 0;
        let entries = match std::fs::read_dir("/proc") {
            Ok(e) => e,
            Err(_) => return 0,
        };
        for e in entries.flatten() {
            let name = e.file_name();
            let name = match name.to_str() {
                Some(s) => s,
                None => continue,
            };
            let pid: u32 = match name.parse() {
                Ok(p) => p,
                Err(_) => continue,
            };
            if pid == own_pid {
                continue;
            }
            // /proc/<pid>/cmdline is NUL-separated args.
            let cmdline = match std::fs::read(format!("/proc/{}/cmdline", pid)) {
                Ok(c) => c,
                Err(_) => continue,
            };
            let cmdline_str = String::from_utf8_lossy(&cmdline);
            if cmdline_str.contains(needle) {
                count += 1;
            }
        }
        count
    }

    /// Stress 1 — concurrent call_tool against a single peer.
    ///
    /// The `peer()` helper clones the Peer (cheap, Arc-backed) and releases
    /// the session Mutex before awaiting the call, so N concurrent call_tool
    /// futures dispatch N in-flight JSON-RPC requests on one peer. This
    /// verifies rmcp multiplexes them without deadlock or cross-talk.
    #[tokio::test(flavor = "multi_thread", worker_threads = 4)]
    #[ignore = "stress: needs mcp-server-time on PATH"]
    async fn stress_concurrent_calls_one_peer() {
        if skip_if_no_time_server().is_some() {
            return;
        }
        let client = std::sync::Arc::new(StdioMcpClient::new(time_config()));
        assert!(client.connect(2, NO_TIMEOUT).await.unwrap());

        // list_tools once to confirm the session is live.
        let tools = client.list_tools(NO_TIMEOUT).await.unwrap();
        assert!(!tools.is_empty(), "time server should expose tools");

        // 32 concurrent get_current_time calls — each is independent.
        // peer() clones the Peer (cheap, Arc-backed) and releases the session
        // Mutex before awaiting, so all 32 dispatch in-flight JSON-RPC
        // requests on one peer. Arc<StdioMcpClient> because tokio::spawn
        // needs 'static.
        let n = 32;
        let mut handles = Vec::with_capacity(n);
        for _ in 0..n {
            let c = client.clone();
            handles.push(tokio::spawn(async move {
                c.call_tool(
                    "get_current_time",
                    &serde_json::json!({"timezone": "UTC"}),
                    NO_TIMEOUT,
                )
                .await
            }));
        }
        let mut ok = 0;
        for h in handles {
            let r = h.await.unwrap().unwrap();
            let s = r.into_string();
            if !s.is_empty() {
                ok += 1;
            }
        }
        assert_eq!(ok, n, "all {} concurrent calls should succeed", n);

        client.disconnect(NO_TIMEOUT).await.unwrap();
    }

    /// Stress 2 — repeated connect/disconnect cycles, assert no subprocess leak.
    ///
    /// Each connect spawns an `mcp-server-time` child; each disconnect must
    /// cancel the rmcp service (cancelling the token + awaiting the task,
    /// which drops the transport → kills the child). After N cycles the
    /// count of `mcp-server-time` processes should NOT have grown — a leak
    /// would leave orphaned children whose parent has moved on.
    ///
    /// This test is what caught the original disconnect bug: dropping
    /// RunningService without `.cancel().await` detaches the background task
    /// and never kills the child.
    ///
    /// We measure a DELTA (after - before) rather than asserting absolute 0,
    /// because `cargo test` runs sibling stress tests in parallel and those
    /// may legitimately have their own live `mcp-server-time` children. A
    /// delta of 0 means THIS test's 8 cycles leaked nothing.
    #[tokio::test(flavor = "multi_thread", worker_threads = 2)]
    #[ignore = "stress: needs mcp-server-time on PATH; run with --test-threads=1 for isolation"]
    async fn stress_connect_disconnect_no_leak() {
        if skip_if_no_time_server().is_some() {
            return;
        }
        let client = StdioMcpClient::new(time_config());

        let before = count_procs_matching("mcp-server-time");
        let cycles = 8;
        for _ in 0..cycles {
            assert!(client.connect(2, NO_TIMEOUT).await.unwrap());
            // One quick call so the session actually does work between cycles.
            let _ = client
                .call_tool(
                    "get_current_time",
                    &serde_json::json!({"timezone": "UTC"}),
                    NO_TIMEOUT,
                )
                .await
                .unwrap();
            assert!(client.disconnect(NO_TIMEOUT).await.unwrap());
        }
        // Give the OS a brief moment for the last SIGKILL to land (cancel().await
        // already waited for the task drop, which sends SIGKILL, but kernel
        // reaping of the dead process is technically async).
        tokio::time::sleep(std::time::Duration::from_millis(200)).await;
        let after = count_procs_matching("mcp-server-time");
        let delta = after as i64 - before as i64;
        assert_eq!(
            delta, 0,
            "subprocess leak: {} mcp-server-time procs before, {} after {} connect/disconnect cycles (delta {})",
            before, after, cycles, delta
        );
        // Silence unused warning for count_child_procs when only the matcher
        // variant is used here — keep the proc-counting helpers together.
        let _ = count_child_procs();
    }

    /// Stress 3 — many calls over one long-lived session (memory/fd growth).
    ///
    /// Keeps one session up for 200 sequential calls; asserts every call
    /// succeeds and the session stays usable. A regression in peer cloning
    /// or rmcp request state would surface as a mid-run failure.
    #[tokio::test(flavor = "multi_thread", worker_threads = 2)]
    #[ignore = "stress: needs mcp-server-time on PATH"]
    async fn stress_long_lived_session_many_calls() {
        if skip_if_no_time_server().is_some() {
            return;
        }
        let client = StdioMcpClient::new(time_config());
        assert!(client.connect(2, NO_TIMEOUT).await.unwrap());

        let n = 200;
        for i in 0..n {
            let r = client
                .call_tool(
                    "get_current_time",
                    &serde_json::json!({"timezone": "UTC"}),
                    NO_TIMEOUT,
                )
                .await
                .unwrap();
            assert!(!r.into_string().is_empty(), "call {} returned empty", i);
        }
        client.disconnect(NO_TIMEOUT).await.unwrap();
    }

    /// Stress 4 — call_tool on a disconnected client returns a clean error
    /// (no panic, no hang). The exception path matters because the ReAct
    /// loop relies on tool errors being surfaced as BaseError, not panics.
    #[tokio::test(flavor = "multi_thread", worker_threads = 1)]
    #[ignore = "stress: needs mcp-server-time on PATH"]
    async fn stress_call_after_disconnect_errors_cleanly() {
        if skip_if_no_time_server().is_some() {
            return;
        }
        let client = StdioMcpClient::new(time_config());
        assert!(client.connect(2, NO_TIMEOUT).await.unwrap());
        assert!(client.disconnect(NO_TIMEOUT).await.unwrap());

        let err = client
            .call_tool(
                "get_current_time",
                &serde_json::json!({"timezone": "UTC"}),
                NO_TIMEOUT,
            )
            .await;
        assert!(err.is_err(), "call after disconnect must error, not panic");
        let msg = err.unwrap_err().message().to_string();
        assert!(
            msg.contains("not connected"),
            "error should mention not-connected, got: {}",
            msg
        );
    }
}
