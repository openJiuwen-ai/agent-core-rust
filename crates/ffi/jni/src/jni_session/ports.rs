//! 让宿主提供模型、工具、存储与输出。会话代际、轮次和执行权由 Rust SessionEngine 管理。

use super::callbacks::Events;
use super::*;
use async_trait::async_trait;
use serde::Deserialize;
use std::collections::HashSet;

pub(super) fn start(host: Host, args: Value) -> BridgeResult<Arc<DuplexReActAgent>> {
    let definition = field(&args, "definition")?;
    let mut ports = Bindings::new(Arc::new(host.clone()), Arc::new(host.clone()));
    ports.hooks = Arc::new(HookBinding {
        host: host.clone(),
        keys: field(&args, "metadataKeys")?,
    });
    if field(&args, "replies")? {
        ports.replies = Some(Arc::new(host.clone()));
    }
    for name in field::<Vec<String>>(&args, "matchers")? {
        ports.matchers.insert(
            name.clone(),
            Arc::new(Named {
                host: host.clone(),
                grants: Arc::default(),
                name,
            }),
        );
    }
    let mut routes = HashMap::new();
    for (alias, name) in field::<HashMap<String, String>>(&args, "executors")? {
        let route = routes.entry(name.clone()).or_insert_with(|| {
            Arc::new(Named {
                host: host.clone(),
                name,
                grants: Arc::default(),
            })
        });
        ports.executors.insert(alias, route.clone());
    }
    let storage = host.clone();
    ports.context_factory = Arc::new(move |scope, generation| {
        Arc::new(Storage {
            host: storage.clone(),
            scope: scope.clone(),
            generation,
            archive: Default::default(),
        })
    });
    let boundary = field::<Option<ReceiptBoundary>>(&args, "receiptBoundary")?.unwrap_or_default();
    let diagnostics: Option<SessionDiagnostics> = if field(&args, "tracing")? {
        Some(Arc::new(move |generation, status, event| {
            let _ = host.now::<()>(
                "diagnostics",
                json!({"generation":generation,"status":status,"event":event}),
            );
        }))
    } else {
        None
    };
    let agent = if boundary == ReceiptBoundary::Commit && diagnostics.is_none() {
        DuplexReActAgent::for_sessions(definition, ports)
    } else {
        DuplexReActAgent::for_sessions_with_options(definition, ports, boundary, diagnostics)
    };
    agent.map_err(|e| e.to_string())
}

struct Storage {
    host: Host,
    scope: Scope,
    generation: u64,
    archive: std::sync::OnceLock<Arc<dyn ArchiveEngine>>,
}

#[derive(Deserialize)]
struct Loaded {
    snapshot: Snapshot,
    archive: bool,
    custom: bool,
}

struct JavaArchive {
    host: Host,
    generation: u64,
    custom: bool,
}

#[async_trait]
impl ArchiveEngine for JavaArchive {
    async fn prepare_archive(&self, request: ArchiveRequest) -> PortResult<ArchiveResult> {
        self.host
            .call(
                "archive",
                json!({"generation":self.generation,"key":request.key,
            "draft":request.draft,"origin":request.origin,"remaining":request.remaining}),
                Some(request.live),
            )
            .await
    }

    fn publish_prepared(&self, write: &Write, origin: &View) -> PortResult<Option<Snapshot>> {
        // 内建端口由 Rust 追加并修复分片。只有自管快照的 Java 端口需要同步发布。
        if !self.custom {
            return Ok(None);
        }
        self.host
            .now(
                "publish",
                json!({"generation":self.generation,"write":write,"origin":origin}),
            )
            .map(Some)
    }
}

#[async_trait]
impl Context for Storage {
    fn archive_engine(&self) -> Option<Arc<dyn ArchiveEngine>> {
        self.archive.get().cloned()
    }

    async fn load(&self, minimum: u64) -> PortResult<Snapshot> {
        let loaded: Loaded = self
            .host
            .call(
                "load",
                json!({"scope":self.scope,"generation":self.generation,"minimum":minimum}),
                None,
            )
            .await?;
        if loaded.archive {
            self.archive
                .set(Arc::new(JavaArchive {
                    host: self.host.clone(),
                    generation: self.generation,
                    custom: loaded.custom,
                }))
                .map_err(|_| PortError::invalid("duplicate archive binding"))?;
        }
        Ok(loaded.snapshot)
    }

