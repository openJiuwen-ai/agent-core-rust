//! 让宿主提供模型、工具、存储与输出。会话代际、轮次和执行权由 Rust SessionEngine 管理。

use super::callbacks::Events;
use super::*;
use async_trait::async_trait;
use serde::Deserialize;
use std::time::Duration;

pub(super) fn start(host: Host, args: Value) -> BridgeResult<Arc<DuplexReActAgent>> {
    let definition = field(&args, "definition")?;
    let mut ports = Bindings::new(Arc::new(host.clone()), Arc::new(host.clone()));
    ports.hooks = Arc::new(host.clone());
    if field(&args, "replies")? {
        ports.replies = Some(Arc::new(host.clone()));
    }
    for name in field::<Vec<String>>(&args, "matchers")? {
        ports.matchers.insert(
            name.clone(),
            Arc::new(Named {
                host: host.clone(),
                grants: Mutex::default(),
                name,
            }),
        );
    }
    for name in field::<Vec<String>>(&args, "executors")? {
        ports.executors.insert(
            name.clone(),
            Arc::new(Named {
                host: host.clone(),
                grants: Mutex::default(),
                name,
            }),
        );
    }
    let storage = host.clone();
    ports.context_factory = Arc::new(move |scope, generation| {
        Arc::new(Storage {
            host: storage.clone(),
            scope: scope.clone(),
            generation,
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
}

#[async_trait]
impl Context for Storage {
    async fn load(&self, minimum: u64) -> PortResult<Snapshot> {
        self.host
            .call(
                "load",
                json!({"scope":self.scope,"generation":self.generation,"minimum":minimum}),
                None,
            )
            .await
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

#[async_trait]
impl Hooks for Host {
    async fn before_invoke(
        &self,
        scope: &Scope,
        generation: u64,
        input: Input,
    ) -> PortResult<Input> {
        self.call(
            "beforeInvoke",
            json!({"scope":scope,"generation":generation,"input":input}),
            None,
        )
        .await
    }

    async fn after_invoke(&self, scope: &Scope, generation: u64, input: Input, receipt: Receipt) {
        self.notify(
            "afterInvoke",
            "afterInvoke",
            json!({"scope":scope,"generation":generation,"input":input,"receipt":receipt}),
            || {
                format!(
                    "agentId={} sessionId={} generation={generation} inputId={}",
                    scope.agent_id, scope.session_id, input.input_id
                )
            },
        )
        .await;
    }

    async fn on_model_exception(&self, round: RoundInput, attempt: u32, reason: String) {
        self.notify(
            "modelFault",
            "modelException",
            json!({"round":round,"attempt":attempt,"reason":reason}),
            || {
                format!(
                    "agentId={} sessionId={} generation={} epoch={} attempt={attempt}",
                    round.view.scope.agent_id,
                    round.view.scope.session_id,
                    round.view.generation,
                    round.view.epoch
                )
            },
        )
        .await;
    }

    async fn before_round(&self, view: View, budget: Duration, live: Live) -> PortResult<View> {
        self.call(
            "beforeRound",
            json!({"view":view,"budget":budget}),
            Some(live),
        )
        .await
    }

    async fn before_model_call(&self, round: RoundInput, live: Live) -> PortResult<RoundInput> {
        self.call("beforeModel", json!({"round":round}), Some(live))
            .await
    }

    async fn after_model_call(
        &self,
        round: RoundInput,
        answer: Answer,
        prefix: String,
        live: Live,
    ) -> PortResult<Answer> {
        self.call(
            "afterModel",
            json!({"round":round,"answer":answer,"prefix":prefix}),
            Some(live),
        )
        .await
    }

    async fn after_round(
        &self,
        round: RoundInput,
        answer: Answer,
        completion: Completion,
        live: Live,
    ) -> PortResult<Answer> {
        self.call(
            "afterRound",
            json!({"round":round,"answer":answer,"completion":completion}),
            Some(live),
        )
        .await
    }

    async fn failure(&self, view: View, input: Vec<Message>, reason: String) -> PortResult<Answer> {
        self.call(
            "failure",
            json!({"view":view,"input":input,"reason":reason}),
            None,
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
    generation: u64,
    group: String,
    call: String,
    attempt: u32,
    delivery: String,
    version: i64,
}

impl ProjectionKey {
    fn new(execution: &Execution, delivery: &str, version: i64) -> Self {
        Self {
            generation: execution.generation,
            group: execution.group_id.clone(),
            call: execution.call.call_id.clone(),
            attempt: execution.attempt,
            delivery: delivery.to_string(),
            version,
        }
    }
}

struct Named {
    grants: Mutex<HashMap<ProjectionKey, callbacks::Pending>>,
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
    effects: ToolEffects,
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

    async fn before_tool_call(
        &self,
        execution: &Execution,
        live: Live,
    ) -> PortResult<PreparedCall> {
        let value = self
            .host
            .call(
                "beforeTool",
                json!({"name":self.name,"execution":execution}),
                Some(live),
            )
            .await?;
        Ok(match value {
            Preparation::Call(call) => PreparedCall::Execute(call),
            Preparation::Local(report) => PreparedCall::Local(report),
        })
    }

    fn execute(&self, execution: Execution, bound: BoundCall) -> Handle {
        self.host.task(
            "execute",
            json!({"name":self.name,"execution":execution}),
            Events::Tool(bound),
        )
    }

    async fn on_tool_exception(&self, execution: &Execution, evidence: SendEvidence, reason: &str) {
        self.host
            .notify(
                if reason == "TRANSPORT" {
                    "toolTransport"
                } else {
                    "toolFault"
                },
                "toolException",
                json!({"name":self.name,"execution":execution,"evidence":evidence,"reason":reason}),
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
        execution: &Execution,
        fact: Report,
        live: Live,
    ) -> PortResult<(Report, ToolEffects)> {
        let mut grant = self.host.begin(
            "afterTool",
            json!({"name":self.name,"execution":execution,"fact":fact}),
            Some(live),
            Events::None,
        );
        let value: Projected = grant.result().await?;
        // SDK 的副作用接收者会在 confirm 时再次检查原 BooleanSupplier。
        // 只保留带副作用的授权，取消或过期后仍由同一个 Rust Live 判定。
        let mut grants = lock(&self.grants);
        grants.retain(|_, pending| pending.active());
        if !value.effects.is_empty() && grant.active() {
            grants.insert(
                ProjectionKey::new(execution, &fact.delivery_id, fact.version),
                grant,
            );
        }
        Ok((value.report, value.effects))
    }

    fn confirm(
        &self,
        execution: &Execution,
        delivery: &str,
        version: i64,
        effects: ToolEffects,
    ) -> PortResult<()> {
        let key = ProjectionKey::new(execution, delivery, version);
        let _grant = lock(&self.grants).remove(&key);
        self.host.now("confirm", json!({"name":self.name,"execution":execution,"delivery":delivery,"version":version,"effects":effects}))
    }

    async fn accepted(&self, group: &str, call: &str, attempt: u32, version: i64) {
        self.host.notify("toolCompletion","accepted", json!({"name":self.name,"group":group,"call":call,"attempt":attempt,"version":version}),
            || format!("executor={} groupId={group} callId={call} attempt={attempt} version={version}",self.name)).await;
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
