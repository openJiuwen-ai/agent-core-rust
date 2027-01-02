//! 智能体持有独立的容量池和会话注册表。回调只保留所属代的邮箱，不能按会话名重新路由。
use super::{
    super::session_api::*,
    async_react_loop::AsyncReactLoop,
    boundary,
    capacity_pool::CapacityPool,
    context_engine::ContextEngine,
    effect::Effect,
    effect_executor::{diagnostic, observe, EffectExecutor, Prepared},
    hook_dispatch::{BoundPorts, HookDispatch},
    loop_event::{Envelope, LoopEvent},
    scheduler::Clock,
    session_mailbox::{Observer, SessionMailbox},
    session_state::SessionState,
    values::*,
};
use futures::FutureExt;
use serde::{
    de::{Error as _, MapAccess, SeqAccess, Visitor},
    Deserialize, Deserializer,
};
use serde_json::Value;
use std::{
    collections::{HashMap, HashSet},
    panic::AssertUnwindSafe,
    sync::{Arc, Mutex, MutexGuard, Weak},
    time::Duration,
};
use tokio::sync::{mpsc, oneshot, watch};
use tokio_util::sync::CancellationToken;

// Value 默认保留最后一个同名字段，配置必须拒绝这种不确定性，包括嵌套的工具时限。
pub(super) struct Unique(pub(super) Value);
impl<'de> Deserialize<'de> for Unique {
    fn deserialize<D: Deserializer<'de>>(d: D) -> Result<Self, D::Error> {
        struct Read;
        impl<'de> Visitor<'de> for Read {
            type Value = Unique;
            fn expecting(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
                f.write_str("JSON value")
            }
            fn visit_map<A: MapAccess<'de>>(self, mut map: A) -> Result<Unique, A::Error> {
                let mut fields = serde_json::Map::new();
                while let Some((name, Unique(value))) = map.next_entry::<String, Unique>()? {
                    if fields.insert(name, value).is_some() {
                        return Err(A::Error::custom("duplicate configuration key"));
                    }
                }
                Ok(Unique(Value::Object(fields)))
            }
            fn visit_seq<A: SeqAccess<'de>>(self, mut seq: A) -> Result<Unique, A::Error> {
                let mut items = vec![];
                while let Some(Unique(value)) = seq.next_element()? {
                    items.push(value);
                }
                Ok(Unique(Value::Array(items)))
            }
            fn visit_str<E>(self, v: &str) -> Result<Unique, E> {
                Ok(Unique(v.into()))
            }
            fn visit_i64<E>(self, v: i64) -> Result<Unique, E> {
                Ok(Unique(v.into()))
            }
            fn visit_u64<E>(self, v: u64) -> Result<Unique, E> {
                Ok(Unique(v.into()))
            }
            fn visit_f64<E>(self, v: f64) -> Result<Unique, E> {
                Ok(Unique(v.into()))
            }
            fn visit_bool<E>(self, v: bool) -> Result<Unique, E> {
                Ok(Unique(v.into()))
            }
            fn visit_unit<E>(self) -> Result<Unique, E> {
                Ok(Unique(Value::Null))
            }
        }
        d.deserialize_any(Read)
    }
}

struct Published {
    config: Arc<Config>,
    model_limit: usize,
    tool_limit: usize,
}

