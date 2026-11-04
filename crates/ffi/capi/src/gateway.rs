//! C/C++ Host 装配 Gateway 的可选门面；复用原生调度、传输和执行引擎。
use crate::{abi::*, runtime::RuntimeInner, OpenJiuwenRuntime};
use async_trait::async_trait;
#[cfg(feature = "gateway-wechat")]
use openjiuwen_core::agents::runtime::Cancellation;
use openjiuwen_core::{
    agents::{
        runtime::{
            self,
            react::ReactRuntimeConfig,
            store::{InMemorySessionStore, SessionStore},
            ContextualTool, ExecutionBackend, ToolDecision, ToolExecutionContext, ToolGate,
            WorkspaceBinding,
        },
        AgentCard, ReActAgent, ReActConfig,
    },
    models::{Model, ModelClientConfig, ModelRequestConfig, ToolCall},
    tools::ToolInfo,
};
#[cfg(feature = "gateway-wechat")]
use openjiuwen_gateway::channel::adapters::wechat::{WechatAdapter, WechatConfig, WechatPairing};
use openjiuwen_gateway::{
    channel::{ChannelOutbox, ChannelService},
    core_run::{CoreDeps, GatewayPolicy, RegisteredTool, RunKind},
    cron::{schedule_tools, CronConfig, CronService, JobService},
    model::{Binding, Clock, JobSpec, SystemClock},
    store::FileGatewayStore,
    Error,
};
use serde_json::{json, Value};
use std::{
    collections::BTreeSet,
    ffi::c_void,
    path::PathBuf,
    ptr,
    sync::{
        atomic::{AtomicBool, Ordering},
        Arc, Mutex,
    },
    time::Duration,
};

/// Gateway 的授权/工具回调。返回 0 表示允许或执行成功。
pub type OpenJiuwenGatewayAuthorizeFn =
    unsafe extern "C" fn(*mut c_void, OpenJiuwenJsonView) -> i32;