    async fn get_context_window(
        &self,
        round: &RoundInput,
        purpose: WindowUse,
    ) -> PortResult<Vec<Message>> {
        self.host
            .call(
                "window",
                json!({"generation":self.generation,"round":round,"use":purpose}),
                None,
            )
            .await
    }

    fn process(&self, write: &Write, origin: &View) -> PortResult<Vec<Message>> {
        self.host.now(
            "process",
            json!({"generation":self.generation,"write":write,"origin":origin}),
        )
    }

    async fn persist(&self, write: &Write) -> PortResult<Receipts> {
        self.host
            .call(
                "persist",
                json!({"generation":self.generation,"write":write}),
                None,
            )
            .await
    }

    async fn lookup(&self, key: &str) -> PortResult<Receipts> {
        self.host
            .call(
                "lookup",
                json!({"generation":self.generation,"commitId":key}),
                None,
            )
            .await
    }

    async fn close(&self) {
        self.host
            .notify(
                "contextClose",
                "close",
                json!({"generation":self.generation}),
                || {
                    format!(
                        "agentId={} sessionId={} generation={}",
                        self.scope.agent_id, self.scope.session_id, self.generation
                    )
                },
            )
            .await;
    }
}

impl Host {
    // 只在通知失败时格式化定位字段，不记录请求正文、工具载荷或异常消息。
    async fn notify(
        &self,
        action: &str,
        op: &'static str,
        args: Value,
        context: impl FnOnce() -> String,
    ) {
        if let Err(error) = self.call::<()>(op, args, None).await {
            let kind = match error {
                PortError::Failure { .. } => "Failure",
                PortError::RoundStop { .. } => "RoundStop",
                PortError::ToolRejected(_) => "ToolRejected",
            };
            let details = context().replace(
                |c: char| c.is_control() || matches!(c, '\u{2028}' | '\u{2029}'),
                "_",
            );
            log::warn!("Observer failed action={action} {details} errorType={kind}");
        }
    }
}

// 请求身份在核心冻结。Java 装配时只选择一次阶段适配器或旧接口。
struct HookBinding {
    host: Host,
    keys: HashSet<String>,
}

impl Hooks for HookBinding {
    fn stage_hooks(&self) -> Option<Arc<dyn StageHooks>> {
        Some(Arc::new(self.host.clone()))
    }
    fn metadata_keys(&self) -> HashSet<String> {
        self.keys.clone()
    }
}

#[async_trait]
impl StageHooks for Host {
    async fn before_invoke(&self, ctx: HookContext<Input>) -> PortResult<Input> {
        self.call(
            "beforeInvoke",
            json!({"scope":ctx.scope,"generation":ctx.generation,
            "input":ctx.payload,"metadata":ctx.metadata}),
            Some(ctx.live),
        )
        .await
    }

    async fn after_invoke(&self, ctx: HookContext<InvokeEnd>) {
        let InvokeEnd { input, terminal } = ctx.payload;
        self.notify(
            "afterInvoke",
            "afterInvoke",
            json!({"scope":ctx.scope,"generation":ctx.generation,
            "input":input,"receipt":terminal,"metadata":ctx.metadata}),
            || {
                format!(
                    "agentId={} sessionId={} generation={} inputId={}",
                    ctx.scope.agent_id, ctx.scope.session_id, ctx.generation, input.input_id
                )
            },
        )
        .await;
    }

    async fn on_model_exception(&self, ctx: HookContext<ModelFaultInfo>) {
        let ModelFaultInfo {
            input,
            attempt,
            reason,
        } = ctx.payload;
        self.notify(
            "modelFault",
            "modelException",
            json!({"round":input,"attempt":attempt,
            "reason":reason,"metadata":ctx.metadata}),
            || {
                format!(
                    "agentId={} sessionId={} generation={} epoch={} attempt={attempt}",
                    ctx.scope.agent_id, ctx.scope.session_id, ctx.generation, input.view.epoch
                )
            },
        )
        .await;
    }

    async fn before_round(&self, ctx: HookContext<RoundStart>) -> PortResult<View> {
        self.call(
            "beforeRound",
            json!({"view":ctx.payload.view,"budget":ctx.payload.budget,
            "metadata":ctx.metadata}),
            Some(ctx.live),
        )
        .await
    }