fn validate(d: Definition, ports: &Bindings, version: u64) -> PortResult<Published> {
    if d.agent_id.trim().is_empty()
        || !matches!(d.role.as_str(), "SA" | "DA")
        || d.role == "DA" && ports.replies.is_none()
    {
        return Err(PortError::invalid(
            "invalid agent role or missing DA replies",
        ));
    }
    let mut names = HashSet::new();
    for name in d.pre.iter().chain(&d.race) {
        if name.trim().is_empty() || !ports.matchers.contains_key(name) || !names.insert(name) {
            return Err(PortError::invalid(format!("invalid matcher {name}")));
        }
    }
    let Unique(json) =
        serde_json::from_str(&d.config_json).map_err(|_| PortError::invalid("configuration"))?;
    let fields = json
        .as_object()
        .ok_or_else(|| PortError::invalid("configuration"))?;
    for (k, v) in fields {
        let valid = match k.as_str() {
            "stepBudget"
            | "maxIterations"
            | "maxConcurrentToolCalls"
            | "maxConcurrentModelCalls" => {
                v.as_i64().is_some_and(|n| n > 0 && n <= i32::MAX as i64)
            }
            "modelRetries" | "writeRetries" => {
                v.as_i64().is_some_and(|n| n >= 0 && n <= i32::MAX as i64)
            }
            "roundMs"
            | "toolMs"
            | "prepareMs"
            | "capacityMs"
            | "modelMs"
            | "afterMs"
            | "matcherMs"
            | "idleMs"
            | "historyLoadTimeoutMs"
            | "drainMs"
            | "ackMs" => v.as_i64().is_some_and(|n| n > 0),
            "uaWaitMs"
            | "taWaitMs"
            | "raceMs"
            | "retryMs"
            | "mergeWaitMs"
            | "mergeWindowExtendMs"
            | "toolBackoffMs" => v.as_i64().is_some_and(|n| n >= 0),
            "b2WaitTimeoutMs" => v.as_i64().is_some(),
            "concurrentPolicy"
            | "mergeJudgmentEnabled"
            | "mergeBindLatestInput"
            | "timeoutSettleEnabled" => v.is_boolean(),
            "interruptPrefix" => v.is_string(),
            "streamingSayPolicy" => matches!(v.as_str(), Some("INTERRUPT" | "WAIT_COMPLETE")),
            "requiredMatchers" | "stopOnError" | "passOnMatcherTimeout" => {
                v.as_array().is_some_and(|a| {
                    a.iter()
                        .all(|x| x.as_str().is_some_and(|s| !s.trim().is_empty()))
                })
            }
            "toolTimeouts" => v.as_object().is_some_and(|a| {
                a.iter()
                    .all(|(name, n)| !name.trim().is_empty() && n.as_i64().is_some_and(|ms| ms > 0))
            }),
            _ => true,
        };
        if !valid {
            return Err(PortError::invalid(format!("invalid {k}")));
        }
    }
    let num = |key: &str, default: u64| json[key].as_u64().unwrap_or(default);
    let list = |key: &str| {
        json[key]
            .as_array()
            .into_iter()
            .flatten()
            .filter_map(Value::as_str)
            .map(str::to_owned)
            .collect::<Vec<_>>()
    };
    let mut required = list("requiredMatchers");
    let mut seen = HashSet::new();
    required.retain(|name| seen.insert(name.clone()));
    if !required.iter().all(|id| d.pre.contains(id)) {
        return Err(PortError::invalid("mandatory matcher must be PRE"));
    }
    let stop_on_error: HashSet<_> = list("stopOnError").into_iter().collect();
    let mut pass_on_matcher_timeout = HashSet::new();
    for id in list("passOnMatcherTimeout") {
        if !required.contains(&id)
            || stop_on_error.contains(&id)
            || !pass_on_matcher_timeout.insert(id)
        {
            return Err(PortError::invalid("invalid passOnMatcherTimeout"));
        }
    }
    let model_ms = num("modelMs", 120000);
    let ua = num("uaWaitMs", 3000);
    let generation = Generation {
        pre: d
            .pre
            .into_iter()
            .filter(|name| !required.contains(name))
            .collect(),
        required,
        race: d.race,
        interrupt: json["streamingSayPolicy"] == "INTERRUPT",
        ua_ms: if ua == 0 { model_ms } else { ua },
        ta_ms: num("taWaitMs", 1000),
        matcher_ms: num("matcherMs", 30000),
        race_ms: num("raceMs", 3000),
        retries: num("modelRetries", 1) as u32,
        retry_ms: num("retryMs", 100),
        stop_on_error,
        pass_on_matcher_timeout,
    };
    let lifecycle = Lifecycle {
        idle_ms: num("idleMs", 300000),
        history_load_timeout_ms: num("historyLoadTimeoutMs", 2000),
        drain_ms: num("drainMs", 30000),
        ack_ms: num("ackMs", 10000),
        retries: num("writeRetries", 2) as u32,
    };
    let tool_timeouts = fields
        .get("toolTimeouts")
        .and_then(Value::as_object)
        .into_iter()
        .flatten()
        .map(|(k, v)| (k.clone(), v.as_u64().unwrap()))
        .collect();
    let config = Arc::new(Config {
        da: d.role == "DA",
        version,
        step_budget: num("stepBudget", 32) as usize,
        max_iterations: num("maxIterations", 4) as u32,
        round_ms: num("roundMs", 300000),
        tool_ms: num("toolMs", 120000),
        tool_timeouts,
        prepare_ms: num("prepareMs", 30000),
        capacity_ms: num("capacityMs", 30000),
        model_ms,
        after_ms: num("afterMs", 10000),
        concurrent_policy: json["concurrentPolicy"] == true,
        b2_ms: json["b2WaitTimeoutMs"]
            .as_u64()
            .filter(|v| *v > 0)
            .unwrap_or(4000),
        merge: json["mergeJudgmentEnabled"] == true,
        merge_bind_latest_input: json["mergeBindLatestInput"] == true,
        window_ms: num("mergeWaitMs", 4000),
        extend_ms: num("mergeWindowExtendMs", 2000),
        timeout_settle: json["timeoutSettleEnabled"].as_bool().unwrap_or(true),
        tool_backoff_ms: num("toolBackoffMs", 100),
        interrupt_prefix: json["interruptPrefix"].as_str().unwrap_or_default().into(),
        generation,
        lifecycle,
    });
    Ok(Published {
        config,
        model_limit: num("maxConcurrentModelCalls", 5) as usize,
        tool_limit: num("maxConcurrentToolCalls", 20) as usize,
    })
}

struct Registry {
    config: Arc<Config>,
    generation: u64,
    stopping: bool,
    sessions: HashMap<Scope, Arc<Slot>>,
    catalogs: HashMap<String, Arc<Catalog>>,
}

struct AgentRuntime {
    id: String,
    instance: String,
    boundary: ReceiptBoundary,
    ports: Arc<BoundPorts>,
    registry: Mutex<Registry>,
    observer: Option<Observer>,
    clock: Clock,
    models: CapacityPool,
    tools: CapacityPool,
    stopped: watch::Sender<Option<Receipt>>,
}
impl AgentRuntime {
    fn lock(&self) -> MutexGuard<'_, Registry> {
        self.registry.lock().unwrap_or_else(|e| e.into_inner())
    }
}
impl Drop for AgentRuntime {
    fn drop(&mut self) {
        for slot in self.lock().sessions.values() {
            slot.close("dropped", false);
        }
    }
}

