//! Scoped adapters reuse the core MCP client. Transport startup is host configuration.
use crate::{
    runtime::*,
    services::workspace::{error, io, key, revision, WorkspaceService},
    tools::{
        artifact,
        process::{grouped, ProcessGroup},
    },
};
use async_trait::async_trait;
use openjiuwen_core::foundation::tool::{
    mcp::{stdio_client::StdioMcpClient, McpClient, McpServerConfig},
    tool_card::ToolCard,
};
use serde_json::{json, Value};
use std::{collections::BTreeMap, path::PathBuf, process::Stdio, sync::Arc, time::Duration};
use tokio::{io::AsyncReadExt, process::Command};
struct Server {
    client: Arc<StdioMcpClient>,
    owner: RunIdentity,
    workspace: WorkspaceBinding,
    group: ProcessGroup,
    stderr: tokio::sync::Mutex<Option<tokio::task::JoinHandle<()>>>,
    closed: std::sync::atomic::AtomicBool,
    close_lock: tokio::sync::Mutex<()>,
}
impl Drop for Server {
    fn drop(&mut self) {
        self.group.kill();
        let client = self.client.clone();
        if let Ok(rt) = tokio::runtime::Handle::try_current() {
            rt.spawn(async move {
                let _ = client.disconnect(5.0).await;
            });
        }
    }
}
impl Server {
    async fn close(&self) -> Result<()> {
        let _close = self.close_lock.lock().await;
        self.closed.store(true, std::sync::atomic::Ordering::SeqCst);
        self.group.kill();
        tokio::time::timeout(Duration::from_secs(5), self.client.disconnect(5.0))
            .await
            .map_err(|_| error(ErrorKind::RecoveryRequired, "MCP shutdown timed out"))?
            .map_err(|_| error(ErrorKind::RecoveryRequired, "MCP shutdown unconfirmed"))?;
        if let Some(task) = self.stderr.lock().await.take() {
            task.await
                .map_err(|_| error(ErrorKind::Tool, "MCP stderr task failed"))?;
        }
        Ok(())
    }
}
pub struct McpTool {
    server: Arc<Server>,
    workspace: WorkspaceService,
    remote_name: String,
    card: ToolCard,
}
/// Stable policy name; transport ownership remains bound to the full run identity.
pub fn tool_name(server_name: &str, remote_name: &str) -> String {
    let namespace = revision(server_name.as_bytes());
    format!("mcp_{}_{}", &namespace[..12], remote_name)
}
impl McpTool {
    pub fn owner(&self) -> &RunIdentity {
        &self.server.owner
    }
    pub fn card(&self) -> &ToolCard {
        &self.card
    }
    pub async fn connect(
        workspace: WorkspaceService,
        ctx: &ToolExecutionContext,
        server_name: &str,
        program: PathBuf,
        args: Vec<String>,
        env: BTreeMap<String, String>,
    ) -> Result<Vec<Arc<Self>>> {
        workspace.snapshot(ctx)?;
        if !program.is_absolute() || server_name.is_empty() {
            return Err(error(
                ErrorKind::InvalidInput,
                "MCP requires explicit executable/server identity",
            ));
        }
        let server_id = revision(format!("{}:{server_name}", key(&ctx.identity)).as_bytes());
        let config:McpServerConfig=serde_json::from_value(json!({"server_id":server_id,"server_name":server_name,"server_path":"","client_type":"stdio","params":{}})).unwrap();
        let client = Arc::new(StdioMcpClient::new(config).with_strict_errors());
        let (program, args) = workspace.command(ctx, &program, &args)?;
        let mut command = Command::new(program);
        command
            .args(args)
            .current_dir(&ctx.workspace.cwd)
            .env_clear()
            .envs(env)
            .kill_on_drop(true);
        grouped(&mut command)?;
        let (transport, stderr) = rmcp::transport::TokioChildProcess::builder(command)
            .stderr(Stdio::piped())
            .spawn()
            .map_err(io)?;
        let group = ProcessGroup::new(
            transport
                .id()
                .ok_or_else(|| error(ErrorKind::Tool, "MCP child has no process id"))?,
        );
        let drain = tokio::spawn(async move {
            if let Some(mut stderr) = stderr {
                let mut bytes = [0; 8192];
                while let Ok(n) = stderr.read(&mut bytes).await {
                    if n == 0 {
                        break;
                    }
                }
            }
        });
        let server = Arc::new(Server {
            client: client.clone(),
            owner: ctx.identity.clone(),
            workspace: ctx.workspace.clone(),
            group,
            stderr: tokio::sync::Mutex::new(Some(drain)),
            closed: std::sync::atomic::AtomicBool::new(false),
            close_lock: tokio::sync::Mutex::new(()),
        });
        let deadline = ctx
            .deadline
            .map_or(tokio::time::Instant::now() + Duration::from_secs(15), |d| {
                d.min(tokio::time::Instant::now() + Duration::from_secs(15))
            });
        let connected = tokio::select! {biased;_=ctx.cancel.cancelled()=>Err(error(ErrorKind::Cancelled,"MCP startup cancelled")),_=tokio::time::sleep_until(deadline)=>Err(error(ErrorKind::Deadline,"MCP startup timed out")),r=client.connect_transport(transport)=>r.map_err(|_|error(ErrorKind::Tool,"MCP startup failed"))};
        if let Err(e) = connected {
            server.close().await?;
            return Err(e);
        }
        let cards = match tokio::time::timeout_at(deadline, client.list_tools(10.0)).await {
            Ok(Ok(cards)) => cards,
            _ => {
                server.close().await?;
                return Err(error(ErrorKind::Tool, "MCP tool discovery failed"));
            }
        };
        if cards.len() > 256 {
            server.close().await?;
            return Err(error(
                ErrorKind::InvalidInput,
                "MCP tool catalog exceeds budget",
            ));
        }
        Ok(cards
            .into_iter()
            .map(|c| {
                let name = tool_name(server_name, c.name());
                Arc::new(Self {
                    card: ToolCard::new(&name, &name, c.description())
                        .with_params(c.input_params.clone()),
                    remote_name: c.name().into(),
                    server: server.clone(),
                    workspace: workspace.clone(),
                })
            })
            .collect())
    }
    pub async fn close(&self) -> Result<()> {
        self.server.close().await
    }
}
#[async_trait]
impl ContextualTool for McpTool {
    fn name(&self) -> &str {
        self.card.name()
    }
    async fn invoke(&self, ctx: &ToolExecutionContext, args: Value) -> Result<Value> {
        self.workspace.snapshot(ctx)?;
        if ctx.identity != self.server.owner
            || ctx.workspace != self.server.workspace
            || !ctx.allowed_tools.contains(self.name())
            || self.server.closed.load(std::sync::atomic::Ordering::SeqCst)
        {
            return Err(error(
                ErrorKind::InvalidInput,
                "MCP ownership/policy mismatch or closed session",
            ));
        }
        let deadline = ctx
            .deadline
            .map_or(tokio::time::Instant::now() + Duration::from_secs(30), |d| {
                d.min(tokio::time::Instant::now() + Duration::from_secs(30))
            });
        let result = tokio::select! {biased;_=ctx.cancel.cancelled()=>Err(error(ErrorKind::Cancelled,"MCP invocation cancelled")),_=tokio::time::sleep_until(deadline)=>Err(error(ErrorKind::Deadline,"MCP invocation timed out")),r=self.server.client.call_tool(&self.remote_name,&args,30.0)=>r.map_err(|_|error(ErrorKind::Tool,"MCP invocation failed"))};
        match result {
            Ok(r) => {
                let text = r.into_string();
                if text.len() > 8 * 1024 * 1024 {
                    return Err(error(
                        ErrorKind::InvalidInput,
                        "MCP response exceeds artifact budget",
                    ));
                }
                let reference = artifact::save(ctx, text.as_bytes(), true).map_err(|_| {
                    error(
                        ErrorKind::RecoveryRequired,
                        "MCP completed but output receipt failed",
                    )
                })?;
                let content = text.chars().take(16384).collect::<String>();
                Ok(
                    json!({"server_tool":self.remote_name,"content":content,"truncated":content.len()<text.len(),"artifact":reference}),
                )
            }
            Err(e) => {
                self.close().await?;
                Err(e)
            }
        }
    }
    async fn cancel_and_wait(&self, ctx: &ToolExecutionContext, _call_id: &str) -> Result<()> {
        if ctx.identity != self.server.owner {
            return Err(error(ErrorKind::Conflict, "MCP owner mismatch"));
        }
        self.close().await
    }
}
