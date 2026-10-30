//! Shared demo policy, Core construction and Host shutdown. Not a library API.
use async_trait::async_trait;
use openjiuwen_core::{
    agents::{
        runtime::{
            self,
            react::{ReactAgentFactory, ReactRuntimeConfig},
            store::SessionStore,
            ContextualTool, ExecutionBackend, ToolDecision, ToolExecutionContext, ToolGate,
            WorkspaceBinding,
        },
        AgentCard, ReActAgent,
    },
    models::{Model, ModelClientConfig, ModelRequestConfig, ToolCall},
    tools::ToolInfo,
};
use openjiuwen_gateway::{
    channel::ChannelService,
    core_run::{CoreDeps, GatewayPolicy, RegisteredTool, RunKind},
    cron::CronService,
    model::Binding,
    Error, Result,
};
use serde_json::{json, Value};
use std::{collections::BTreeSet, path::PathBuf, sync::Arc, time::Duration};

struct Policy {
    owner: String,
    tenant: String,
    instance: String,
}
impl GatewayPolicy for Policy {
    fn check_binding(&self, b: &Binding) -> Result<()> {
        if b.owner != self.owner
            || b.target.tenant_id != self.tenant
            || b.target.instance_id != self.instance
        {
            return Err(Error::Denied(
                "binding outside configured owner/tenant/instance".into(),
            ));
        }
        Ok(())
    }
    fn allowed_tools(&self, b: &Binding, kind: RunKind) -> Result<BTreeSet<String>> {
        self.check_binding(b)?;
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
            RunKind::Cron => ["daily_task".to_owned()].into(),
        })
    }
}
struct Gate;
#[async_trait]
impl ToolGate for Gate {
    async fn decide(
        &self,
        _: &ToolExecutionContext,
        _: &ToolCall,
    ) -> runtime::Result<ToolDecision> {
        Ok(ToolDecision::Allow)
    }
}
struct DailyTask;
#[async_trait]
impl ContextualTool for DailyTask {
    fn name(&self) -> &str {
        "daily_task"
    }
    async fn invoke(&self, _: &ToolExecutionContext, _: Value) -> runtime::Result<Value> {
        // Harmless demo. Replace with an authorized, idempotent business tool.
        Ok(json!({"demo":true,"summary":"示例日报已生成；未调用真实业务系统"}))
    }
}
fn env(name: &str) -> Result<String> {
    std::env::var(name).map_err(|_| Error::Invalid(format!("set environment variable {name}")))
}

pub fn shutdown_after(program: &str) -> Result<Option<Duration>> {
    let args: Vec<_> = std::env::args().skip(1).collect();
    let shutdown_after = match args.as_slice() {
        [] => None,
        [flag, seconds] if flag == "--shutdown-after-seconds" => {
            let seconds = seconds
                .parse::<u64>()
                .ok()
                .filter(|s| (1..=3600).contains(s))
                .ok_or_else(|| {
                    Error::Invalid("shutdown duration must be 1..3600 seconds".into())
                })?;
            Some(Duration::from_secs(seconds))
        }
        _ => {
            return Err(Error::Invalid(format!(
                "usage: {program} [--shutdown-after-seconds 1..3600]"
            )))
        }
    };
    Ok(shutdown_after)
}