/// 共享定义和容量池的智能体句柄。克隆句柄不会启动新实例。
#[derive(Clone)]
pub struct Agent(Arc<AgentRuntime>);
impl Agent {
    pub(super) fn start(
        definition: Definition,
        ports: Bindings,
        boundary: ReceiptBoundary,
        observer: Option<Observer>,
    ) -> PortResult<Self> {
        let id = definition.agent_id.clone();
        let published = validate(definition, &ports, 1)?;
        let ports = BoundPorts::bind(ports)?;
        let registry = Registry {
            config: published.config,
            generation: 0,
            stopping: false,
            sessions: HashMap::new(),
            catalogs: HashMap::new(),
        };
        let clock = if observer.is_some() {
            Clock::for_diagnostics()
        } else {
            Clock::new()
        };
        Ok(Self(Arc::new(AgentRuntime {
            id,
            instance: uuid::Uuid::new_v4().to_string(),
            boundary,
            ports: Arc::new(ports),
            observer,
            registry: Mutex::new(registry),
            clock,
            models: CapacityPool::new(published.model_limit),
            tools: CapacityPool::new(published.tool_limit),
            stopped: watch::channel(None).0,
        })))
    }
    /// 原子发布定义。存量会话继续使用原配置，容量上限立即对所有代生效。
    pub fn reload_definition(&self, next: Definition) -> Receipt {
        let mut state = self.0.lock();
        let version = state.config.version;
        if state.stopping || next.agent_id != self.0.id || state.config.da != (next.role == "DA") {
            return Receipt::new(next.agent_id, "REJECTED", "scope", version);
        }
        let published = match validate(next, &self.0.ports.raw, version + 1) {
            Ok(v) => v,
            Err(e) => return Receipt::new(&self.0.id, "FAILED", e.to_string(), version),
        };
        state.config = published.config;
        self.0.models.resize(published.model_limit);
        self.0.tools.resize(published.tool_limit);
        Receipt::applied(&self.0.id, version + 1)
    }
    /// 刷新租户下指定来源的目录。冲突或失败时保留旧目录和版本。
    pub async fn refresh_capabilities(&self, tenant: &str, source: &str) -> Receipt {
        if tenant.trim().is_empty() || source.trim().is_empty() {
            return Receipt::new(source, "REJECTED", "catalog identity", 0);
        }
        let Some(executor) = self.0.ports.raw.executors.get(source) else {
            return Receipt::new(source, "REJECTED", "no catalog", 0);
        };
        if self.0.lock().stopping {
            return Receipt::new(source, "FAILED", "stopped", 0);
        }
        let entries = match AssertUnwindSafe(executor.refresh(tenant, source))
            .catch_unwind()
            .await
        {
            Ok(Ok(entries)) => entries,
            Ok(Err(e)) => return Receipt::new(source, "FAILED", e.to_string(), 0),
            Err(_) => return Receipt::new(source, "FAILED", "refresh failed", 0),
        };
        let mut state = self.0.lock();
        if state.stopping {
            return Receipt::new(source, "FAILED", "stopped", 0);
        }
        let mut catalog = state
            .catalogs
            .get(tenant)
            .map(|v| (**v).clone())
            .unwrap_or_default();
        catalog.by_name.retain(|_, p| p.executor != source);
        for (name, policy) in entries {
            if name.trim().is_empty() || catalog.by_name.contains_key(&name) {
                return Receipt::new(source, "FAILED", format!("ambiguous {name}"), 0);
            }
            catalog.by_name.insert(
                name,
                Strategy {
                    executor: source.into(),
                    policy,
                },
            );
        }
        catalog.revision += 1;
        let next = Arc::new(catalog);
        state.catalogs.insert(tenant.into(), next.clone());
        for slot in state
            .sessions
            .values()
            .filter(|s| s.identity.scope.tenant_id == tenant)
        {
            slot.mailbox.post(LoopEvent::Refreshed(next.clone()));
        }
        Receipt::applied(source, next.revision)
    }
    /// 打开或加入同一作用域的会话。只有首个打开者提供初始环境。
    ///
    /// # Errors
    /// 作用域不合法、历史载入超时、最低版本未满足或智能体关闭时返回错误。
    pub async fn open_session(&self, scope: Scope, context: Attributes) -> PortResult<Session> {
        let session = self.begin_session(scope, context)?;
        session.ready().await?;
        Ok(session)
    }

    /// 控制器按入口顺序将输入放入邮箱。载入历史成功后才消费，失败时统一结束请求。
    pub(crate) fn begin_session(&self, scope: Scope, context: Attributes) -> PortResult<Session> {
        if [
            &scope.tenant_id,
            &scope.agent_id,
            &scope.device_id,
            &scope.session_id,
        ]
        .iter()
        .any(|s| s.trim().is_empty())
        {
            return Err(PortError::invalid("blank scope"));
        }
        let slot = {
            let mut state = self.0.lock();
            if state.stopping || scope.agent_id != self.0.id {
                return Err(PortError::invalid("scope unavailable"));
            }
            if let Some(slot) = state.sessions.get(&scope) {
                slot.clone()
            } else {
                state.generation += 1;
                let identity = Arc::new(Identity {
                    scope: scope.clone(),
                    generation: state.generation,
                    instance: self.0.instance.clone(),
                });
                let catalog = state
                    .catalogs
                    .get(&scope.tenant_id)
                    .cloned()
                    .unwrap_or_default();
                let (mailbox, rx) = SessionMailbox::new(self.0.clock);
                let slot = Arc::new(Slot {
                    await_follow_ups: !state.config.da
                        && self.0.boundary == ReceiptBoundary::AfterFollowUps,
                    identity,
                    config: state.config.clone(),
                    mailbox,
                    registry: Arc::downgrade(&self.0),
                    opened: watch::channel(None).0,
                    released: watch::channel(None).0,
                    closing: CancellationToken::new(),
                    requests: Mutex::default(),
                });
                state.sessions.insert(scope, slot.clone());
                let worker = slot.clone();
                let ports = self.0.ports.clone();
                let clock = self.0.clock;
                let models = self.0.models.clone();
                let tools = self.0.tools.clone();
                tokio::spawn(async move {
                    let run = worker.run(
                        context,
                        catalog,
                        rx,
                        ports,
                        clock,
                        models.clone(),
                        tools.clone(),
                    );
                    let result = AssertUnwindSafe(run).catch_unwind().await;
                    models.release(worker.identity.generation);
                    tools.release(worker.identity.generation);
                    worker.finish(
                        result.unwrap_or_else(|_| Err(PortError::invalid("session failed"))),
                    );
                });
                slot
            }
        };
        Ok(Session {
            slot,
            _owner: self.clone(),
        })
    }

