use super::*;
use openjiuwen_core::{
    foundation::{
        llm::{message::AssistantMessage, model::Model, model_request_config::ModelClientConfig},
        tool::tool_info::ToolInfo,
    },
    single_agent::{agent_card::AgentCard, react_agent::ReActAgent},
};
use openjiuwen_harness::{
    profiles::coding::CodingProfile,
    runtime::{store::InMemorySessionStore, ReactAgentFactory, ReactRuntimeConfig},
    testing::ScriptedModel,
    tools::{files::FileService, process::ProcessService},
    CapabilityProvider, HarnessBindOptions, HarnessBuilder, ToolCatalog,
};

struct Named(&'static str);

#[async_trait]
impl ContextualTool for Named {
    fn name(&self) -> &str {
        self.0
    }

    async fn invoke(&self, _: &ToolExecutionContext, value: Value) -> Result<Value> {
        Ok(value)
    }
}

struct PairProvider;

impl CapabilityProvider for PairProvider {
    fn contribute(&self, catalog: &mut ToolCatalog) -> Result<()> {
        for name in ["alpha", "beta"] {
            catalog.register(
                Arc::new(Named(name)),
                ToolInfo::new(name, name, serde_json::json!({"type":"object"})),
            )?;
        }
        Ok(())
    }
}

struct FailedProvider;

impl CapabilityProvider for FailedProvider {
    fn contribute(&self, _: &mut ToolCatalog) -> Result<()> {
        Err(RuntimeError::new(
            ErrorKind::Unsupported,
            "provider unavailable",
        ))
    }
}

#[test]
fn catalog_validates_pairs_duplicates_order_and_provider_errors() {
    let mut catalog = ToolCatalog::new();
    catalog.extend(&PairProvider).unwrap();
    assert_eq!(
        catalog
            .parts()
            .1
            .into_iter()
            .map(|schema| schema.name)
            .collect::<Vec<_>>(),
        ["alpha", "beta"]
    );
    let (_, allowed) = catalog.allowed_parts(&BTreeSet::from(["beta".to_owned()]));
    assert_eq!(
        allowed
            .into_iter()
            .map(|schema| schema.name)
            .collect::<Vec<_>>(),
        ["beta"]
    );
    assert!(catalog
        .register(
            Arc::new(Named("alpha")),
            ToolInfo::new("alpha", "duplicate", serde_json::json!({"type":"object"})),
        )
        .is_err());
    assert!(ToolCatalog::new()
        .register(
            Arc::new(Named("tool")),
            ToolInfo::new("schema", "mismatch", serde_json::json!({"type":"object"})),
        )
        .is_err());
    assert!(ToolCatalog::new().extend(&FailedProvider).is_err());
}

#[tokio::test]
async fn minimal_non_coding_harness_runs_without_host_services() {
    let temp = Temp::new();
    let mut ctx = context(&temp.0);
    ctx.allowed_tools.clear();
    let script = ScriptedModel::new(vec![AssistantMessage::new("generic complete")]);
    let factory: Arc<dyn ReactAgentFactory> = Arc::new(move |ctx: &ToolExecutionContext| {
        let mut agent = ReActAgent::new(AgentCard::new(&ctx.identity.agent_id, "generic", ""));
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
        Arc::new(Gate),
        ReactRuntimeConfig::default(),
    )
    .build()
    .unwrap()
    .bind_runtime(ctx.clone(), HarnessBindOptions::default())
    .unwrap();
    let done = runtime
        .start(ctx.identity.clone(), "generic task".into())
        .await
        .unwrap();
    assert_eq!(done.state, RunState::Completed);
    assert_eq!(
        runtime
            .snapshot(&ctx.identity)
            .await
            .unwrap()
            .react
            .unwrap()
            .output,
        Some("generic complete".into())
    );
}

#[test]
fn coding_profile_contains_only_standard_host_capabilities() {
    let temp = Temp::new();
    for name in ["project", "data", "temp"] {
        std::fs::create_dir_all(temp.0.join(name)).unwrap();
    }
    let workspace = openjiuwen_harness::services::workspace::WorkspaceService::default();
    let process = ProcessService::new(workspace.clone(), 1).unwrap();
    let profile = CodingProfile::new(FileService::new(workspace), process);
    let mut catalog = ToolCatalog::new();
    catalog.extend(&profile).unwrap();
    let names = catalog.names().collect::<BTreeSet<_>>();
    assert!(names.contains("file_read"));
    assert!(names.contains("file_write"));
    assert!(names.contains("shell"));
    assert!(!names.contains("browser"));
    assert!(!names.contains("todo_create"));
}