    async fn before_model_call(&self, ctx: HookContext<RoundInput>) -> PortResult<RoundInput> {
        self.call(
            "beforeModel",
            json!({"round":ctx.payload,"metadata":ctx.metadata}),
            Some(ctx.live),
        )
        .await
    }

    async fn after_model_call(&self, ctx: HookContext<ModelEnd>) -> PortResult<Answer> {
        let ModelEnd {
            input,
            answer,
            prefix,
        } = ctx.payload;
        self.call(
            "afterModel",
            json!({"round":input,"answer":answer,"prefix":prefix,
            "metadata":ctx.metadata}),
            Some(ctx.live),
        )
        .await
    }

    async fn after_round(&self, ctx: HookContext<RoundEnd>) -> PortResult<Answer> {
        let RoundEnd {
            input,
            answer,
            completion,
        } = ctx.payload;
        self.call(
            "afterRound",
            json!({"round":input,"answer":answer,"completion":completion,
            "metadata":ctx.metadata}),
            Some(ctx.live),
        )
        .await
    }

    async fn failure(&self, ctx: HookContext<FallbackInfo>) -> PortResult<Answer> {
        let FallbackInfo {
            view,
            input,
            reason,
        } = ctx.payload;
        self.call(
            "failure",
            json!({"view":view,"input":input,"reason":reason,
            "metadata":ctx.metadata}),
            Some(ctx.live),
        )
        .await
    }
}

impl Model for Host {
    fn generate(&self, round: RoundInput, sink: FrameSink) -> Handle {
        self.task("generate", json!({"round":round}), Events::Model(sink))
    }
}

#[derive(Eq, PartialEq, Hash)]
struct ProjectionKey {
    projection_id: u64,
    generation: u64,
    group: String,
    call: String,
    attempt: u32,
    delivery: String,
    version: i64,
}

impl ProjectionKey {
    fn new(execution: &Execution, delivery: &str, version: i64, projection_id: u64) -> Self {
        Self {
            projection_id,
            generation: execution.generation,
            group: execution.group_id.clone(),
            call: execution.call.call_id.clone(),
            attempt: execution.attempt,
            delivery: delivery.to_string(),
            version,
        }
    }
}

#[derive(Clone)]
struct Named {
    grants: Arc<Mutex<HashMap<ProjectionKey, callbacks::Pending>>>,
    host: Host,
    name: String,
}

#[async_trait]
impl Matcher for Named {
    async fn match_input(&self, round: RoundInput) -> PortResult<Match> {
        self.host.match_round(Some(&self.name), round).await
    }
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
enum Preparation {
    Call(Call),
    Local(Report),
}

#[derive(Deserialize)]
struct Projected {
    report: Report,
    effects: Vec<(String, String)>,
}

#[async_trait]
impl Tools for Named {
    async fn refresh(&self, tenant: &str, source: &str) -> PortResult<HashMap<String, Policy>> {
        self.host
            .call(
                "catalog",
                json!({"name":self.name,"tenant":tenant,"source":source}),
                None,
            )
            .await
    }

    fn stage_tools(&self) -> Option<Arc<dyn StageTools>> {
        Some(Arc::new(self.clone()))
    }

    fn execute(&self, execution: Execution, bound: BoundCall) -> Handle {
        self.host.task(
            "execute",
            json!({"name":self.name,"execution":execution}),
            Events::Tool(bound),
        )
    }

    async fn accepted(&self, group: &str, call: &str, attempt: u32, version: i64) {
        self.host.notify("toolCompletion","accepted", json!({"name":self.name,"group":group,"call":call,"attempt":attempt,"version":version}),
            || format!("executor={} groupId={group} callId={call} attempt={attempt} version={version}",self.name)).await;
    }
}

#[async_trait]
impl StageTools for Named {
    async fn before_tool_call(&self, ctx: HookContext<ToolStart>) -> PortResult<PreparedCall> {
        let value = self
            .host
            .call(
                "beforeTool",
                json!({"name":self.name,"execution":ctx.payload.execution,
            "metadata":ctx.metadata}),
                Some(ctx.live),
            )
            .await?;
        Ok(match value {
            Preparation::Call(call) => PreparedCall::Execute(call),
            Preparation::Local(report) => PreparedCall::Local(report),
        })
    }