/// 输出使用 openjiuwen_owned_json_clone 分配；context/args 仅在回调内有效。
pub type OpenJiuwenGatewayToolFn = unsafe extern "C" fn(
    *mut c_void,
    OpenJiuwenJsonView,
    OpenJiuwenJsonView,
    *mut OpenJiuwenOwnedJson,
    *mut OpenJiuwenError,
) -> i32;
/// 成功 create 后接管 userdata；最后一个后台回调退出后恰好销毁一次。
#[repr(C)]
#[derive(Clone, Copy)]
pub struct OpenJiuwenGatewayCallbacks {
    pub struct_size: u32,
    pub userdata: *mut c_void,
    pub authorize: Option<OpenJiuwenGatewayAuthorizeFn>,
    pub invoke_tool: Option<OpenJiuwenGatewayToolFn>,
    pub destroy: Option<OpenJiuwenUserdataDestroyFn>,
}
struct Callbacks(
    OpenJiuwenGatewayCallbacks,
    Mutex<Option<OpenJiuwenUserdataDestroyFn>>,
);
// Host 契约要求回调和 userdata 可被多线程调用。
unsafe impl Send for Callbacks {}
unsafe impl Sync for Callbacks {}
impl Drop for Callbacks {
    fn drop(&mut self) {
        if let Some(f) = self.1.get_mut().unwrap_or_else(|e| e.into_inner()).take() {
            unsafe { f(self.0.userdata) }
        }
    }
}
fn view(v: &Value) -> Vec<u8> {
    serde_json::to_vec(v).expect("JSON value")
}
fn jview(v: &[u8]) -> OpenJiuwenJsonView {
    OpenJiuwenJsonView {
        data: v.as_ptr(),
        size: v.len(),
    }
}
fn invalid(s: impl Into<String>) -> Error {
    Error::Invalid(s.into())
}
fn required<'a>(v: &'a Value, k: &str) -> Result<&'a str, Error> {
    v.get(k)
        .and_then(Value::as_str)
        .filter(|s| !s.is_empty())
        .ok_or_else(|| invalid(format!("missing string {k}")))
}
fn keys(v: &Value, allowed: &[&str]) -> Result<(), Error> {
    let obj = v.as_object().ok_or_else(|| invalid("expected object"))?;
    for k in obj.keys() {
        if !allowed.contains(&k.as_str()) {
            return Err(invalid(format!("unsupported field {k}")));
        }
    }
    Ok(())
}
struct Policy {
    owner: String,
    instance: String,
    tools: BTreeSet<String>,
    callbacks: Arc<Callbacks>,
}
impl Policy {
    fn authorize(&self, v: Value) -> Result<(), Error> {
        let data = view(&v);
        if unsafe {
            (self.callbacks.0.authorize.expect("validated"))(
                self.callbacks.0.userdata,
                jview(&data),
            )
        } == 0
        {
            Ok(())
        } else {
            Err(Error::Denied("Host denied request".into()))
        }
    }
}
impl GatewayPolicy for Policy {
    fn check_binding(&self, b: &Binding) -> Result<(), Error> {
        b.validate()?;
        if b.owner != self.owner || b.target.instance_id != self.instance {
            return Err(Error::Denied("owner/instance outside Host scope".into()));
        }
        self.authorize(json!({"action":"binding", "binding":b}))
    }
    fn allowed_tools(&self, b: &Binding, kind: RunKind) -> Result<BTreeSet<String>, Error> {
        self.check_binding(b)?;
        let mut names = self.tools.clone();
        if kind == RunKind::Chat {
            names.extend(
                [
                    "schedule_create",
                    "schedule_list",
                    "schedule_get",
                    "schedule_update",
                    "schedule_set_enabled",
                    "schedule_delete",
                ]
                .map(str::to_owned),
            );
        }
        Ok(names)
    }
}
struct Gate(Arc<Policy>, Arc<FileGatewayStore>);
fn context(ctx: &ToolExecutionContext) -> Value {
    json!({"identity":ctx.identity,"workspace":ctx.workspace,"allowed_tools":ctx.allowed_tools,
        "cancelled":ctx.cancel.is_cancelled(),"deadline_remaining_ms":ctx.deadline.map(|d| d.saturating_duration_since(tokio::time::Instant::now()).as_millis() as u64)})
}
fn trusted_context(store: &FileGatewayStore, ctx: &ToolExecutionContext) -> runtime::Result<Value> {
    let snapshot = store
        .snapshot()
        .map_err(|e| runtime::RuntimeError::new(runtime::ErrorKind::Storage, e.to_string()))?;
    let work = snapshot
        .work
        .get(&ctx.identity.run_id)
        .filter(|w| w.identity == ctx.identity)
        .ok_or_else(|| {
            runtime::RuntimeError::new(runtime::ErrorKind::Tool, "run has no trusted binding")
        })?;
    let mut value = context(ctx);
    value["binding"] = json!(work.binding);
    value["run_kind"] = json!(if matches!(
        work.source,
        openjiuwen_gateway::model::WorkSource::Inbox { .. }
    ) {
        "chat"
    } else {
        "cron"
    });
    Ok(value)
}
#[async_trait]
impl ToolGate for Gate {
    async fn decide(
        &self,
        ctx: &ToolExecutionContext,
        call: &ToolCall,
    ) -> runtime::Result<ToolDecision> {
        if !ctx.allowed_tools.contains(&call.name) {
            return Ok(ToolDecision::Deny {
                reason: "tool not granted".into(),
            });
        }
        let result = self.0.authorize(
            json!({"action":"tool", "context":trusted_context(&self.1,ctx)?, "call":call}),
        );
        Ok(match result {
            Ok(()) => ToolDecision::Allow,
            Err(e) => ToolDecision::Deny {
                reason: e.to_string(),
            },
        })
    }
    async fn validate_authorized(
        &self,
        ctx: &ToolExecutionContext,
        call: &ToolCall,
    ) -> runtime::Result<ToolDecision> {
        self.decide(ctx, call).await
    }
}
struct HostTool {
    store: Arc<FileGatewayStore>,
    name: String,
    callbacks: Arc<Callbacks>,
}
#[async_trait]
impl ContextualTool for HostTool {
    fn name(&self) -> &str {
        &self.name
    }
    async fn invoke(&self, ctx: &ToolExecutionContext, args: Value) -> runtime::Result<Value> {
        let cb = self.callbacks.clone();
        let ctx = view(&json!({"tool_name":self.name,"context":trusted_context(&self.store,ctx)?}));
        let args = view(&args);
        tokio::task::spawn_blocking(move || unsafe {
            let mut output = OpenJiuwenOwnedJson::default();
            let mut error = OpenJiuwenError::default();
            let status = cb.0.invoke_tool.expect("validated")(
                cb.0.userdata,
                jview(&ctx),
                jview(&args),
                &mut output,
                &mut error,
            );
            let bytes = take_owned_json(&mut output);
            let result = if status == 0 {
                serde_json::from_slice(&bytes).map_err(|e| {
                    runtime::RuntimeError::new(runtime::ErrorKind::Tool, e.to_string())
                })
            } else {
                Err(runtime::RuntimeError::new(
                    runtime::ErrorKind::Tool,
                    "Host tool callback failed",
                ))
            };
            clear_error(&mut error);
            result
        })
        .await
        .map_err(|e| runtime::RuntimeError::new(runtime::ErrorKind::Tool, e.to_string()))?
    }
}
struct Running {
    stop: tokio::sync::oneshot::Sender<Duration>,
    task: tokio::task::JoinHandle<Result<(), Error>>,
}
/// 不透明 Host 句柄；所有有返回值的操作由同一 Host 控制线程串行调用。
pub struct OpenJiuwenGateway {
    runtime: Arc<RuntimeInner>,
    store: Arc<FileGatewayStore>,
    core: CoreDeps,
    policy: Arc<Policy>,
    jobs: Arc<JobService>,
    outbox: ChannelOutbox,
    cron_config: CronConfig,
    #[cfg(feature = "gateway-wechat")]
    wechat: Arc<WechatAdapter>,
    running: Option<Running>,
    started_once: bool,
    durable: bool,
    operation_active: Arc<AtomicBool>,
    service_error: Arc<Mutex<Option<String>>>,
}
impl OpenJiuwenGateway {
    fn channels(&self) -> Result<ChannelService, Error> {
        let mut ch =
            ChannelService::new(self.store.clone(), self.core.clone(), Arc::new(SystemClock));
        #[cfg(feature = "gateway-wechat")]
        ch.register(&self.policy.instance, self.wechat.clone())?;
        for t in schedule_tools(self.jobs.clone()) {
            ch.register_run_tool(t)?;
        }
        Ok(ch)
    }
    fn create(
        runtime: Arc<RuntimeInner>,
        config: Value,
        callbacks: OpenJiuwenGatewayCallbacks,
    ) -> Result<Self, Error> {
        keys(
            &config,
            &[
                "schema_version",
                "root",
                "owner",
                "instance_id",
                "agent",
                "model_client",
                "model_request",
                "runtime",
                "cron",
                "wechat",
                "tools",
                "session_store",
            ],
        )?;
        if config["schema_version"].as_u64() != Some(1) {
            return Err(invalid("schema_version must be 1"));
        }
        let root = PathBuf::from(required(&config, "root")?);
        if !root.is_absolute() {
            return Err(invalid(
                "root must be an absolute private writable directory",
            ));
        }
        let owner = required(&config, "owner")?.to_owned();
        let instance = required(&config, "instance_id")?.to_owned();
        keys(
            &config["agent"],
            &[
                "custom_headers",
                "prompt_template_name",
                "prompt_template",
                "prompt_mode",
                "sys_operation_id",
                "context_engine_config",
                "context_processors",
                "workspace",
            ],
        )?;
        if let Some(v) = config["agent"].get("context_engine_config") {
            keys(
                v,
                &[
                    "max_context_message_num",
                    "default_window_round_num",
                    "default_window_message_num",
                    "enable_reload",
                    "enable_kv_cache_release",
                    "enable_tiktoken_counter",
                    "context_window_tokens",
                    "model_name",
                    "model_context_window_tokens",
                ],
            )?;
            if v.get("enable_tiktoken_counter").and_then(Value::as_bool) == Some(true) {
                return Err(invalid("tiktoken counter is not implemented by Core"));
            }
        }
        let agent: ReActConfig = serde_json::from_value(config["agent"].clone())?;
        agent.context_engine_config.validate().map_err(invalid)?;
        let mut client_json = config["model_client"].clone();
        let obj = client_json
            .as_object_mut()
            .ok_or_else(|| invalid("model_client must be object"))?;
        obj.entry("client_id").or_insert(json!("gateway-host"));
        obj.entry("api_key").or_insert(json!(""));
        obj.entry("verify_ssl").or_insert(json!(true));
        let client: ModelClientConfig = serde_json::from_value(client_json)?;
        let request: ModelRequestConfig = serde_json::from_value(config["model_request"].clone())?;
        // 仅创建客户端，不请求模型；无效 provider 在创建阶段即报告。
        Model::new(client.clone(), Some(request.clone())).map_err(|e| invalid(e.to_string()))?;
        let mut rc = ReactRuntimeConfig::default();
        if let Some(v) = config.get("runtime") {
            keys(
                v,
                &[
                    "streaming",
                    "context_processing",
                    "max_iterations",
                    "max_model_retries",
                    "lease_ttl_ms",
                    "context_tokens",
                    "output_tokens",
                    "capacity",
                ],
            )?;
            if let Some(x) = v.get("streaming") {
                rc.streaming = x
                    .as_bool()
                    .ok_or_else(|| invalid("streaming must be bool"))?;
            }
            if let Some(x) = v.get("context_processing") {
                rc.context_processing = x
                    .as_bool()
                    .ok_or_else(|| invalid("context_processing must be bool"))?;
            }
            for (name, target) in [
                ("max_iterations", &mut rc.max_iterations),
                ("max_model_retries", &mut rc.max_model_retries),
                ("context_tokens", &mut rc.budget.context_tokens),
                ("output_tokens", &mut rc.budget.output_tokens),
            ] {
                if let Some(x) = v.get(name) {
                    *target = u32::try_from(x.as_u64().ok_or_else(|| invalid(name))?)
                        .map_err(|_| invalid(name))?;
                }
            }
            if let Some(x) = v.get("lease_ttl_ms") {
                rc.lease_ttl = Duration::from_millis(
                    x.as_u64()
                        .filter(|n| *n >= 100)
                        .ok_or_else(|| invalid("lease_ttl_ms >= 100"))?,
                );
            }
        }
        if rc.max_iterations == 0
            || rc.budget.output_tokens == 0
            || rc.budget.output_tokens >= rc.budget.context_tokens
        {
            return Err(invalid("invalid runtime limits"));
        }
        let capacity = config
            .pointer("/runtime/capacity")
            .map(|x| {
                x.as_u64()
                    .filter(|n| (1..=1024).contains(n))
                    .ok_or_else(|| invalid("capacity must be 1..1024"))
            })
            .transpose()?
            .unwrap_or(1) as usize;
        let mut cron_config = CronConfig::default();
        if let Some(v) = config.get("cron") {
            keys(v, &["tick_interval_ms", "misfire_grace_secs"])?;
            if let Some(x) = v.get("tick_interval_ms") {
                cron_config.tick_interval = Duration::from_millis(
                    x.as_u64()
                        .filter(|n| *n > 0)
                        .ok_or_else(|| invalid("tick_interval_ms > 0"))?,
                );
            }
            if let Some(x) = v.get("misfire_grace_secs") {
                cron_config.misfire_grace_secs = x
                    .as_i64()
                    .filter(|n| *n >= 0)
                    .ok_or_else(|| invalid("misfire_grace_secs >= 0"))?;
            }
        }
        let schemas: Vec<ToolInfo> =
            serde_json::from_value(config.get("tools").cloned().unwrap_or(json!([])))?;
        let mut names = BTreeSet::new();
        for t in &schemas {
            if t.name.is_empty() || t.name.starts_with("schedule_") || !names.insert(t.name.clone())
            {
                return Err(invalid("empty/reserved/duplicate tool name"));
            }
        }
        if !schemas.is_empty() && callbacks.invoke_tool.is_none() {
            return Err(invalid("invoke_tool callback required"));
        }
        // create 失败不接管 userdata；构造结束前仅持有不带 destroy 的副本。
        let cb = Arc::new(Callbacks(
            OpenJiuwenGatewayCallbacks {
                destroy: None,
                ..callbacks
            },
            Mutex::new(None),
        ));
        let policy = Arc::new(Policy {
            owner,
            instance,
            tools: names,
            callbacks: cb.clone(),
        });
        std::fs::create_dir_all(&root)?;
        let store = Arc::new(FileGatewayStore::open_exclusive(root.join("gateway.json"))?);
        let tools = schemas
            .into_iter()
            .map(|schema| RegisteredTool {
                tool: Arc::new(HostTool {
                    name: schema.name.clone(),
                    store: store.clone(),
                    callbacks: cb.clone(),
                }),
                schema,
            })
            .collect();
        let backend = config
            .get("session_store")
            .and_then(Value::as_str)
            .unwrap_or("sqlite");
        let session_store: Arc<dyn SessionStore> = match backend {
            "memory" => Arc::new(InMemorySessionStore::default()),
            #[cfg(feature = "gateway-sqlite")]
            "sqlite" => Arc::new(runtime::store_sqlite::SqliteSessionStore::open(
                root.join("core_sessions.db"),
            )?),
            _ => {
                return Err(invalid(
                    "unsupported session_store; build gateway-sqlite for durable execution",
                ))
            }
        };
        let workspace = WorkspaceBinding {
            backend: ExecutionBackend::LocalControlled,
            project_id: format!("gateway-{}", policy.instance),
            repo_id: None,
            worktree_id: None,
            branch: None,
            root: root.clone(),
            cwd: root.clone(),
            data_dir: root.clone(),
            temp_dir: root.clone(),
        };
        let core = CoreDeps {
            store: session_store,
            factory: Arc::new(move |ctx: &ToolExecutionContext| {
                let mut a =
                    ReActAgent::new(AgentCard::new(&ctx.identity.agent_id, "gateway-host", ""));
                a.configure(agent.clone());
                a.set_llm(Some(
                    Model::new(client.clone(), Some(request.clone())).map_err(|e| {
                        runtime::RuntimeError::new(runtime::ErrorKind::Provider, e.to_string())
                    })?,
                ));
                Ok(a)
            }),
            gate: Arc::new(Gate(policy.clone(), store.clone())),
            workspace,
            tools,
            policy: policy.clone(),
            config: rc,
            capacity: Some(Arc::new(tokio::sync::Semaphore::new(capacity))),
        };
        let channels = ChannelService::new(store.clone(), core.clone(), Arc::new(SystemClock));
        #[cfg(feature = "gateway-wechat")]
        let mut channels = channels;
        #[cfg(feature = "gateway-wechat")]
        let wechat = {
            let mut c = WechatConfig::new(root.join("wechat"));
            c.instance_id = policy.instance.clone();
            if let Some(v) = config.get("wechat") {
                keys(
                    v,
                    &[
                        "api_base",
                        "poll_timeout_secs",
                        "context_max_age_secs",
                        "delivery_ttl_secs",
                        "messages_per_inbound",
                    ],
                )?;
                if let Some(x) = v.get("api_base") {
                    c.api_base = x
                        .as_str()
                        .ok_or_else(|| invalid("api_base must be string"))?
                        .into();
                }
                for (k, target) in [
                    ("poll_timeout_secs", &mut c.poll_timeout_secs),
                    ("context_max_age_secs", &mut c.context_max_age_secs),
                    ("delivery_ttl_secs", &mut c.delivery_ttl_secs),
                ] {
                    if let Some(x) = v.get(k) {
                        *target = x.as_u64().ok_or_else(|| invalid(k))?;
                    }
                }
                if let Some(x) = v.get("messages_per_inbound") {
                    c.messages_per_inbound =
                        u32::try_from(x.as_u64().ok_or_else(|| invalid("messages_per_inbound"))?)
                            .map_err(|_| invalid("messages_per_inbound"))?;
                }
            }
            let a = Arc::new(WechatAdapter::new(c, Arc::new(SystemClock))?);
            channels.register(&policy.instance, a.clone())?;
            a
        };
        #[cfg(not(feature = "gateway-wechat"))]
        if config.get("wechat").is_some() {
            return Err(invalid("build gateway-wechat to use WeChat"));
        }
        let jobs = Arc::new(JobService::new(
            store.clone(),
            channels.capabilities(),
            core.clone(),
            Arc::new(SystemClock),
        ));
        let outbox = channels.outbox();
        // 最后一步转移所有权；此时 Arc 已共享，使用独立 guard 保证 destroy 时机。
        let result = Self {
            runtime,
            store,
            core,
            policy,
            jobs,
            outbox,
            cron_config,
            #[cfg(feature = "gateway-wechat")]
            wechat,
            running: None,
            started_once: false,
            durable: backend == "sqlite",
            operation_active: Arc::new(AtomicBool::new(false)),
            service_error: Arc::new(Mutex::new(None)),
        };
        *cb.1.lock().unwrap_or_else(|e| e.into_inner()) = callbacks.destroy;
        Ok(result)
    }