    /// 同时覆盖仍在载入的会话，避免为已自动回收的会话保留第二份句柄。
    pub(crate) async fn release_scope(&self, scope: &Scope) {
        let slot = self.0.lock().sessions.get(scope).cloned();
        if let Some(slot) = slot {
            slot.close("host released", false);
            slot.released().await;
        }
    }

    /// CANCEL 立即关闭，DRAIN 等待在途事项至 drainMs。重复停止共享同一回执。
    pub async fn stop(&self, mode: &str) -> Receipt {
        if !matches!(mode, "CANCEL" | "DRAIN") {
            return Receipt::new(&self.0.instance, "REJECTED", "mode", 0);
        }
        let slots = {
            let mut state = self.0.lock();
            if state.stopping {
                None
            } else {
                state.stopping = true;
                Some(state.sessions.values().cloned().collect::<Vec<_>>())
            }
        };
        if let Some(slots) = slots {
            for slot in &slots {
                slot.close(mode, mode == "DRAIN");
            }
            let instance = self.0.instance.clone();
            let mode = mode.to_owned();
            let stopped = self.0.stopped.clone();
            tokio::spawn(async move {
                for slot in slots {
                    slot.released().await;
                }
                stopped.send_replace(Some(Receipt::new(instance, "APPLIED", mode, 0)));
            });
        }
        RequestReceipt::observe(&self.0.instance, self.0.stopped.subscribe()).await
    }
}

