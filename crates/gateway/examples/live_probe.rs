//! Live credential/model probe. No platform message is sent without --send.
#[path = "support/feishu.rs"]
mod feishu_support;
use async_trait::async_trait;
use openjiuwen_core::{
    agents::{
        runtime::{
            self,
            react::{ReactAgentFactory, ReactRuntime, ReactRuntimeConfig},
            store::InMemorySessionStore,
            AgentRuntime, Cancellation, ContextualTool, ExecutionBackend, RunIdentity, RunState,
            ToolDecision, ToolExecutionContext, ToolGate, WorkspaceBinding,
        },
        AgentCard, ReActAgent, ReActAgentConfig,
    },
    models::{Model, ModelClientConfig, ModelRequestConfig, ToolCall},
    tools::ToolInfo,
};
use openjiuwen_gateway::{channel::ChannelAdapter, feishu::FeishuAdapter, model::*};
use serde_json::{json, Value};
use std::{
    collections::BTreeSet,
    sync::{
        atomic::{AtomicUsize, Ordering},
        Arc,
    },
    time::Instant,
};

fn env(name: &str) -> Result<String, String> {
    std::env::var(name)
        .ok()
        .filter(|s| !s.trim().is_empty())
        .ok_or_else(|| format!("missing {name}"))
}
struct ProbeTool {
    calls: Arc<AtomicUsize>,
    marker: String,
}
#[async_trait]
impl ContextualTool for ProbeTool {
    fn name(&self) -> &str {
        "connectivity_probe"
    }
    async fn invoke(&self, _: &ToolExecutionContext, _: Value) -> runtime::Result<Value> {
        self.calls.fetch_add(1, Ordering::SeqCst);
        Ok(json!({"marker":self.marker}))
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
async fn model_probe() -> Result<Value, String> {
    let mut client =
        ModelClientConfig::new("OpenAI", &env("MODEL_API_KEY")?, &env("MODEL_API_BASE")?)
            .with_verify_ssl(true);
    client.timeout = 40.0;
    client.max_retries = 0;
    let mut request = ModelRequestConfig::new(&env("MODEL_NAME")?);
    request.max_tokens = Some(512);
    request.temperature = 0.0;
    let factory: Arc<dyn ReactAgentFactory> = Arc::new(move |ctx: &ToolExecutionContext| {
        let mut agent = ReActAgent::new(AgentCard::new(&ctx.identity.agent_id, "live-probe", ""));
        agent.configure(ReActAgentConfig {
            model_name: request.model_name.clone(),
            ..Default::default()
        });
        agent.set_llm(Some(
            Model::new(client.clone(), Some(request.clone())).map_err(|_| {
                runtime::RuntimeError::new(
                    runtime::ErrorKind::Provider,
                    "model client initialization failed",
                )
            })?,
        ));
        Ok(agent)
    });
    let temp = tempfile::tempdir().map_err(|_| "cannot create isolated probe directory")?;
    let root = temp.path().to_owned();
    let marker = new_id();
    let calls = Arc::new(AtomicUsize::new(0));
    let identity = RunIdentity {
        session_id: new_id(),
        run_id: new_id(),
        agent_id: "connectivity-probe".into(),
        parent_run_id: None,
    };
    let context = ToolExecutionContext {
        identity: identity.clone(),
        workspace: WorkspaceBinding {
            backend: ExecutionBackend::LocalControlled,
            project_id: "live-probe".into(),
            repo_id: None,
            worktree_id: None,
            root: root.clone(),
            cwd: root.clone(),
            data_dir: root.clone(),
            temp_dir: root,
            branch: None,
        },
        allowed_tools: BTreeSet::from(["connectivity_probe".into()]),
        deadline: None,
        cancel: Cancellation::default(),
        events: None,
    };
    let runtime = ReactRuntime::new(
        context,
        Arc::new(InMemorySessionStore::default()),
        factory,
        Arc::new(Gate),
        vec![Arc::new(ProbeTool {
            calls: calls.clone(),
            marker: marker.clone(),
        })],
        vec![ToolInfo::new(
            "connectivity_probe",
            "Return the unpredictable proof marker. Call exactly once with an empty object.",
            json!({"type":"object","properties":{},"additionalProperties":false}),
        )],
        ReactRuntimeConfig {
            max_iterations: 4,
            max_model_retries: 0,
            streaming: false,
            context_processing: false,
            ..Default::default()
        },
    )
    .map_err(|e| format!("runtime construction: {:?}", e.kind))?;
    let snapshot=tokio::time::timeout(std::time::Duration::from_secs(90),runtime.start(identity,json!({"query":"Call connectivity_probe exactly once with {}. Then output only the exact marker returned by that tool. Do not invent a marker."}))).await.map_err(|_|"model probe deadline exceeded")?.map_err(|e|format!("Core execution failed: {:?}",e.kind))?;
    let seen = snapshot
        .messages
        .iter()
        .rev()
        .find(|m| m.role == "assistant")
        .is_some_and(|m| m.content_str().contains(&marker));
    let passed = snapshot.state == RunState::Completed && calls.load(Ordering::SeqCst) == 1 && seen;
    let error = snapshot
        .react
        .as_ref()
        .and_then(|r| r.output.as_ref())
        .and_then(|v| v.get("error"))
        .map(|e| {
            let mut message = e.to_string();
            for name in [
                "MODEL_API_KEY",
                "MODEL_API_BASE",
                "FEISHU_APP_SECRET",
                "FEISHU_VERIFICATION_TOKEN",
                "FEISHU_ENCRYPT_KEY",
            ] {
                if let Ok(value) = env(name) {
                    message = message.replace(&value, "[redacted]");
                }
            }
            message
        });
    Ok(
        json!({"passed":passed,"core_state":format!("{:?}",snapshot.state),"tool_invocations":calls.load(Ordering::SeqCst),"tool_result_in_final_answer":seen,"error":error}),
    )
}
async fn feishu_probe(send: bool) -> Result<Value, String> {
    let config = feishu_support::config(send).map_err(|e| e.to_string())?;
    let tenant = config.tenant_id.clone();
    let app_id = config.app_id.clone();
    let adapter = FeishuAdapter::new(config, Arc::new(SystemClock))
        .map_err(|_| "invalid Feishu configuration")?;
    adapter.check_credentials().await.map_err(|e| e.message)?;
    if !send {
        return Ok(json!({"passed":true,"credentials":"accepted","message_sent":false}));
    }
    let id = new_id();
    let delivery = Delivery {
        id: id.clone(),
        key: format!("live-probe:{id}"),
        binding: Binding {
            owner: feishu_support::owner(),
            target: Target {
                instance_id: "bot-A".into(),
                tenant_id: tenant,
                conversation_id: feishu_support::test_chat_id(&app_id)
                    .map_err(|e| e.to_string())?,
                thread_id: None,
            },
        },
        text: format!("[Jiuwen Core 联网验证] 飞书发送链路测试。验证编号：{id}。这不是业务通知。"),
        status: DeliveryStatus::Sending,
        attempts: 1,
        next_retry: chrono::Utc::now().timestamp(),
        receipt: None,
        error: None,
    };
    let receipt = adapter
        .send(&delivery)
        .await
        .map_err(|e| format!("{}; outcome_uncertain={}", e.message, e.uncertain))?;
    Ok(
        json!({"passed":true,"credentials":"accepted","message_sent":true,"delivery_id":id,"receipt":receipt}),
    )
}
fn main() {
    // Windows executables have a small main-thread stack. Core's nested async
    // runtime futures in debug builds require more room while being constructed.
    std::thread::Builder::new()
        .name("live-probe".into())
        .stack_size(8 * 1024 * 1024)
        .spawn(|| {
            tokio::runtime::Runtime::new()
                .expect("create Tokio runtime")
                .block_on(run_probe());
        })
        .expect("start probe thread")
        .join()
        .expect("probe thread panicked");
}

async fn run_probe() {
    let args: Vec<_> = std::env::args().skip(1).collect();
    if args
        .iter()
        .any(|x| !matches!(x.as_str(), "--model-only" | "--feishu-only" | "--send"))
        || (args.contains(&"--model-only".into()) && args.contains(&"--feishu-only".into()))
        || (args.contains(&"--model-only".into()) && args.contains(&"--send".into()))
    {
        eprintln!("Usage: live_probe [--model-only | --feishu-only] [--send]");
        std::process::exit(2);
    }
    let mut passed = true;
    for step in ["model", "feishu"] {
        if (step == "model" && args.contains(&"--feishu-only".into()))
            || (step == "feishu" && args.contains(&"--model-only".into()))
        {
            continue;
        }
        let start = Instant::now();
        let result = if step == "model" {
            model_probe().await
        } else {
            feishu_probe(args.contains(&"--send".into())).await
        };
        let output = match result {
            Ok(v) => {
                passed &= v["passed"] == true;
                json!({"step":step,"result":v,"elapsed_ms":start.elapsed().as_millis()})
            }
            Err(e) => {
                passed = false;
                json!({"step":step,"passed":false,"error":e,"elapsed_ms":start.elapsed().as_millis()})
            }
        };
        println!("{output}");
    }
    if !passed {
        std::process::exit(1);
    }
}
