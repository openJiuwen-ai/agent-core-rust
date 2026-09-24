//! cargo run -p openjiuwen-harness --features test-support --example durable_react
use openjiuwen_core::{
    foundation::{
        llm::{
            message::AssistantMessage, model::Model, model_request_config::ModelClientConfig,
            tool_call::ToolCall,
        },
        tool::tool_info::ToolInfo,
    },
    single_agent::{agent_card::AgentCard, react_agent::ReActAgent},
};
use openjiuwen_harness::{
    runtime::{store::InMemorySessionStore, *},
    testing::ScriptedModel,
    HarnessBindOptions, HarnessBuilder,
};
use std::{collections::BTreeSet, sync::Arc};
struct Echo;
#[async_trait::async_trait]
impl ContextualTool for Echo {
    fn name(&self) -> &str {
        "echo"
    }
    async fn invoke(
        &self,
        _: &ToolExecutionContext,
        args: serde_json::Value,
    ) -> Result<serde_json::Value> {
        Ok(args)
    }
}
struct Approval;
#[async_trait::async_trait]
impl ToolGate for Approval {
    async fn decide(&self, _: &ToolExecutionContext, _: &ToolCall) -> Result<ToolDecision> {
        Ok(ToolDecision::Suspend {
            prompt: "Approve echo?".into(),
        })
    }
}
#[tokio::main]
async fn main() -> Result<()> {
    let root = std::env::temp_dir();
    let ctx = ToolExecutionContext {
        identity: RunIdentity {
            session_id: "example".into(),
            run_id: "run".into(),
            agent_id: "agent".into(),
            parent_run_id: None,
        },
        workspace: WorkspaceBinding {
            backend: ExecutionBackend::LocalControlled,
            project_id: "demo".into(),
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
    let script = ScriptedModel::new(vec![
        AssistantMessage::with_tool_calls(
            "",
            vec![ToolCall::new("echo-1", "echo", r#"{"text":"hello"}"#)],
        ),
        AssistantMessage::new("Done"),
    ]);
    let factory: Arc<dyn ReactAgentFactory> = Arc::new(move |ctx: &ToolExecutionContext| {
        let mut agent = ReActAgent::new(AgentCard::new(&ctx.identity.agent_id, "demo", ""));
        agent.set_llm(Some(Model::with_client(
            Box::new(script.clone()),
            ModelClientConfig::new("OpenAI", "fixture", "http://localhost"),
            None,
        )));
        Ok(agent)
    });
    let runtime = HarnessBuilder::new(
        Arc::new(InMemorySessionStore::default()),
        factory,
        Arc::new(Approval),
        ReactRuntimeConfig::default(),
    )
    .tool(
        Arc::new(Echo),
        ToolInfo::new("echo", "Echo input", serde_json::json!({"type":"object"})),
    )?
    .build()?
    .bind_runtime(ctx.clone(), HarnessBindOptions::default())?;
    let waiting = runtime
        .start(ctx.identity.clone(), "Echo hello".into())
        .await?;
    println!("{:?}", waiting.state);
    let done = runtime
        .resume(
            &ctx.identity,
            &waiting.pending.unwrap().id,
            "approval-1",
            true,
        )
        .await?;
    println!("{:?}: {}", done.state, done.react.unwrap().output.unwrap());
    println!(
        "Durable events: {}",
        runtime.stream(&ctx.identity, 0).await?.len()
    );
    Ok(())
}