struct Pending {
    // 仅在 U 已提交且需要等待后续工作时记录版本。关停不能把它改成未接收的输入。
    committed_version: Option<u64>,
    input: Input,
    admitted: watch::Sender<Option<Receipt>>,
    completed: watch::Sender<Option<Receipt>>,
    prepared: Option<Prepared>,
    preparing: CancellationToken,
}
impl Pending {
    fn new(input: Input) -> Self {
        Self {
            committed_version: None,
            input,
            admitted: watch::channel(None).0,
            completed: watch::channel(None).0,
            prepared: None,
            preparing: CancellationToken::new(),
        }
    }
    fn receipt(&self) -> RequestReceipt {
        RequestReceipt {
            input_id: self.input.input_id.clone(),
            admitted: self.admitted.subscribe(),
            completed: self.completed.subscribe(),
        }
    }
    fn begin(&mut self, identity: Arc<Identity>, config: &Config, hooks: Arc<HookDispatch>) {
        let (tx, rx) = watch::channel(None);
        self.prepared = Some(rx);
        let original = self.input.clone();
        let budget = Duration::from_millis(original.remaining_ms().min(config.prepare_ms));
        let preparing = self.preparing.clone();
        let guard = preparing.clone().drop_guard();
        tokio::spawn(async move {
            let live = Live(Arc::new(move || !preparing.is_cancelled()));
            let prepare =
                hooks.before_invoke(&identity.scope, identity.generation, original.clone(), live);
            let effective = match tokio::time::timeout(
                budget,
                AssertUnwindSafe(prepare).catch_unwind(),
            )
            .await
            {
                Ok(Ok(Ok(edited))) if edited.preserves_controls(&original) => edited,
                Ok(Ok(Ok(_))) => {
                    diagnostic(
                        &identity.scope,
                        identity.generation,
                        "beforeInvoke",
                        &format!("inputId={}", original.input_id),
                        "invalidControls",
                    );
                    original
                }
                _ => original,
            };
            drop(guard);
            tx.send_replace(Some(effective));
        });
    }
    fn complete(
        &mut self,
        receipt: Receipt,
        identity: &Arc<Identity>,
        hooks: Option<Arc<HookDispatch>>,
        await_follow_ups: bool,
    ) {
        if self.completed.borrow().is_some() || self.committed_version.is_some() {
            return;
        }
        if self.admitted.borrow().is_none() {
            self.admitted.send_replace(Some(receipt.clone()));
        }
        if receipt.status == "ADMITTED" {
            return;
        }
        self.preparing.cancel();
        // 业务提交仍触发原有 Rail。需要完整结果时，仅推迟同一个 completed 回执。
        if await_follow_ups && receipt.status == "COMMITTED" {
            self.committed_version = Some(receipt.version);
        } else {
            self.completed.send_replace(Some(receipt.clone()));
        }
        if let (Some(mut prepared), Some(hooks)) = (self.prepared.take(), hooks) {
            let identity = identity.clone();
            tokio::spawn(async move {
                let input = prepared
                    .wait_for(Option::is_some)
                    .await
                    .ok()
                    .and_then(|v| v.clone());
                if let Some(input) = input {
                    let id = input.input_id.clone();
                    observe(
                        &identity.scope,
                        identity.generation,
                        "afterInvoke",
                        || format!("inputId={id}"),
                        hooks.after_invoke(&identity.scope, identity.generation, input, receipt),
                    )
                    .await;
                }
            });
        }
    }
}
#[derive(Default)]
struct Requests {
    inputs: HashMap<String, Pending>,
    // 已结束的请求只保留可重放的回执，不再持有正文、属性和准备任务。
    receipts: HashMap<String, RequestReceipt>,
    cancel_id: u64,
    cancels: HashMap<u64, oneshot::Sender<Receipt>>,
}
struct Slot {
    await_follow_ups: bool,
    identity: Arc<Identity>,
    config: Arc<Config>,
    mailbox: SessionMailbox,
    registry: Weak<AgentRuntime>,
    opened: watch::Sender<Option<PortResult<()>>>,
    released: watch::Sender<Option<Receipt>>,
    closing: CancellationToken,
    requests: Mutex<Requests>,
}
impl Slot {
    fn requests(&self) -> MutexGuard<'_, Requests> {
        self.requests.lock().unwrap_or_else(|e| e.into_inner())
    }
    fn close(&self, reason: &str, drain: bool) {
        let _lock = self.requests();
        if self.closing.is_cancelled() {
            return;
        }
        self.closing.cancel();
        self.mailbox.post(if drain {
            LoopEvent::Drain
        } else {
            LoopEvent::Release(reason.into())
        });
    }
    async fn released(&self) -> Receipt {
        RequestReceipt::observe(&self.identity.scope.session_id, self.released.subscribe()).await
    }

    async fn run(
        &self,
        initial: Attributes,
        catalog: Arc<Catalog>,
        rx: mpsc::UnboundedReceiver<Envelope>,
        ports: Arc<BoundPorts>,
        clock: Clock,
        models: CapacityPool,
        tools: CapacityPool,
    ) -> PortResult<String> {
        if self.closing.is_cancelled() {
            return Ok("closed during load".into());
        }
        let minimum = initial
            .get("minRevision")
            .map_or(Ok(0), |s| s.parse::<u64>())
            .map_err(|_| PortError::invalid("minRevision"))?;
        let port = (ports.raw.context_factory)(&self.identity.scope, self.identity.generation);
        let loaded = tokio::select! {
            biased;
            _ = self.closing.cancelled() => None,
            result = tokio::time::timeout(Duration::from_millis(self.config.lifecycle.history_load_timeout_ms), port.load(minimum)) => Some(result),
        };
        let result = match loaded {
            None => Ok("closed during load".into()),
            Some(Err(_)) => Err(PortError::invalid("history load timeout")),
            Some(Ok(Err(error))) => Err(error),
            Some(Ok(Ok(snapshot)))
                if minimum > 0 && (snapshot.degraded || snapshot.revision < minimum) =>
            {
                Err(PortError::invalid("history not recoverable"))
            }
            Some(Ok(Ok(snapshot)))
                if snapshot.history.iter().any(|m| !boundary::valid_message(m)) =>
            {
                Err(PortError::invalid("invalid history"))
            }
            Some(Ok(Ok(mut snapshot))) => {
                snapshot.environment.extend(initial.clone());
                let context =
                    Arc::new(ContextEngine::new(port.clone(), snapshot.revision, initial));
                let state = SessionState::new(
                    snapshot,
                    self.config.clone(),
                    self.identity.clone(),
                    catalog,
                );
                let observer = self
                    .registry
                    .upgrade()
                    .and_then(|agent| agent.observer.clone());
                let engine = AsyncReactLoop::new(
                    state,
                    context.clone(),
                    observer.is_some(),
                    self.await_follow_ups,
                );
                let mut executor = EffectExecutor::new(
                    ports.clone(),
                    self.mailbox.clone(),
                    context,
                    clock,
                    self.config.clone(),
                    models,
                    tools,
                );
                if self.config.da {
                    self.mailbox.post(LoopEvent::Advance);
                }
                if !self.closing.is_cancelled() {
                    self.opened.send_replace(Some(Ok(())));
                }
                let mut reason = String::new();
                self.mailbox
                    .run(rx, engine, observer, |intent| match intent {
                        Effect::Closed(value) => reason = value,
                        Effect::Invoke(id) => {
                            if let Some(input) = self.requests().inputs.get_mut(&id) {
                                input.begin(
                                    self.identity.clone(),
                                    &self.config,
                                    ports.hooks.clone(),
                                );
                            }
                        }
                        Effect::Response(r) => {
                            let mut requests = self.requests();
                            let id = r.id.clone();
                            if let Some(input) = requests.inputs.get_mut(&id) {
                                input.complete(
                                    r,
                                    &self.identity,
                                    Some(ports.hooks.clone()),
                                    self.await_follow_ups,
                                );
                                if input.completed.borrow().is_some() {
                                    requests.inputs.remove(&id);
                                }
                            }
                        }
                        Effect::Settled(r) => {
                            if let Some(mut input) = self.requests().inputs.remove(&r.id) {
                                if input.committed_version.take().is_some() {
                                    input.completed.send_replace(Some(r));
                                }
                            }
                        }
                        Effect::Cancelled(req, r) => {
                            if let Some(tx) = self.requests().cancels.remove(&req) {
                                let _ = tx.send(r);
                            }
                        }
                        other => {
                            let prepared = match &other {
                                Effect::Prepare(view, _) if view.source == "U" => self
                                    .requests()
                                    .inputs
                                    .get(&view.origin_id)
                                    .and_then(|p| p.prepared.clone()),
                                _ => None,
                            };
                            executor.execute(other, prepared);
                        }
                    })
                    .await;
                executor.close(self.identity.generation);
                Ok(reason)
            }
        };
        let identity = self.identity.clone();
        tokio::spawn(async move {
            observe(
                &identity.scope,
                identity.generation,
                "contextClose",
                String::new,
                port.close(),
            )
            .await;
        });
        result
    }
    fn finish(&self, result: PortResult<String>) {
        self.closing.cancel();
        let requests = std::mem::take(&mut *self.requests());
        let owner = self.registry.upgrade();
        let (status, reason) = match &result {
            Ok(reason) => ("APPLIED", reason.clone()),
            Err(e) => ("FAILED", e.to_string()),
        };
        let generation = self.identity.generation;
        for (id, mut p) in requests.inputs {
            if let Some(version) = p.committed_version {
                p.completed.send_replace(Some(Receipt::new(
                    id,
                    "FAILED",
                    format!("Session closed before completion: {reason}"),
                    version,
                )));
                continue;
            }
            let r = Receipt::new(
                id,
                if result.is_ok() {
                    "CANCELLED"
                } else {
                    "FAILED"
                },
                &reason,
                generation,
            );
            p.complete(
                r,
                &self.identity,
                owner.as_ref().map(|a| a.ports.hooks.clone()),
                false,
            );
        }
        for (_, tx) in requests.cancels {
            let _ = tx.send(Receipt::new(
                &self.identity.scope.session_id,
                "FAILED",
                &reason,
                generation,
            ));
        }
        if let Some(owner) = owner {
            let mut state = owner.lock();
            if state
                .sessions
                .get(&self.identity.scope)
                .is_some_and(|s| s.identity.generation == generation)
            {
                state.sessions.remove(&self.identity.scope);
            }
        }
        if self.opened.borrow().is_none() {
            self.opened.send_replace(Some(Err(result
                .err()
                .unwrap_or_else(|| PortError::invalid(&reason)))));
        }
        self.released.send_replace(Some(Receipt::new(
            &self.identity.scope.session_id,
            status,
            reason,
            generation,
        )));
    }
}