pub fn core(
    root: PathBuf,
    owner: String,
    tenant: String,
    instance: String,
    chat_prompt: &'static str,
) -> Result<CoreDeps> {
    #[cfg(feature = "sqlite")]
    let core_store: Arc<dyn SessionStore> = Arc::new(
        runtime::store_sqlite::SqliteSessionStore::open(root.join("core_sessions.db"))?,
    );
    #[cfg(not(feature = "sqlite"))]
    let core_store: Arc<dyn SessionStore> =
        Arc::new(runtime::store::InMemorySessionStore::default());
    let model_config =
        ModelClientConfig::new("OpenAI", &env("MODEL_API_KEY")?, &env("MODEL_API_BASE")?)
            .with_verify_ssl(true);
    let request = ModelRequestConfig::new(&env("MODEL_NAME")?);
    let factory: Arc<dyn ReactAgentFactory> = Arc::new(move |ctx: &ToolExecutionContext| {
        let mut agent = ReActAgent::new(AgentCard::new(&ctx.identity.agent_id, "gateway-host", ""));
        agent.configure(openjiuwen_core::agents::ReActAgentConfig {
            model_name: request.model_name.clone(),
            prompt_template: vec![json!({"role":"system","content":
                if ctx.identity.agent_id == "cron" {
                    "你正在执行已获授权的定时任务。只执行本次任务，业务示例工具为 daily_task，不修改或创建其他计划。"
                } else {
                    chat_prompt
                }})],
            ..Default::default()
        });
        let model = Model::new(model_config.clone(), Some(request.clone()))
            .map_err(|e| runtime::RuntimeError::new(runtime::ErrorKind::Provider, e.to_string()))?;
        agent.set_llm(Some(model));
        Ok(agent)
    });
    Ok(CoreDeps {
        store: core_store,
        factory,
        gate: Arc::new(Gate),
        workspace: WorkspaceBinding {
            backend: ExecutionBackend::LocalControlled,
            // Persisted workspace identity: keep existing Core snapshots recoverable.
            project_id: "access-host".into(),
            repo_id: None,
            worktree_id: None,
            root: root.clone(),
            cwd: root.clone(),
            data_dir: root.clone(),
            temp_dir: root,
            branch: None,
        },
        tools: vec![RegisteredTool {
            tool: Arc::new(DailyTask),
            schema: ToolInfo::new(
                "daily_task",
                "Generate the demo daily report",
                json!({"type":"object","properties":{},"additionalProperties":false}),
            ),
        }],
        policy: Arc::new(Policy {
            owner,
            tenant,
            instance,
        }),
        config: ReactRuntimeConfig {
            streaming: false,
            context_processing: false,
            max_iterations: 8,
            ..Default::default()
        },
        capacity: Some(Arc::new(tokio::sync::Semaphore::new(1))),
    })
}

pub async fn serve(
    channels: ChannelService,
    cron: CronService,
    ready: String,
    shutdown_after: Option<Duration>,
) -> Result<()> {
    channels.reconcile()?;
    cron.reconcile()?;
    let mut ch = channels.start().await?;
    let mut cr = match cron.start().await {
        Ok(h) => h,
        Err(e) => {
            let _ = ch.shutdown(Duration::from_secs(5)).await;
            return Err(e);
        }
    };
    println!("{ready}");
    // A finite Host run exercises the same drain path without relying on a
    // terminal wrapper to forward Ctrl+C without terminating the child process.
    let timed_stop = async {
        match shutdown_after {
            Some(duration) => tokio::time::sleep(duration).await,
            None => std::future::pending::<()>().await,
        }
    };
    let outcome = tokio::select! {r=tokio::signal::ctrl_c()=>r.map_err(Error::Io),r=ch.wait_terminated()=>r,r=cr.wait_terminated()=>r,_=timed_stop=>Ok(())};
    println!("Host shutdown requested; stopping ingress, triggers and new runs.");
    let deadline = tokio::time::Instant::now() + Duration::from_secs(30);
    ch.stop_ingress();
    cr.stop_triggers();
    ch.stop_runs();
    cr.stop_runs();
    // Never short-circuit cleanup on the first error.
    let a = ch.drain_ingress(deadline).await;
    let b = ch.drain_runs(deadline).await;
    let c = cr.drain_runs(deadline).await;
    let d = ch.drain_outbound(deadline).await;
    println!(
        "Host shutdown drained: ingress={}, channel_runs={}, cron_runs={}, outbound={}",
        a.is_ok(),
        b.is_ok(),
        c.is_ok(),
        d.is_ok()
    );
    outcome.and(a).and(b).and(c).and(d)
}