    fn command(&self, request: Value) -> Result<Value, Error> {
        let op = required(&request, "op")?;
        let owner = &self.policy.owner;
        match op {
            "job_create" => {
                keys(&request, &["op", "spec", "binding", "key"])?;
                let b: Binding = serde_json::from_value(request["binding"].clone())?;
                Ok(serde_json::to_value(self.jobs.create(
                    serde_json::from_value(request["spec"].clone())?,
                    b,
                    required(&request, "key")?.into(),
                )?)?)
            }
            "job_list" => {
                keys(&request, &["op"])?;
                Ok(serde_json::to_value(self.jobs.list(owner)?)?)
            }
            "job_get" => {
                keys(&request, &["op", "id"])?;
                Ok(serde_json::to_value(
                    self.jobs.get(required(&request, "id")?, owner)?,
                )?)
            }
            "job_update" | "job_set_enabled" | "job_delete" => {
                keys(
                    &request,
                    match op {
                        "job_update" => &["op", "id", "expected_revision", "spec"],
                        "job_set_enabled" => &["op", "id", "expected_revision", "enabled"],
                        _ => &["op", "id", "expected_revision"],
                    },
                )?;
                let id = required(&request, "id")?;
                let revision = request["expected_revision"]
                    .as_u64()
                    .ok_or_else(|| invalid("expected_revision required"))?;
                match op {
                    "job_update" => Ok(serde_json::to_value(self.jobs.update(
                        id,
                        owner,
                        revision,
                        serde_json::from_value::<JobSpec>(request["spec"].clone())?,
                    )?)?),
                    "job_set_enabled" => Ok(serde_json::to_value(
                        self.jobs.set_enabled(
                            id,
                            owner,
                            revision,
                            request["enabled"]
                                .as_bool()
                                .ok_or_else(|| invalid("enabled must be bool"))?,
                        )?,
                    )?),
                    _ => {
                        self.jobs.remove(id, owner, revision)?;
                        Ok(json!({"deleted":true}))
                    }
                }
            }
            "send" => {
                keys(&request, &["op", "binding", "key", "text"])?;
                let b: Binding = serde_json::from_value(request["binding"].clone())?;
                self.policy.check_binding(&b)?;
                Ok(
                    json!({"delivery_id":self.outbox.enqueue(required(&request,"key")?.into(),b,required(&request,"text")?.into(),SystemClock.now())?}),
                )
            }
            "capabilities" => {
                keys(&request, &["op"])?;
                Ok(
                    json!({"schema_version":1,"wechat":cfg!(feature="gateway-wechat"),"session_store":if self.durable {"sqlite"}else{"memory"},"schedule_kinds":["at","every","cron"],"schedule_tools":true,"tool_callback":"blocking_worker","per_work_cancel":false,"per_work_retry":false}),
                )
            }
            "status" => {
                keys(&request, &["op"])?;
                let s = self.store.snapshot()?;
                let service = match &self.running {
                    Some(r) if r.task.is_finished() => "terminated",
                    Some(_) => "running",
                    None if self.started_once => "stopped",
                    _ => "configured",
                };
                let v = json!({"service":service,"revision":s.revision,"jobs":s.jobs.len(),"work":s.work.len(),"deliveries":s.deliveries.len(),"session_store_durable":self.durable,"service_error":self.service_error.lock().map_err(|_|Error::Service("service status mutex poisoned".into()))?.clone()});
                #[cfg(feature = "gateway-wechat")]
                let v = {
                    let mut v = v;
                    v["wechat"] = json!({"status":format!("{:?}",*self.wechat.subscribe_status().borrow()),"account":self.wechat.account_info()?.map(|a|json!({"bot_id":a.bot_id,"needs_login":a.needs_login})),"bindings":self.wechat.bindings()?});
                    v
                };
                Ok(v)
            }
            "work_list" | "delivery_list" => {
                keys(&request, &["op", "offset", "limit"])?;
                let offset = request
                    .get("offset")
                    .map(|x| x.as_u64().ok_or_else(|| invalid("offset must be integer")))
                    .transpose()?
                    .unwrap_or(0) as usize;
                let limit = request
                    .get("limit")
                    .map(|x| {
                        x.as_u64()
                            .filter(|n| (1..=1000).contains(n))
                            .ok_or_else(|| invalid("limit must be 1..1000"))
                    })
                    .transpose()?
                    .unwrap_or(100) as usize;
                let s = self.store.snapshot()?;
                let values: Vec<Value> = if op == "work_list" {
                    s.work.into_values().filter(|w|w.binding.owner==*owner).map(|w|{self.policy.check_binding(&w.binding)?;Ok(json!({"id":w.id,"identity":w.identity,"source":w.source,"status":w.status,"result":w.result,"error":w.error}))}).collect::<Result<_,Error>>()?
                } else {
                    s.deliveries.into_values().filter(|d|d.binding.owner==*owner).map(|d|{self.policy.check_binding(&d.binding)?;Ok(json!({"id":d.id,"status":d.status,"attempts":d.attempts,"receipt":d.receipt,"error":d.error}))}).collect::<Result<_,Error>>()?
                };
                Ok(
                    json!({"total":values.len(),"items":values.into_iter().skip(offset).take(limit).collect::<Vec<_>>()}),
                )
            }
            _ => Err(invalid("unsupported gateway operation")),
        }
    }
}