/// 绑定单个作用域和代的会话句柄。释放后的句柄无法访问重新打开的会话。
#[derive(Clone)]
pub struct Session {
    slot: Arc<Slot>,
    _owner: Agent,
}
impl Session {
    /// 等待已登记的会话完成加载，不会在宿主释放后重新创建同名会话。
    pub(crate) async fn ready(&self) -> PortResult<()> {
        let mut ready = self.slot.opened.subscribe();
        let result = ready
            .wait_for(Option::is_some)
            .await
            .map_err(|_| PortError::invalid("open aborted"))?
            .clone()
            .unwrap();
        result
    }

    /// 只读判定使用与业务轮相同的模型端口和上下文窗口。排队与生成共享输入预算。
    /// 丢弃 future 会撤销本次判定，不影响当前正在执行的业务轮。
    ///
    /// # Errors
    /// DA 会话、非法输入、会话关闭、预算耗尽或模型执行失败时返回端口错误。
    pub async fn evaluate(&self, mut input: Input) -> PortResult<Answer> {
        if self.slot.config.da
            || input.reply_to.is_some()
            || input.input_id.trim().is_empty()
            || input.remaining.is_zero()
        {
            return Err(PortError::invalid(
                "expected SA input with remaining budget",
            ));
        }
        input.attributes = self._owner.0.ports.hooks.metadata(&input.attributes);
        let clock = self._owner.0.clock;
        let deadline = after(clock.now(), input.remaining_ms());
        let evaluation = async {
            self.ready().await?;
            let (tx, rx) = oneshot::channel();
            self.slot
                .mailbox
                .post(LoopEvent::Evaluate(input, deadline, tx));
            rx.await
                .map_err(|_| PortError::invalid("evaluation closed"))?
        };
        tokio::select! {
            biased;
            _ = self.slot.closing.cancelled() => Err(PortError::invalid("session closed")),
            _ = clock.until(Some(deadline)) => Err(PortError::invalid("evaluation timeout")),
            answer = evaluation => answer,
        }
    }

    pub(crate) fn belongs_to(&self, agent: &Agent, scope: &Scope) -> bool {
        Arc::ptr_eq(&self._owner.0, &agent.0)
            && self.slot.identity.scope == *scope
            && !self.slot.closing.is_cancelled()
    }

    #[cfg(test)]
    pub(crate) async fn history(&self) -> Arc<[Message]> {
        let (tx, rx) = oneshot::channel();
        self.slot.mailbox.post(LoopEvent::History(tx));
        rx.await.unwrap()
    }

    // Drop 无法 await。直接投递相同的取消事件，不分配等待取消确认的任务。
    pub(crate) fn cancel_input(&self, id: &str, reason: &str) {
        self.slot.mailbox.post(LoopEvent::Cancel(
            None,
            Target::Input(id.to_owned()),
            reason.to_owned(),
        ));
    }

    #[cfg(feature = "a2a_remote")]
    pub(crate) fn same_binding(&self, other: &Self) -> bool {
        Arc::ptr_eq(&self.slot, &other.slot)
    }

