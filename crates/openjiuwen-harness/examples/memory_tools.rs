//! Real embedding smoke: set JIUWEN_EMBEDDING_{URL,MODEL,DIMENSION,API_KEY}.
//! Writes a sample memory under a fresh temporary directory; prints no credentials.
use async_trait::async_trait;
use openjiuwen_core::foundation::llm::tool_call::ToolCall;
use openjiuwen_harness::{
    runtime::{executor::DurableToolExecutor, store::InMemorySessionStore, *},
    services::memory::*,
    tools::memory::*,
};
use std::sync::Arc;
struct Allow;
#[async_trait]
impl ToolGate for Allow {
    async fn decide(&self, _: &ToolExecutionContext, _: &ToolCall) -> Result<ToolDecision> {
        Ok(ToolDecision::Allow)
    }
}
fn config(name: &str) -> Result<String> {
    std::env::var(name).map_err(|_| {
        RuntimeError::new(
            ErrorKind::InvalidInput,
            format!("required environment variable: {name}"),
        )
    })
}
#[tokio::main]
async fn main() -> Result<()> {
    let provider = Arc::new(HttpEmbeddingProvider::new(
        config("JIUWEN_EMBEDDING_URL")?,
        config("JIUWEN_EMBEDDING_API_KEY")?,
        EmbeddingIdentity {
            provider: "configured-http".into(),
            model: config("JIUWEN_EMBEDDING_MODEL")?,
            dimension: config("JIUWEN_EMBEDDING_DIMENSION")?.parse().map_err(|_| {
                RuntimeError::new(ErrorKind::InvalidInput, "invalid embedding dimension")
            })?,
        },
    )?);
    let root = std::env::temp_dir().join(format!("coding-memory-example-{}", uuid::Uuid::new_v4()));
    let memory = Arc::new(CodingMemory::open(&root, provider, 100)?);
    let tools = MemoryTool::all(memory, MemoryLimits::default())?;
    let ctx = ToolExecutionContext {
        identity: RunIdentity {
            session_id: "memory-example-session".into(),
            run_id: "memory-example-run".into(),
            agent_id: "memory-example-agent".into(),
            parent_run_id: None,
        },
        workspace: WorkspaceBinding {
            backend: ExecutionBackend::LocalControlled,
            project_id: "memory-example".into(),
            repo_id: None,
            worktree_id: None,
            root: root.clone(),
            cwd: root.clone(),
            data_dir: root.clone(),
            temp_dir: root.clone(),
            branch: None,
        },
        allowed_tools: tools.iter().map(|t| t.name().to_owned()).collect(),
        deadline: None,
        cancel: Cancellation::default(),
        events: None,
    };
    let executor = DurableToolExecutor::new(
        Arc::new(InMemorySessionStore::default()),
        Arc::new(Allow),
        tools
            .into_iter()
            .map(|t| t as Arc<dyn ContextualTool>)
            .collect(),
    )?;
    let result = executor.start(&ctx, vec![
        ToolCall::new("save", "memory_write", r#"{"category":"lesson","content":"Persist an execution intent before a tool modifies files. Reconcile uncertain effects before retrying."}"#),
        ToolCall::new("recall", "memory_recall", r#"{"query":"How can interrupted actions avoid duplicate side effects?","top_k":1}"#),
    ]).await?;
    if result
        .completed
        .iter()
        .any(|c| !matches!(c.outcome, ToolOutcome::Success(_)))
    {
        return Err(RuntimeError::new(
            ErrorKind::Provider,
            "memory smoke tool failed; inspect pending index status",
        ));
    }
    println!(
        "Memory write and recall completed; sample data: {}",
        root.display()
    );
    Ok(())
}