fn map_error(e: Error) -> (i32, String) {
    let code = match &e {
        Error::Invalid(_) | Error::Json(_) => STATUS_INVALID_ARGUMENT,
        Error::NotFound(_) => STATUS_NOT_FOUND,
        Error::Conflict(_) => -20,
        Error::Denied(_) => -21,
        Error::Io(_) => -22,
        _ => -23,
    };
    (code, e.to_string())
}
/// 创建 Gateway；成功时接管 callbacks.userdata，失败时由 Host 保留。
/// # Safety
/// 所有指针有效，output/error 初始化为零；Host 串行调用并避免从回调重入。
#[no_mangle]
pub unsafe extern "C" fn openjiuwen_gateway_create(
    runtime: *mut OpenJiuwenRuntime,
    config: OpenJiuwenJsonView,
    callbacks: *const OpenJiuwenGatewayCallbacks,
    output: *mut *mut OpenJiuwenGateway,
    error: *mut OpenJiuwenError,
) -> i32 {
    crate::boundary(error, || {
        let out = output
            .as_mut()
            .ok_or_else(|| crate::invalid("output is null"))?;
        *out = ptr::null_mut();
        let rt = runtime
            .as_ref()
            .ok_or_else(|| crate::invalid("runtime is null"))?;
        if callbacks.is_null() {
            return Err(crate::invalid("callbacks is null"));
        }
        let size = ptr::read(callbacks.cast::<u32>());
        // 先读固定前缀，再读取完整回调表。
        validate_struct_size(
            size,
            std::mem::size_of::<OpenJiuwenGatewayCallbacks>(),
            "gateway callbacks",
        )
        .map_err(crate::invalid)?;
        let p = &*callbacks;
        if p.authorize.is_none() {
            return Err(crate::invalid("authorize callback required"));
        }
        let config = json_from_view(config).map_err(crate::invalid)?;
        let g = OpenJiuwenGateway::create(rt.inner.clone(), config, *p).map_err(map_error)?;
        *out = Box::into_raw(Box::new(g));
        Ok(STATUS_OK)
    })
}
/// 同步管理/查询入口；op 的固定 schema 见 Gateway C API 文档。
/// # Safety
/// 有效句柄；output/error 初始化为零；仅从 Host 控制线程调用。
#[no_mangle]
pub unsafe extern "C" fn openjiuwen_gateway_command(
    gateway: *mut OpenJiuwenGateway,
    request: OpenJiuwenJsonView,
    output: *mut OpenJiuwenOwnedJson,
    error: *mut OpenJiuwenError,
) -> i32 {
    crate::boundary(error, || {
        if output.is_null() {
            return Err(crate::invalid("output is null"));
        }
        let g = gateway
            .as_ref()
            .ok_or_else(|| crate::invalid("gateway is null"))?;
        let value = g
            .command(json_from_view(request).map_err(crate::invalid)?)
            .map_err(map_error)?;
        write_json(output, &value).map_err(crate::invalid)?;
        Ok(STATUS_OK)
    })
}
/// 启动微信 Channel 和 Cron；微信必须先登录并配对。启动失败会回滚已启动部分。
/// # Safety
/// 有效且未并发使用的 Gateway；不可在 Tokio worker 或回调中调用。
#[no_mangle]
pub unsafe extern "C" fn openjiuwen_gateway_start(
    gateway: *mut OpenJiuwenGateway,
    error: *mut OpenJiuwenError,
) -> i32 {
    crate::boundary(error, || {
        let g = gateway
            .as_mut()
            .ok_or_else(|| crate::invalid("gateway is null"))?;
        if g.operation_active.load(Ordering::Acquire) {
            return Err((-20, "login/pair operation active".into()));
        }
        if g.running.is_some() {
            return Err((
                -20,
                "gateway already started; shutdown before restarting".into(),
            ));
        }
        let channels = g.channels().map_err(map_error)?;
        let cron = CronService::new(
            g.store.clone(),
            g.core.clone(),
            g.outbox.clone(),
            Arc::new(SystemClock),
            g.cron_config.clone(),
        )
        .map_err(map_error)?;
        let (tx, rx) = tokio::sync::oneshot::channel::<Duration>();
        let (ready_tx, ready_rx) = tokio::sync::oneshot::channel();
        let service_error = g.service_error.clone();
        *service_error
            .lock()
            .map_err(|_| (-23, "service status mutex poisoned".into()))? = None;
        let task = g.runtime.runtime.spawn(async move {
            let mut channel = match channels.start().await {
                Ok(handle) => handle,
                Err(error) => {
                    let _ = ready_tx.send(Err(error.to_string()));
                    return Err(error);
                }
            };
            let mut cron = match cron.start().await {
                Ok(handle) => handle,
                Err(error) => {
                    let cleanup = channel.shutdown(Duration::from_secs(5)).await;
                    let _ = ready_tx.send(Err(error.to_string()));
                    return Err(match cleanup {
                        Ok(()) => error,
                        Err(e) => Error::Service(format!("{error}; Channel cleanup: {e}")),
                    });
                }
            };
            let _ = ready_tx.send(Ok(()));
            let (outcome, grace) = tokio::select! {
                result = rx => (Ok(()), result.unwrap_or(Duration::from_secs(5))),
                result = channel.wait_terminated() => (result, Duration::from_secs(5)),
                result = cron.wait_terminated() => (result, Duration::from_secs(5)),
            };
            channel.stop_ingress();
            cron.stop_triggers();
            channel.stop_runs();
            cron.stop_runs();
            let deadline = tokio::time::Instant::now() + grace;
            let ingress = channel.drain_ingress(deadline).await;
            let chat = channel.drain_runs(deadline).await;
            let scheduled = cron.drain_runs(deadline).await;
            let outbound = channel.drain_outbound(deadline).await;
            let result = outcome.and(ingress).and(chat).and(scheduled).and(outbound);
            *service_error.lock().unwrap_or_else(|e| e.into_inner()) =
                result.as_ref().err().map(ToString::to_string);
            result
        });
        let ready = g.runtime.runtime.block_on(ready_rx);
        match ready {
            Ok(Ok(())) => {
                g.running = Some(Running { stop: tx, task });
                g.started_once = true;
                Ok(STATUS_OK)
            }
            _ => {
                let result = g.runtime.runtime.block_on(task);
                Err(map_error(match result {
                    Ok(Err(e)) => e,
                    _ => Error::Service("startup task terminated".into()),
                }))
            }
        }
    })
}
/// 使用同一个 grace 截止时间停止接入、领取和出站；即使返回错误也执行全部清理步骤。
/// # Safety
/// 有效且未并发使用的 Gateway；不可从回调调用。
#[no_mangle]
pub unsafe extern "C" fn openjiuwen_gateway_shutdown(
    gateway: *mut OpenJiuwenGateway,
    grace_ms: u64,
    error: *mut OpenJiuwenError,
) -> i32 {
    crate::boundary(error, || {
        if grace_ms > 300_000 {
            return Err(crate::invalid("grace_ms exceeds 300000"));
        }
        let g = gateway
            .as_mut()
            .ok_or_else(|| crate::invalid("gateway is null"))?;
        if let Some(r) = g.running.take() {
            let _ = r.stop.send(Duration::from_millis(grace_ms));
            g.runtime
                .runtime
                .block_on(r.task)
                .map_err(|e| (-23, e.to_string()))?
                .map_err(map_error)?;
        }
        Ok(STATUS_OK)
    })
}
/// 销毁前须 shutdown。兜底中止后台任务；userdata 由仍在运行的回调保活。
/// # Safety
/// 句柄只释放一次，且不与其他入口并发。
#[no_mangle]
pub unsafe extern "C" fn openjiuwen_gateway_free(gateway: *mut OpenJiuwenGateway) {
    if !gateway.is_null() {
        let mut g = Box::from_raw(gateway);
        if let Some(r) = g.running.take() {
            r.task.abort();
        }
    }
}