    /// 返回此句柄固定的代号。重开同一作用域将得到新代号。
    pub fn generation(&self) -> u64 {
        self.slot.identity.generation
    }

    /// 入队并立即返回两个可观察的回执。空标识、无剩余预算或角色与回复目标不符将收到拒绝。
    pub fn submit(&self, input: Input) -> RequestReceipt {
        let id = input.input_id.clone();
        let mut requests = self.slot.requests();
        if id.trim().is_empty()
            || input.remaining.is_zero()
            || input.reply_to.as_ref().is_some_and(|t| t.trim().is_empty())
            || self.slot.closing.is_cancelled()
            || self.slot.config.da != input.reply_to.is_some()
        {
            let r = Receipt::new(
                &id,
                "REJECTED",
                "unavailable or invalid target",
                self.generation(),
            );
            let (_, rx) = watch::channel(Some(r));
            return RequestReceipt {
                input_id: id,
                admitted: rx.clone(),
                completed: rx,
            };
        }
        if let Some(receipt) = requests.receipts.get(&id) {
            return receipt.clone();
        }
        let mut pending = Pending::new(input.clone());
        let receipt = pending.receipt();
        if !self.slot.mailbox.post(LoopEvent::Input(input)) {
            pending.complete(
                Receipt::new(&id, "REJECTED", "closed", self.generation()),
                &self.slot.identity,
                None,
                false,
            );
        }
        requests.receipts.insert(id.clone(), receipt.clone());
        if pending.completed.borrow().is_none() {
            requests.inputs.insert(id, pending);
        }
        receipt
    }
    /// 取消指定输入、调用或委派。已完成和未知目标返回 REJECTED。
    pub async fn cancel(&self, target: Target, reason: impl Into<String>) -> Receipt {
        let id = target.id().to_owned();
        let rejected = || Receipt::new(&id, "REJECTED", "closed or invalid", self.generation());
        let rx = {
            let mut requests = self.slot.requests();
            if self.slot.closing.is_cancelled() || id.trim().is_empty() {
                return rejected();
            }
            requests.cancel_id += 1;
            let key = requests.cancel_id;
            let (tx, rx) = oneshot::channel();
            if !self
                .slot
                .mailbox
                .post(LoopEvent::Cancel(Some(key), target, reason.into()))
            {
                return rejected();
            }
            requests.cancels.insert(key, tx);
            rx
        };
        rx.await.unwrap_or_else(|_| rejected())
    }
    /// 释放本代并等待资源解绑。重复调用返回第一次释放的回执。
    pub async fn release(&self, reason: &str) -> Receipt {
        self.slot.close(reason, false);
        self.released().await
    }
    /// 仅等待终态，包括委派会话的空闲回收。
    pub async fn released(&self) -> Receipt {
        self.slot.released().await
    }
}

#[cfg(test)]
mod window_tests {
    use super::*;
    use async_trait::async_trait;

    struct Ports {
        requests: mpsc::UnboundedSender<(RoundInput, FrameSink)>,
        tools: mpsc::UnboundedSender<(String, BoundCall)>,
    }

    impl Model for Ports {
        fn generate(&self, input: RoundInput, sink: FrameSink) -> Handle {
            self.requests.send((input, sink)).unwrap();
            Handle::spawn(|stop| async move { stop.cancelled().await })
        }
    }

    #[async_trait]
    impl Output for Ports {
        async fn send(&self, view: &View, _: u64, _: String) -> PortResult<Receipt> {
            Ok(Receipt::applied(&view.origin_id, view.revision))
        }
    }

    #[async_trait]
    impl Tools for Ports {
        async fn refresh(&self, _: &str, _: &str) -> PortResult<HashMap<String, Policy>> {
            let policy = Policy {
                window_eligible: true,
                progress_allowed: true,
                ..Default::default()
            };
            Ok(HashMap::from([("local".into(), policy)]))
        }

        fn execute(&self, exec: Execution, bound: BoundCall) -> Handle {
            self.tools.send((exec.call.call_id, bound)).unwrap();
            Handle::spawn(|stop| async move { stop.cancelled().await })
        }
    }

    fn definition(extend_ms: u64) -> Definition {
        Definition {
            agent_id: "agent".into(),
            role: "SA".into(),
            config_json: serde_json::json!({
                "mergeJudgmentEnabled": true, "mergeWaitMs": 4000,
                "mergeWindowExtendMs": extend_ms, "roundMs": 7000
            })
            .to_string(),
            pre: vec![],
            race: vec![],
        }
    }

    struct Scenario {
        agent: Agent,
        session: Session,
        requests: mpsc::UnboundedReceiver<(RoundInput, FrameSink)>,
        tools: mpsc::UnboundedReceiver<(String, BoundCall)>,
        receipts: Vec<RequestReceipt>,
    }

    impl Scenario {
        async fn new() -> Self {
            let (tx, requests) = mpsc::unbounded_channel();
            let (tools_tx, tools) = mpsc::unbounded_channel();
            let ports = Arc::new(Ports {
                requests: tx,
                tools: tools_tx,
            });
            let mut bindings = Bindings::new(ports.clone(), ports.clone());
            bindings.executors.insert("local".into(), ports);
            let agent = Agent::start(
                definition(2000),
                bindings,
                ReceiptBoundary::AfterFollowUps,
                None,
            )
            .unwrap();
            assert_eq!(
                agent.refresh_capabilities("tenant", "local").await.status,
                "APPLIED"
            );
            let scope = Scope {
                tenant_id: "tenant".into(),
                agent_id: "agent".into(),
                device_id: "device".into(),
                session_id: "session".into(),
            };
            let session = agent.open_session(scope, Attributes::new()).await.unwrap();
            Self {
                agent,
                session,
                requests,
                tools,
                receipts: vec![],
            }
        }

