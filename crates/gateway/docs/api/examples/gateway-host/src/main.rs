//! Standalone real-Core/Feishu bootstrap for the small embedding function.
use openjiuwen_gateway::{
    channel::adapters::feishu::{FeishuAdapter, FeishuConfig, FeishuPairingRecord},
    core_run::{GatewayPolicy, CoreDeps, RunKind},
    model::{Binding, SystemClock, Target},
    Error, Result,
};
use openjiuwen_core::{
    agents::{
        runtime::{
            self, react::ReactRuntimeConfig, store_sqlite::SqliteSessionStore, ExecutionBackend,
            ToolDecision, ToolExecutionContext, ToolGate, WorkspaceBinding,
        },
        AgentCard, ReActAgent, ReActAgentConfig,
    },
    models::{Model, ModelClientConfig, ModelRequestConfig, ToolCall},
};
use std::{collections::BTreeSet, path::PathBuf, sync::Arc};

struct Policy(Binding);
impl GatewayPolicy for Policy {
    fn check_binding(&self, binding: &Binding) -> Result<()> {
        if binding == &self.0 {
            Ok(())
        } else {
            Err(Error::Denied(
                "outside this Host's authorized private chat".into(),
            ))
        }
    }
    fn allowed_tools(&self, binding: &Binding, kind: RunKind) -> Result<BTreeSet<String>> {
        self.check_binding(binding)?;
        Ok(match kind {
            RunKind::Chat => [
                "schedule_create",
                "schedule_list",
                "schedule_get",
                "schedule_update",
                "schedule_set_enabled",
                "schedule_delete",
            ]
            .into_iter()
            .map(str::to_owned)
            .collect(),
            RunKind::Cron => BTreeSet::new(), // Model-only scheduled tasks in this demo.
        })
    }
}
struct Gate;
#[async_trait::async_trait]
impl ToolGate for Gate {
    async fn decide(
        &self,
        ctx: &ToolExecutionContext,
        call: &ToolCall,
    ) -> runtime::Result<ToolDecision> {
        if ctx.allowed_tools.contains(&call.name) {
            Ok(ToolDecision::Allow)
        } else {
            Err(runtime::RuntimeError::new(
                runtime::ErrorKind::Tool,
                "tool not granted",
            ))
        }
    }
}
fn required(name: &str) -> Result<String> {
    std::env::var(name)
        .or_else(|error| match name.strip_prefix("GATEWAY_DEMO_") {
            Some(suffix) => std::env::var(format!("ACCESS_DEMO_{suffix}")),
            None => Err(error),
        })
        .ok()
        .filter(|v| !v.trim().is_empty())
        .ok_or_else(|| Error::Invalid(format!("set {name}")))
}

#[tokio::main]
async fn main() -> Result<()> {
    match std::env::args().skip(1).collect::<Vec<_>>().as_slice() {
        [] => {}
        [arg] if arg == "--help" => {
            println!(
                "Set GATEWAY_DEMO_ROOT (dedicated absolute directory), GATEWAY_DEMO_OWNER, \
                GATEWAY_DEMO_INSTANCE, FEISHU_APP_ID, FEISHU_APP_SECRET, FEISHU_BINDING_FILE, \
                MODEL_API_BASE, MODEL_API_KEY, MODEL_NAME. Requires prior Feishu private-chat \
                pairing. Starts WebSocket + Cron with real Core; Ctrl+C drains services. \
                No business tools granted. See ../README.md."
            );
            return Ok(());
        }
        _ => {
            return Err(Error::Invalid(
                "usage: gateway-host-minimal-review [--help]".into(),
            ))
        }
    }
    let root = PathBuf::from(required("GATEWAY_DEMO_ROOT")?);
    if !root.is_absolute() {
        return Err(Error::Invalid("GATEWAY_DEMO_ROOT must be absolute".into()));
    }
    let owner = required("GATEWAY_DEMO_OWNER")?;
    let instance = required("GATEWAY_DEMO_INSTANCE")?;
    let mut platform =
        FeishuConfig::new(required("FEISHU_APP_ID")?, required("FEISHU_APP_SECRET")?);
    let paired = FeishuPairingRecord::load(required("FEISHU_BINDING_FILE")?, &platform.app_id)?;
    platform.instance_id = instance.clone();
    platform.tenant_id = paired.tenant_key.clone();
    platform.owners.insert(paired.open_id, owner.clone());
    let binding = Binding {
        owner,
        target: Target {
            instance_id: instance.clone(),
            tenant_id: paired.tenant_key,
            conversation_id: paired.chat_id,
            thread_id: None,
        },
    };
    binding.validate()?;
    let model_config = ModelClientConfig::new(
        "OpenAI",
        &required("MODEL_API_KEY")?,
        &required("MODEL_API_BASE")?,
    )
    .with_verify_ssl(true);
    let request = ModelRequestConfig::new(&required("MODEL_NAME")?);
    let adapter = Arc::new(FeishuAdapter::new(platform, Arc::new(SystemClock))?);
    std::fs::create_dir_all(&root)?;
    let core = CoreDeps {
        store: Arc::new(SqliteSessionStore::open(root.join("core_sessions.db"))?),
        factory: Arc::new(move |ctx: &ToolExecutionContext| {
            let mut agent =
                ReActAgent::new(AgentCard::new(&ctx.identity.agent_id, "minimal-host", ""));
            agent.configure(ReActAgentConfig {
                model_name: request.model_name.clone(),
                prompt_template: vec![serde_json::json!({"role": "system", "content":
                    "你是消息助手，以本轮实际工具为准。只在工具成功后确认任务变更。定时任务可生成文本，但没有业务查询或操作工具；不要编造实时数据。"})],
                ..Default::default()
            });
            agent.set_llm(Some(
                Model::new(model_config.clone(), Some(request.clone())).map_err(|_| {
                    runtime::RuntimeError::new(
                        runtime::ErrorKind::Provider,
                        "model initialization failed",
                    )
                })?,
            ));
            Ok(agent)
        }),
        gate: Arc::new(Gate),
        workspace: WorkspaceBinding {
            backend: ExecutionBackend::LocalControlled,
            // Persisted identity from the original example; independent of crate naming.
            project_id: "access-minimal-host".into(),
            repo_id: None,
            worktree_id: None,
            branch: None,
            root: root.clone(),
            cwd: root.clone(),
            data_dir: root.clone(),
            temp_dir: root.clone(),
        },
        tools: vec![],
        policy: Arc::new(Policy(binding)),
        config: ReactRuntimeConfig {
            max_iterations: 8,
            streaming: false,
            context_processing: false,
            ..Default::default()
        },
        capacity: Some(Arc::new(tokio::sync::Semaphore::new(1))),
    };
    gateway_host_minimal_review::serve(
        core,
        &root.join("cron_jobs.json"),
        &instance,
        adapter,
        async { tokio::signal::ctrl_c().await.map_err(Error::Io) },
    )
    .await
}
