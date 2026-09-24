//! Run with: cargo run -p openjiuwen-harness --example durable_batch
use async_trait::async_trait;
use openjiuwen_core::foundation::{
    llm::tool_call::ToolCall,
    tool::{function::LocalFunction, tool_card::ToolCard},
};
use openjiuwen_harness::runtime::{
    executor::DurableToolExecutor, lease::SystemLeaseClock, store::InMemorySessionStore, *,
};
use std::{collections::BTreeSet, sync::Arc};
struct Approval;
#[async_trait]
impl ToolGate for Approval {
    async fn decide(&self, _: &ToolExecutionContext, _: &ToolCall) -> Result<ToolDecision> {
        Ok(ToolDecision::Suspend {
            prompt: "Allow echo?".into(),
        })
    }
}
#[tokio::main]
async fn main() -> Result<()> {
    let root = std::env::temp_dir();
    let context = ToolExecutionContext {
        identity: RunIdentity {
            session_id: "example-session".into(),
            run_id: "example-run".into(),
            agent_id: "example-agent".into(),
            parent_run_id: None,
        },
        workspace: WorkspaceBinding {
            backend: ExecutionBackend::LocalControlled,
            project_id: "example".into(),
            repo_id: None,
            worktree_id: None,
            root: root.clone(),
            cwd: root.clone(),
            data_dir: root.clone(),
            temp_dir: root,
            branch: None,
        },
        allowed_tools: BTreeSet::from(["echo".into()]),
        deadline: None,
        cancel: Cancellation::default(),
        events: None,
    };
    let tool = LocalFunction::new(ToolCard::new("echo", "echo", "Return input"), Ok);
    let executor = DurableToolExecutor::new(
        Arc::new(InMemorySessionStore::default()),
        Arc::new(Approval),
        vec![Arc::new(CoreToolAdapter(Arc::new(tool)))],
    )?
    .with_worker_lease(
        "example-worker",
        std::time::Duration::from_secs(30),
        Arc::new(SystemLeaseClock),
    )?;
    let waiting = executor
        .start(
            &context,
            vec![ToolCall::new("call-1", "echo", r#"{"text":"hello"}"#)],
        )
        .await?;
    assert_eq!(waiting.state, RunState::WaitingInput);
    let completed = executor
        .resume(&context, &waiting.pending.unwrap().id, "reply-1", true)
        .await?;
    assert_eq!(completed.state, RunState::Completed);
    assert!(
        matches!(&completed.completed[0].outcome,ToolOutcome::Success(value) if value["text"] == "hello")
    );
    println!("WaitingInput -> Completed; original core Tool executed once");
    Ok(())
}
