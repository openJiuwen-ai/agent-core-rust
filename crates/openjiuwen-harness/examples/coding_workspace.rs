//! Run A's durable executor with real B file/shell tools in a disposable project.
use async_trait::async_trait;
use openjiuwen_core::foundation::llm::tool_call::ToolCall;
use openjiuwen_harness::{
    runtime::{executor::DurableToolExecutor, store::InMemorySessionStore, *},
    services::workspace::WorkspaceService,
    tools::{files::FileService, process::ProcessService, CodingTool},
};
use serde_json::json;
use std::{collections::BTreeSet, sync::Arc};
struct Allow;
#[async_trait]
impl ToolGate for Allow {
    async fn decide(&self, _: &ToolExecutionContext, _: &ToolCall) -> Result<ToolDecision> {
        Ok(ToolDecision::Allow)
    }
}
#[tokio::main]
async fn main() -> Result<()> {
    let base =
        std::env::temp_dir().join(format!("coding-workspace-example-{}", uuid::Uuid::new_v4()));
    for name in ["project", "data", "temp"] {
        std::fs::create_dir_all(base.join(name)).unwrap();
    }
    let workspace = WorkspaceService::default();
    let binding = workspace.open(
        "example".into(),
        &base.join("project"),
        &base.join("data"),
        &base.join("temp"),
        ExecutionBackend::LocalControlled,
    )?;
    let ctx = ToolExecutionContext {
        identity: RunIdentity {
            session_id: "example-session".into(),
            run_id: "example-run".into(),
            agent_id: "example-agent".into(),
            parent_run_id: None,
        },
        workspace: binding,
        allowed_tools: BTreeSet::from(["file_write".into(), "file_read".into(), "shell".into()]),
        deadline: None,
        cancel: Cancellation::default(),
        events: None,
    };
    workspace.bind(&ctx.identity, ctx.workspace.clone(), vec![])?;
    let process = ProcessService::new(workspace.clone(), 3)?;
    let tools = CodingTool::all(FileService::new(workspace), process.clone())
        .into_iter()
        .map(|t| t as Arc<dyn ContextualTool>)
        .collect();
    let executor = DurableToolExecutor::new(
        Arc::new(InMemorySessionStore::default()),
        Arc::new(Allow),
        tools,
    )?;
    let snapshot = executor
        .start(
            &ctx,
            vec![
                ToolCall::new(
                    "write",
                    "file_write",
                    &json!({"path":"hello.txt","content":"hello\n"}).to_string(),
                ),
                ToolCall::new(
                    "read",
                    "file_read",
                    &json!({"path":"hello.txt"}).to_string(),
                ),
                ToolCall::new(
                    "verify",
                    "shell",
                    &json!({"command":"test -f hello.txt && echo verified"}).to_string(),
                ),
            ],
        )
        .await?;
    println!(
        "state={:?} calls={} events={}",
        snapshot.state,
        snapshot.completed.len(),
        snapshot.outbox.len()
    );
    for call in &snapshot.completed {
        if !matches!(call.outcome, ToolOutcome::Success(_)) {
            return Err(RuntimeError::new(ErrorKind::Tool, "example tool failed"));
        }
    }
    process.quiesce(&ctx.identity).await?;
    std::fs::remove_dir_all(base).unwrap();
    Ok(())
}