        fn reconfigure(&self, extend_ms: u64) {
            assert_eq!(
                self.agent.reload_definition(definition(extend_ms)).version,
                2
            );
            // 正式重载只影响新会话。与 Java WindowTest 一样，单独向原邮箱注入新版本。
            let config = self.agent.0.lock().config.clone();
            assert!(self
                .session
                .slot
                .mailbox
                .post(LoopEvent::Reconfigured(config)));
        }

        async fn user(&mut self, id: &str, version: u64) -> FrameSink {
            let receipt = self.session.submit(Input {
                input_id: id.into(),
                text: id.into(),
                reply_to: None,
                remaining: Duration::from_secs(60),
                attributes: Attributes::from([(Input::REJOIN_TOOL.into(), "local".into())]),
            });
            self.receipts.push(receipt);
            let (request, sink) = self.next_request().await;
            assert_eq!(request.view.origin_id, id);
            assert_eq!(request.view.definition_version, version);
            sink
        }

        async fn next_request(&mut self) -> (RoundInput, FrameSink) {
            tokio::time::timeout(Duration::from_secs(10), self.requests.recv())
                .await
                .unwrap()
                .unwrap()
        }

        async fn complete_tool(&mut self, id: &str) {
            let (call, bound) = self.tools.recv().await.unwrap();
            assert_eq!(call, id);
            let report = Report {
                evidence: SendEvidence::Sent,
                ..Report::new(ReportKind::Completed, "done", id)
            };
            assert_eq!(bound.report(report).status, "ACCEPTED");
        }

        async fn results(&mut self, ids: &[&str], version: u64) -> FrameSink {
            let (request, sink) = self.next_request().await;
            assert_eq!(request.view.source, "T");
            assert_eq!(request.view.definition_version, version);
            assert_eq!(
                request
                    .input
                    .iter()
                    .map(|m| m.call_id.as_deref().unwrap())
                    .collect::<Vec<_>>(),
                ids
            );
            sink
        }

        async fn unspoken_batch() -> Self {
            let mut s = Self::new().await;
            plan(s.user("u1", 1).await, "first");
            s.complete_tool("first").await;
            s.results(&["first"], 1).await;
            s
        }

        async fn assert_history(self, expected: &str) {
            for receipt in &self.receipts {
                assert_eq!(receipt.completed().await.status, "COMMITTED");
            }
            let rows = self.session.history().await;
            let roles: String = rows.iter().map(|m| m.role.as_str()).collect();
            assert_eq!(roles, expected);
            assert!(self.tools.is_empty());
            self.agent.stop("CANCEL").await;
        }
    }

    fn plan(sink: FrameSink, id: &str) {
        let call = Call {
            call_id: id.into(),
            name: "local".into(),
            arguments_json: "{}".into(),
        };
        finish(
            sink,
            Answer {
                calls: vec![call],
                ..Default::default()
            },
        );
    }

    fn finish(sink: FrameSink, answer: Answer) {
        let frame = Frame {
            seq: 1,
            final_answer: Some(answer),
            ..Default::default()
        };
        assert_eq!(sink.accept(frame).status, "ACCEPTED");
    }

    #[tokio::test(start_paused = true)]
    async fn new_window_keeps_restored_batch_from_prior_version_separate() {
        let mut s = Scenario::unspoken_batch().await;
        s.reconfigure(2000);
        plan(s.user("u2", 2).await, "second");
        s.complete_tool("second").await;
        finish(s.results(&["first"], 1).await, Answer::default());
        finish(s.results(&["second"], 2).await, Answer::default());
        s.assert_history("UAUATATA").await;
    }

    #[tokio::test(start_paused = true)]
    async fn rejoin_uses_window_and_extension_pinned_at_input() {
        let mut s = Scenario::unspoken_batch().await;
        let second = s.user("u2", 1).await;
        // 原始 7 秒预算覆盖 4 + 2 秒，但无法覆盖新版的 4 + 5 秒。
        s.reconfigure(5000);
        plan(second, "second");
        s.complete_tool("second").await;
        finish(s.results(&["first", "second"], 1).await, Answer::default());
        s.assert_history("UAUATTA").await;
    }

    #[tokio::test(start_paused = true)]
    async fn overlapping_versions_extend_and_close_independently() {
        let mut s = Scenario::new().await;
        let start = tokio::time::Instant::now();
        plan(s.user("u1", 1).await, "first");
        let (first, _held_first) = s.tools.recv().await.unwrap();
        assert_eq!(first, "first");
        s.reconfigure(5000);
        plan(s.user("u2", 2).await, "second");
        let (second, _held_second) = s.tools.recv().await.unwrap();
        assert_eq!(second, "second");

        // 两组均未返回，虚拟时钟分别推进到各自的占位结算时间。
        let first = s.results(&["first"], 1).await;
        assert_eq!(start.elapsed().as_secs(), 6);
        finish(first, Answer::default());
        s.results(&["second"], 2).await;
        assert_eq!(start.elapsed().as_secs(), 9);
        s.agent.stop("CANCEL").await;
    }
}