    async fn on_tool_exception(&self, ctx: HookContext<ToolFaultInfo>) {
        let ToolFaultInfo {
            execution,
            evidence,
            reason,
        } = ctx.payload;
        self.host
            .notify(
                if reason == "TRANSPORT" {
                    "toolTransport"
                } else {
                    "toolFault"
                },
                "toolException",
                json!({"name":self.name,"execution":execution,"evidence":evidence,
                "reason":reason,"metadata":ctx.metadata}),
                || {
                    format!(
                        "agentId={} sessionId={} generation={} groupId={} callId={} attempt={}",
                        execution.scope.agent_id,
                        execution.scope.session_id,
                        execution.generation,
                        execution.group_id,
                        execution.call.call_id,
                        execution.attempt
                    )
                },
            )
            .await;
    }

    async fn after_tool_call(
        &self,
        ctx: HookContext<ToolEnd>,
    ) -> PortResult<(Report, ToolEffects)> {
        let ToolEnd {
            execution,
            fact,
            projection_id,
        } = ctx.payload;
        let mut grant = self.host.begin(
            "afterTool",
            json!({"name":self.name,"execution":execution,
            "fact":fact,"projectionId":projection_id,"metadata":ctx.metadata}),
            Some(ctx.live),
            Events::None,
        );
        let value: Projected = grant.result().await?;
        // 使用有序键值对跨越 JSON 边界，不依赖对象键迭代顺序。
        let mut actions = ToolEffects::new();
        for (key, body) in value.effects {
            if key.trim().is_empty() || actions.insert(key, body).is_some() {
                return Err(PortError::invalid("invalid projection action"));
            }
        }
        let mut grants = lock(&self.grants);
        grants.retain(|_, pending| pending.active());
        if !actions.is_empty() && grant.active() {
            let key =
                ProjectionKey::new(&execution, &fact.delivery_id, fact.version, projection_id);
            grants.insert(key, grant);
        }
        Ok((value.report, actions))
    }

    fn confirm(&self, ctx: HookContext<ToolConfirm>) -> PortResult<()> {
        let ToolConfirm {
            execution,
            delivery,
            version,
            projection_id,
            effects,
        } = ctx.payload;
        let key = ProjectionKey::new(&execution, &delivery, version, projection_id);
        let grant = lock(&self.grants)
            .remove(&key)
            .ok_or_else(|| PortError::invalid("expired projection"))?;
        if !ctx.live.active() || !grant.active() {
            return Err(PortError::invalid("revoked projection"));
        }
        let actions: Vec<_> = effects.into_iter().collect();
        self.host.now("confirm",json!({"name":self.name,"execution":execution,"delivery":delivery,
            "version":version,"effects":actions,"projectionId":projection_id,"metadata":ctx.metadata,
            "grant":grant.id()}))
    }

    fn revoke(&self, revocation: ToolRevocation) {
        let key = ProjectionKey::new(
            &revocation.execution,
            &revocation.delivery,
            revocation.version,
            revocation.projection_id,
        );
        lock(&self.grants).remove(&key);
        if self
            .host
            .now::<()>("revoke", json!({"name":self.name,"revocation":revocation}))
            .is_err()
        {
            log::warn!("工具投影撤销通知失败");
        }
    }

    fn release_group(&self, id: &str) {
        lock(&self.grants).retain(|key, _| key.group != id);
        if self
            .host
            .now::<()>("releaseGroup", json!({"name":self.name,"group":id}))
            .is_err()
        {
            log::warn!("工具组释放通知失败");
        }
    }
}

#[async_trait]
impl Output for Host {
    async fn send(&self, view: &View, seq: u64, text: String) -> PortResult<Receipt> {
        self.call("send", json!({"view":view,"seq":seq,"text":text}), None)
            .await
    }

    async fn seal(&self, view: &View, cursor: u64, completion: &str) -> PortResult<Receipt> {
        self.call(
            "seal",
            json!({"view":view,"cursor":cursor,"completion":completion}),
            None,
        )
        .await
    }

    async fn end(&self, view: &View, reason: &str) -> PortResult<Receipt> {
        self.call("end", json!({"view":view,"reason":reason}), None)
            .await
    }
}

#[async_trait]
impl Replies for Host {
    async fn reply(&self, reply: Reply) -> PortResult<Receipt> {
        self.call("reply", json!({"reply":reply}), None).await
    }
}
