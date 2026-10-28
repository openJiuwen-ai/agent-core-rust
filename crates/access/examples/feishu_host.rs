//! Host-owned Feishu transport, authorization, Core dependencies and shutdown.
#[path = "support/feishu.rs"]
mod feishu_support;
use async_trait::async_trait;
use openjiuwen_access::{
    channel::{
        adapters::feishu::{FeishuAdapter, FeishuReceiveMode},
        ChannelService,
    },
    core_run::{AccessPolicy, CoreDeps, RegisteredTool, RunKind},
    cron::{schedule_tools, CronConfig, CronService, JobService},
    model::{Binding, SystemClock},
    store::FileAccessStore,
    Error, Result,
};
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
use serde_json::{json, Value};
use std::{collections::BTreeSet, path::PathBuf, sync::Arc, time::Duration};

struct Policy {
    owner: String,
    tenant: String,
    instance: String,
}
impl AccessPolicy for Policy {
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

#[tokio::main]
async fn main() -> Result<()> {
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
            return Err(Error::Invalid(
                "usage: feishu_host [--shutdown-after-seconds 1..3600]".into(),
            ))
        }
    };
    let feishu = feishu_support::config(true)?;
    let instance = feishu.instance_id.clone();
    let tenant = feishu.tenant_id.clone();
    let owner = feishu_support::owner();
    let receive_mode = feishu.receive_mode;
    let listen = feishu.listen;
    let path = std::env::var_os("JIUWEN_ACCESS_FILE")
        .map(PathBuf::from)
        .map(Ok)
        .unwrap_or_else(FileAccessStore::default_path)?;
    let state = Arc::new(FileAccessStore::open_exclusive(&path)?);
    let root = std::path::absolute(
        path.parent()
            .ok_or_else(|| Error::Invalid("state directory missing".into()))?,
    )?;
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
        let mut agent = ReActAgent::new(AgentCard::new(&ctx.identity.agent_id, "access-host", ""));
        agent.configure(openjiuwen_core::agents::ReActAgentConfig {
            model_name: request.model_name.clone(),
            prompt_template: vec![json!({"role":"system","content":
                if ctx.identity.agent_id == "cron" {
                    "你正在执行已获授权的定时任务。只执行本次任务，业务示例工具为 daily_task，不修改或创建其他计划。"
                } else {
                    "你是 Jiuwen Core 的飞书助手。以本轮实际工具为准。可创建、查询、修改、暂停、恢复及删除当前聊天的定时任务；修改前先读取当前 revision。创建阶段只保存计划，未来 Cron 独立运行且由 Host 提供 daily_task 示例工具，因此不能因本轮聊天没有 daily_task 就断言定时执行缺少工具。只有实际工具成功才确认操作成功。暂停或删除只影响未来触发，已产生的执行继续。回复简洁，用户要求记住的信息保留在会话中。"
                }})],
            ..Default::default()
        });
        let model = Model::new(model_config.clone(), Some(request.clone()))
            .map_err(|e| runtime::RuntimeError::new(runtime::ErrorKind::Provider, e.to_string()))?;
        agent.set_llm(Some(model));
        Ok(agent)
    });
    let core = CoreDeps {
        store: core_store,
        factory,
        gate: Arc::new(Gate),
        workspace: WorkspaceBinding {
            backend: ExecutionBackend::LocalControlled,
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
            owner: owner.clone(),
            tenant: tenant.clone(),
            instance: instance.clone(),
        }),
        config: ReactRuntimeConfig {
            streaming: false,
            context_processing: false,
            max_iterations: 8,
            ..Default::default()
        },
        capacity: Some(Arc::new(tokio::sync::Semaphore::new(1))),
    };
    let clock = Arc::new(SystemClock);
    let mut channels = ChannelService::new(state.clone(), core.clone(), clock.clone());
    channels.register(
        instance,
        Arc::new(FeishuAdapter::new(feishu, clock.clone())?),
    )?;
    let jobs = Arc::new(JobService::new(
        state.clone(),
        channels.capabilities(),
        core.clone(),
        clock.clone(),
    ));
    for tool in schedule_tools(jobs) {
        channels.register_run_tool(tool)?;
    }
    let cron = CronService::new(state, core, channels.outbox(), clock, CronConfig::default())?;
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
    match receive_mode {
        FeishuReceiveMode::WebSocket => println!(
            "Feishu WebSocket ready; no HTTP listener; state: {}",
            path.display()
        ),
        FeishuReceiveMode::Webhook => println!(
            "Webhook listening at {listen}/feishu/events; state: {}",
            path.display()
        ),
    }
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