/// 微信登录或配对操作；poll 非阻塞，cancel/free 可取消等待。
#[cfg(feature = "gateway-wechat")]
struct OperationGuard(Arc<AtomicBool>);
#[cfg(feature = "gateway-wechat")]
impl Drop for OperationGuard {
    fn drop(&mut self) {
        self.0.store(false, Ordering::Release);
    }
}
/// 异步操作持有 runtime，允许 Gateway 在取消后先释放。
#[cfg(feature = "gateway-wechat")]
pub struct OpenJiuwenGatewayOperation {
    _runtime: Arc<RuntimeInner>,
    state: Arc<Mutex<Value>>,
    cancel: Cancellation,
    task: tokio::task::JoinHandle<()>,
}
#[cfg(feature = "gateway-wechat")]
impl Drop for OpenJiuwenGatewayOperation {
    fn drop(&mut self) {
        self.cancel.cancel();
        self.task.abort();
    }
}
/// 开始扫码登录或配对。request={kind:login} 或 {kind:pair}。
/// # Safety
/// Gateway 未启动；output/error 已初始化；操作句柄只释放一次。
#[cfg(feature = "gateway-wechat")]
#[no_mangle]
pub unsafe extern "C" fn openjiuwen_gateway_wechat_begin(
    gateway: *mut OpenJiuwenGateway,
    request: OpenJiuwenJsonView,
    output: *mut *mut OpenJiuwenGatewayOperation,
    error: *mut OpenJiuwenError,
) -> i32 {
    crate::boundary(error, || {
        let out = output
            .as_mut()
            .ok_or_else(|| crate::invalid("output is null"))?;
        *out = ptr::null_mut();
        let g = gateway
            .as_mut()
            .ok_or_else(|| crate::invalid("gateway is null"))?;
        if g.running.is_some() {
            return Err((-20, "stop gateway before login/pair".into()));
        }
        let req = json_from_view(request).map_err(crate::invalid)?;
        keys(&req, &["kind"]).map_err(map_error)?;
        let kind = required(&req, "kind").map_err(map_error)?.to_owned();
        if kind != "login" && kind != "pair" {
            return Err(crate::invalid("kind must be login or pair"));
        }
        if g.operation_active.swap(true, Ordering::AcqRel) {
            return Err((-20, "login/pair operation already active".into()));
        }
        let guard = OperationGuard(g.operation_active.clone());
        let adapter = g.wechat.clone();
        let owner = g.policy.owner.clone();
        let cancel = Cancellation::default();
        let stop = cancel.clone();
        let state = Arc::new(Mutex::new(json!({"state":"pending"})));
        let shared = state.clone();
        let task=g.runtime.runtime.spawn(async move {
            let _guard = guard;
            let result:Result<Value,Error>=async {
                if kind=="login" {
                    let qr=adapter.request_login(&stop).await?;
                    *shared.lock().unwrap_or_else(|e|e.into_inner())=json!({"state":"waiting_scan","qr_content":qr.display,"qr_svg":qr.render_svg()?});
                    let a=adapter.finish_login(&qr,&stop).await?;Ok(json!({"bot_id":a.bot_id,"needs_login":a.needs_login}))
                } else {
                    let p=WechatPairing::new(owner)?;*shared.lock().unwrap_or_else(|e|e.into_inner())=json!({"state":"waiting_pair","pairing_code":p.code()});
                    adapter.pair(&p,stop.clone()).await?;Ok(json!({"bindings":adapter.bindings()?}))
                }
            }.await;
            *shared.lock().unwrap_or_else(|e|e.into_inner())=match result {Ok(v)=>json!({"state":"completed","result":v}),Err(e)=>{let(code,message)=map_error(e);json!({"state":if stop.is_cancelled(){"cancelled"}else{"failed"},"code":code,"error":message})}};
        });
        *out = Box::into_raw(Box::new(OpenJiuwenGatewayOperation {
            _runtime: g.runtime.clone(),
            state,
            cancel,
            task,
        }));
        Ok(STATUS_OK)
    })
}
/// 查询操作快照；不暴露 bot token。
/// # Safety
/// op 有效；output/error 初始化为零。
#[cfg(feature = "gateway-wechat")]
#[no_mangle]
pub unsafe extern "C" fn openjiuwen_gateway_operation_poll(
    op: *mut OpenJiuwenGatewayOperation,
    output: *mut OpenJiuwenOwnedJson,
    error: *mut OpenJiuwenError,
) -> i32 {
    crate::boundary(error, || {
        let op = op
            .as_ref()
            .ok_or_else(|| crate::invalid("operation is null"))?;
        let value = op
            .state
            .lock()
            .map_err(|_| crate::invalid("operation mutex poisoned"))?;
        write_json(output, &value).map_err(crate::invalid)?;
        Ok(STATUS_OK)
    })
}
/// 请求取消；poll 观察终态后 free，或直接 free 中止等待。
/// # Safety
/// op 是有效操作句柄。
#[cfg(feature = "gateway-wechat")]
#[no_mangle]
pub unsafe extern "C" fn openjiuwen_gateway_operation_cancel(op: *mut OpenJiuwenGatewayOperation) {
    if let Some(op) = op.as_ref() {
        op.cancel.cancel();
    }
}
/// 取消并释放操作句柄；操作独立保活适配器，可先于或后于 Gateway 释放。
/// # Safety
/// 不与 poll 并发，且只释放一次。
#[cfg(feature = "gateway-wechat")]
#[no_mangle]
pub unsafe extern "C" fn openjiuwen_gateway_operation_free(op: *mut OpenJiuwenGatewayOperation) {
    if !op.is_null() {
        let mut operation = Box::from_raw(op);
        operation.cancel.cancel();
        operation.task.abort();
        let _ = operation._runtime.runtime.block_on(&mut operation.task);
        drop(operation);
    }
}
#[cfg(all(test, feature = "gateway-wechat"))]
mod tests {
    use super::*;
    use std::sync::atomic::{AtomicUsize, Ordering};
    unsafe extern "C" fn allow(_: *mut c_void, _: OpenJiuwenJsonView) -> i32 {
        0
    }
    unsafe extern "C" fn destroy(p: *mut c_void) {
        (*(p as *const AtomicUsize)).fetch_add(1, Ordering::SeqCst);
    }
    fn config() -> Value {
        static NEXT: AtomicUsize = AtomicUsize::new(0);
        let root = std::env::temp_dir().join(format!(
            "jiuwen-capi-gateway-test-{}-{}-{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos(),
            NEXT.fetch_add(1, Ordering::SeqCst)
        ));
        json!({"schema_version":1,"root":root,"owner":"owner","instance_id":"wechat","session_store":"memory","agent":{},
            "model_client":{"client_id":"test","client_provider":"OpenAI","api_key":"fixture","api_base":"http://127.0.0.1:1"},"model_request":{"model_name":"fixture"}})
    }
    fn callbacks(drops: &AtomicUsize) -> OpenJiuwenGatewayCallbacks {
        OpenJiuwenGatewayCallbacks {
            struct_size: std::mem::size_of::<OpenJiuwenGatewayCallbacks>() as u32,
            userdata: drops as *const _ as *mut c_void,
            authorize: Some(allow),
            invoke_tool: None,
            destroy: Some(destroy),
        }
    }
    #[test]
    fn invalid_config_does_not_take_userdata_or_create_state() {
        let drops = AtomicUsize::new(0);
        let mut c = config();
        c["unexpected"] = json!(true);
        let rt = Arc::new(RuntimeInner::new(None).unwrap());
        assert!(OpenJiuwenGateway::create(rt, c.clone(), callbacks(&drops)).is_err());
        assert_eq!(drops.load(Ordering::SeqCst), 0);
        assert!(!PathBuf::from(c["root"].as_str().unwrap()).exists());
    }
    #[test]
    fn undersized_callback_prefix_is_rejected_without_reading_tail() {
        unsafe {
            let mut rt = OpenJiuwenRuntime {
                inner: Arc::new(RuntimeInner::new(None).unwrap()),
            };
            let prefix = 4u32;
            let mut output = ptr::null_mut();
            let mut error = OpenJiuwenError::default();
            assert_eq!(
                openjiuwen_gateway_create(
                    &mut rt,
                    OpenJiuwenJsonView::default(),
                    (&prefix as *const u32).cast(),
                    &mut output,
                    &mut error
                ),
                STATUS_INVALID_ARGUMENT
            );
            assert!(output.is_null());
            clear_error(&mut error);
        }
    }
    #[test]
    fn durable_jobs_keep_revision_idempotency_and_owner_checks() {
        let drops = AtomicUsize::new(0);
        let c = config();
        let root = PathBuf::from(c["root"].as_str().unwrap());
        let rt = Arc::new(RuntimeInner::new(None).unwrap());
        let g = OpenJiuwenGateway::create(rt.clone(), c.clone(), callbacks(&drops)).unwrap();
        assert!(matches!(
            OpenJiuwenGateway::create(rt.clone(), c.clone(), callbacks(&drops)),
            Err(Error::Conflict(_))
        ));
        let b = json!({"owner":"owner","target":{"instance_id":"wechat","tenant_id":"bot","conversation_id":"peer","thread_id":null}});
        let req = json!({"op":"job_create","spec":{"schedule":{"kind":"every","every_seconds":3600},"prompt":"fixture"},"binding":b,"key":"unique"});
        let job = g.command(req.clone()).unwrap();
        assert_eq!(g.command(req).unwrap()["id"], job["id"]);
        let mut deny = b.clone();
        deny["owner"] = json!("other");
        assert!(matches!(
            g.command(json!({"op":"send","binding":deny,"key":"x","text":"no"})),
            Err(Error::Denied(_))
        ));
        assert!(matches!(
            g.command(
                json!({"op":"job_set_enabled","id":job["id"],"expected_revision":0,"enabled":false})
            ),
            Err(Error::Conflict(_))
        ));
        let changed=g.command(json!({"op":"job_set_enabled","id":job["id"],"expected_revision":1,"enabled":false})).unwrap();
        assert_eq!(changed["revision"], 2);
        drop(g);
        assert_eq!(drops.load(Ordering::SeqCst), 1);
        let g = OpenJiuwenGateway::create(rt, c, callbacks(&drops)).unwrap();
        assert_eq!(
            g.command(json!({"op":"job_get","id":job["id"]})).unwrap()["revision"],
            2
        );
        drop(g);
        assert_eq!(drops.load(Ordering::SeqCst), 2);
        std::fs::remove_dir_all(root).unwrap();
    }
}
