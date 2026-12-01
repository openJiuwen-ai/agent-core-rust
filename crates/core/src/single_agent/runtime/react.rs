//! Durable facade around the native ReAct model path and durable tool executor.
use super::{
    budget::RequestBudget,
    executor::DurableToolExecutor,
    lease::{LeaseConfig, LeaseGuard, SystemLeaseClock},
    store::SessionStore,
    *,
};
use crate::{single_agent::react_agent::ReActAgent, tools::tool_info::ToolInfo};
use std::{sync::Mutex, time::Duration};

/// C10 (W6 第 2 单 v2-R1-01 方案 A)：循环层退避公式升级 —— base×2^retry＋jitter，
/// 封顶 4s → 60s（裁定带 30–60s 的上沿：10 次预算累计 ≈ 4 分钟，恰好架住
/// W5-3 §3.1 观测的 ~3-4 分钟限流窗口；Retry-After 精确通道在 HTTP 层，
/// 见 openai_client 重试环）。
fn model_retry_backoff(retry: u32) -> Duration {
    let backoff = 250_u64.saturating_mul(1_u64 << retry.min(8)).min(60_000);
    Duration::from_millis(backoff + jitter_ms())
}

/// A `select!` branch for the caller-owned run deadline. `None` never fires.
/// Each select needs its own future, hence a constructor instead of one value.
fn run_deadline(deadline: Option<tokio::time::Instant>) -> impl std::future::Future<Output = ()> {
    async move {
        match deadline {
            Some(deadline) => tokio::time::sleep_until(deadline).await,
            None => std::future::pending::<()>().await,
        }
    }
}

/// Additive jitter without a rand dependency: std seeds every `RandomState`
/// with per-instance randomness, so a fresh hasher's empty-state finish is
/// effectively random per call.
fn jitter_ms() -> u64 {
    use std::collections::hash_map::RandomState;
    use std::hash::{BuildHasher, Hasher};
    RandomState::new().build_hasher().finish() % 1000
}

/// Creates a fresh agent and its run-local callbacks on each start/resume.
/// Configure providers here; credentials never belong in ExecutionSnapshot.
pub trait ReactAgentFactory: Send + Sync {
    fn create(&self, context: &ToolExecutionContext) -> Result<ReActAgent>;
    /// Refresh only model configuration at a durable safe boundary; keep callbacks and task state.
    fn refresh_model(
        &self,
        _context: &ToolExecutionContext,
        _agent: &mut ReActAgent,
    ) -> Result<()> {
        Ok(())
    }
}
impl<F> ReactAgentFactory for F
where
    F: Fn(&ToolExecutionContext) -> Result<ReActAgent> + Send + Sync,
{
    fn create(&self, context: &ToolExecutionContext) -> Result<ReActAgent> {
        self(context)
    }
}
/// W6 第 3 单 v2-R2-03 A2 / W7 配套标定约束：单次模型调用耐心墙（W3-a 360s，
/// 对齐 py `ModelClientConfig.timeout` 缺省 360.0）。
pub const RETRY_ATTEMPT_WALL_SECS: u64 = 360;
/// 循环层退避封顶（C10 `model_retry_backoff` 上限 60s）。
pub const RETRY_BACKOFF_CAP_SECS: u64 = 60;

#[derive(Clone)]
pub struct ReactRuntimeConfig {
    pub streaming: bool,
    pub context_processing: bool,
    pub max_iterations: u32,
    /// 重试分账（W7 v1-R1-03 / v2-R3-07）——循环层三本账：
    /// ① `max_model_retries` = catch-all（传输/瞬时类，原共享计数器）；
    /// ② `max_feedback_retries` = 内容类反馈（截断/空响应/未完成里程碑）；
    /// ③ `max_repair_retries` = 坏 tool-call 修复。
    /// py 同构：rail 双独立计数器（`model_anomaly_detection_rail.py:168-169`）、
    /// 长度续跑独立预算（`agent_support.py:62` `_MAX_LENGTH_CONTINUATIONS`）。
    pub max_model_retries: u32,
    pub max_feedback_retries: u32,
    pub max_repair_retries: u32,
    pub lease_ttl: Duration,
    pub budget: RequestBudget,
    /// W3b ③ (v1-R3-01 b / N01 b): when `true`, the coding-context-state
    /// message is appended at the tail of the message list and reused in place
    /// while its content is unchanged. `false` (default) keeps the pre-switch
    /// head-inserted behavior byte-identical.
    pub state_message_tail: bool,
    /// Pluggable compression chain (B0/B1a). Default `enabled = false`, i.e.
    /// the pre-existing context pipeline is byte-identical.
    pub compression_chain: CompressionChainConfig,
    /// A0005 R3：工具结果进入消息时，单个字符串字段的字符上限。
    ///
    /// 与 R1 的区别：截断发生在 **JSON 结构内部**（只缩短字符串字段），
    /// 消息仍是合法 JSON；且只在结果产生时做一次，历史前缀不被改写，
    /// 因此不破坏 KV 缓存。默认 8192，0 关闭。
    pub max_tool_field_chars: usize,
}
impl ReactRuntimeConfig {
    /// Choose a real BPE tokenizer matching the agent's configured model name.
    ///
    /// Gated by `tokenizer-tiktoken`（§4.4）——它是 `BpeTokenCounter` 的**唯一**构造
    /// 入口，故随该刀一起出图；`default()` 给的 `EstimateTokenCounter` 是不需要它的默认路径。
    #[cfg(feature = "tokenizer-tiktoken")]
    pub fn for_model(model: &str, context_tokens: u32, output_tokens: u32) -> Result<Self> {
        if output_tokens == 0 || output_tokens >= context_tokens {
            return Err(RuntimeError::new(
                ErrorKind::InvalidInput,
                "invalid model token limits",
            ));
        }
        let mut config = Self::default();
        config.budget.context_tokens = context_tokens;
        config.budget.output_tokens = output_tokens;
        config.budget.counter = Arc::new(super::budget::BpeTokenCounter::for_model(model)?);
        Ok(config)
    }

    /// 标定上界：Σ(三本账预算次数) × (单次耐心墙 360s + 退避封顶 60s)。
    /// 保守计法——反馈/修复路径实际不退避，仍按封顶计入。
    pub fn retry_worst_case_wall_secs(&self) -> u64 {
        let attempts = u64::from(self.max_model_retries)
            + u64::from(self.max_feedback_retries)
            + u64::from(self.max_repair_retries);
        attempts.saturating_mul(RETRY_ATTEMPT_WALL_SECS + RETRY_BACKOFF_CAP_SECS)
    }

    /// 标定约束（W6 v2-R2-03 A2）：各账本最坏墙 ≤ run 级死线余量。
    /// 返回 `Some(说明)` 表示超限；调用方据以告警或拒绝配置。
    ///
    /// `run_deadline_margin` 由执行器按真实 run 死线传入（A0004 C-04）。
    /// 本 crate 不再内置 bench 反解的缺省常量：预算配置不以探针的执行参数
    /// 为约束。
    pub fn retry_calibration_violation(&self, run_deadline_margin: Duration) -> Option<String> {
        let worst = self.retry_worst_case_wall_secs();
        let margin = run_deadline_margin.as_secs();
        (worst > margin).then(|| {
            format!(
                "retry budgets' worst-case wall {worst}s exceeds run deadline margin {margin}s \
                 (constraint: Σbudgets × ({RETRY_ATTEMPT_WALL_SECS}s patience + \
                 {RETRY_BACKOFF_CAP_SECS}s backoff cap) ≤ margin)"
            )
        })
    }
}
impl Default for ReactRuntimeConfig {
    fn default() -> Self {
        Self {
            streaming: false,
            context_processing: true,
            max_iterations: 30,
            max_model_retries: 2,
            max_feedback_retries: 2,
            max_repair_retries: 2,
            state_message_tail: false,
            compression_chain: CompressionChainConfig::default(),
            max_tool_field_chars: 8192,
            lease_ttl: Duration::from_secs(30),
            budget: RequestBudget {
                context_tokens: 128000,
                output_tokens: 4096,
                counter: Arc::new(super::budget::EstimateTokenCounter),
            },
        }
    }
}
struct DurableTextSink {
    store: Arc<dyn SessionStore>,
    identity: RunIdentity,
    writes: Arc<Mutex<()>>,
    emitted: Mutex<(usize, usize)>,
    events: Option<Arc<dyn EventSink>>,
}
impl DurableTextSink {
    fn observe_http(&self, payload: Value) -> Result<()> {
        let _lock = self.writes.lock().unwrap();
        let mut s = self.store.load_run(&self.identity)?.ok_or_else(|| RuntimeError::new(ErrorKind::NotFound, "HTTP observation run absent"))?;
        let expected = s.revision;
        s.revision += 1;
        let event = RuntimeEvent { sequence:s.revision, identity:s.identity.clone(),kind:"provider_http_attempt".into(),call_id:None,
            payload:serde_json::json!({"timestamp":chrono::Utc::now().timestamp_millis(),"model_attempt":s.compression.get("model_attempt"),"observation":payload}) };
        s.outbox.push(event.clone());
        self.store.commit(&s, expected)?;
        if let Some(sink) = &self.events { sink.emit(&event); }
        Ok(())
    }
    fn deliver(&self, text: &str, reset: bool) -> Result<()> {
        if text.is_empty() && !reset {
            return Ok(());
        }
        let _lock = self.writes.lock().unwrap();
        let mut emitted = self.emitted.lock().unwrap();
        if emitted.0 + text.len() > 1024 * 1024 || emitted.1 >= 4096 {
            return Err(RuntimeError::new(
                ErrorKind::InvalidInput,
                "stream text exceeds delivery budget",
            ));
        }
        let mut s = self
            .store
            .load_run(&self.identity)?
            .ok_or_else(|| RuntimeError::new(ErrorKind::NotFound, "stream run absent"))?;
        if !s.react.as_ref().is_some_and(|p| p.model_in_flight) || s.state != RunState::Running {
            return Err(RuntimeError::new(
                ErrorKind::Conflict,
                "stream run is not advancing",
            ));
        }
        let expected = s.revision;
        s.revision += 1;
        let event = RuntimeEvent {
            sequence: s.revision,
            identity: s.identity.clone(),
            kind: if reset {
                "model_text_reset"
            } else {
                "model_delta"
            }
            .into(),
            call_id: None,
            payload: serde_json::json!({"text":text}),
        };
        s.outbox.push(event.clone());
        self.store.commit(&s, expected)?;
        emitted.0 += text.len();
        emitted.1 += 1;
        if let Some(sink) = &self.events {
            sink.emit(&event);
        }
        Ok(())
    }
}
impl ModelTextSink for DurableTextSink {
    fn text(&self, text: &str) -> Result<()> {
        self.deliver(text, false)
    }
    fn reset(&self) -> Result<()> {
        self.deliver("", true)
    }
}
/// One bound run; separate handles can share a store, which fences the entire
/// model/tool operation. input queues at model boundaries and never restarts a run.
pub struct ReactRuntime {
    context: ToolExecutionContext,
    store: Arc<dyn SessionStore>,
    factory: Arc<dyn ReactAgentFactory>,
    gate: Arc<dyn ToolGate>,
    tools: Vec<Arc<dyn ContextualTool>>,
    schemas: Vec<ToolInfo>,
    config: ReactRuntimeConfig,
    operation: tokio::sync::Mutex<()>,
    active: Mutex<Option<Arc<LeaseGuard>>>,
    writes: Arc<Mutex<()>>,
    state_provider: Option<Arc<dyn ContextStateProvider>>,
}
impl ReactRuntime {
    pub fn new(
        context: ToolExecutionContext,
        store: Arc<dyn SessionStore>,
        factory: Arc<dyn ReactAgentFactory>,
        gate: Arc<dyn ToolGate>,
        tools: Vec<Arc<dyn ContextualTool>>,
        schemas: Vec<ToolInfo>,
        config: ReactRuntimeConfig,
    ) -> Result<Self> {
        DurableToolExecutor::new(store.clone(), gate.clone(), tools.clone())?;
        let names: BTreeSet<_> = tools.iter().map(|t| t.name().to_string()).collect();
        if [
            &context.identity.session_id,
            &context.identity.run_id,
            &context.identity.agent_id,
            &context.workspace.project_id,
        ]
        .iter()
        .any(|s| s.trim().is_empty())
            || config.max_iterations == 0
            || config.budget.output_tokens == 0
            || config.budget.output_tokens >= config.budget.context_tokens
            || schemas.iter().any(|s| !names.contains(&s.name))
            || schemas
                .iter()
                .map(|s| &s.name)
                .collect::<BTreeSet<_>>()
                .len()
                != schemas.len()
        {
            return Err(RuntimeError::new(
                ErrorKind::InvalidInput,
                "invalid runtime tools/limits",
            ));
        }
        Ok(Self {
            context,
            store,
            factory,
            gate,
            tools,
            schemas,
            config,
            operation: tokio::sync::Mutex::new(()),
            active: Mutex::new(None),
            writes: Arc::new(Mutex::new(())),
            state_provider: None,
        })
    }
    pub fn with_state_provider(mut self, provider: Arc<dyn ContextStateProvider>) -> Self {
        self.state_provider = Some(provider);
        self
    }
    fn check(&self, identity: &RunIdentity) -> Result<()> {
        if identity != &self.context.identity {
            return Err(RuntimeError::new(
                ErrorKind::InvalidInput,
                "runtime identity mismatch",
            ));
        }
        Ok(())
    }
    fn owned(&self) -> Result<ExecutionSnapshot> {
        let s = self
            .store
            .load(&self.context.identity.session_id)?
            .ok_or_else(|| RuntimeError::new(ErrorKind::NotFound, "run not found"))?
            .upgrade_schema()?;
        if s.identity != self.context.identity
            || s.workspace != self.context.workspace
            || s.allowed_tools != self.context.allowed_tools
            || s.react.is_none()
        {
            return Err(RuntimeError::new(
                ErrorKind::Conflict,
                "runtime ownership or snapshot type mismatch",
            ));
        }
        Ok(s)
    }
    fn claim(&self) -> Result<Arc<LeaseGuard>> {
        let config = LeaseConfig::new(
            uuid::Uuid::new_v4().to_string(),
            self.config.lease_ttl,
            Arc::new(SystemLeaseClock),
        )?;
        let token = self.store.acquire_lease(
            &self.context.identity.session_id,
            &config.worker_id,
            config.clock.now_ms()?,
            config.ttl_ms,
        )?;
        Ok(Arc::new(LeaseGuard {
            store: self.store.clone(),
            token,
            config,
            cancel: self.context.cancel.clone(),
        }))
    }
    fn save(&self, store: &dyn SessionStore, s: &mut ExecutionSnapshot, kind: &str) -> Result<()> {
        let _lock = self.writes.lock().unwrap();
        // Concurrent input may only append to the inbox, never advance execution.
        if let Some(latest) = store.load(&s.identity.session_id)? {
            if latest.identity == s.identity && latest.revision > s.revision {
                let saved = latest
                    .react
                    .as_ref()
                    .ok_or_else(|| RuntimeError::new(ErrorKind::Conflict, "snapshot changed"))?;
                let local = s.react.as_mut().unwrap();
                local.input_requests = saved.input_requests.clone();
                local.queued_inputs = saved.queued_inputs.clone();
                s.revision = latest.revision;
                s.outbox = latest.outbox;
            }
        }
        if s.state == RunState::Completed
            && s.react
                .as_ref()
                .is_some_and(|p| p.applied_inputs < p.queued_inputs.len())
        {
            s.state = RunState::Queued;
        }
        let now = chrono::Utc::now().timestamp_millis();
        for message in &mut s.messages {
            let metadata = message
                .metadata
                .get_or_insert_with(|| serde_json::json!({}));
            if metadata.is_object() && metadata.get("timestamp").is_none() {
                metadata["timestamp"] = now.into();
                metadata["run_id"] = s.identity.run_id.clone().into();
            }
        }
        let expected = s.revision;
        s.revision += 1;
        let event = RuntimeEvent {
            sequence: s.revision,
            identity: s.identity.clone(),
            kind: if kind == "completed" && s.state != RunState::Completed {
                "input_pending".into()
            } else {
                kind.into()
            },
            call_id: None,
            payload: if kind == "model_request_observed" || kind == "model_started" {
                serde_json::json!({"timestamp":now,"request_manifest":s.compression.get("request_manifest"),"context_usage":s.compression.get("context_usage"),"model_attempt":s.compression.get("model_attempt")})
            } else { serde_json::json!({"timestamp":now,"context_usage":s.compression.get("context_usage")}) },
        };
        s.outbox.push(event.clone());
        store.commit(s, expected)?;
        if let Some(sink) = &self.context.events {
            sink.emit(&event);
        }
        Ok(())
    }
    /// Compress a completed conversation without invoking tools or starting a run.
    /// Lease fencing and the operation lock also protect callers after a rebind.
    pub async fn compact_context(&self) -> Result<Value> {
        let _operation = self
            .operation
            .try_lock()
            .map_err(|_| RuntimeError::new(ErrorKind::Conflict, "run advancing"))?;
        let guard = self.claim()?;
        guard.drive(&self.context, async {
            let mut snapshot = self.owned()?;
            if snapshot.state != RunState::Completed || snapshot.pending.is_some()
                || snapshot.react.as_ref().is_some_and(|r| r.model_in_flight || r.applied_inputs < r.queued_inputs.len())
            {
                return Err(RuntimeError::new(ErrorKind::Conflict, "only completed conversations can be compressed"));
            }
            let mut agent = self.factory.create(&self.context)?;
            self.factory.refresh_model(&self.context, &mut agent)?;
            let tools: Vec<_> = self.schemas.iter()
                .filter(|t| self.context.allowed_tools.contains(&t.name)).cloned().collect();
            let before = self.config.budget.counter.count_messages(&snapshot.messages, agent.durable_model_name());
            let changed = agent.durable_compact_context(&mut snapshot, &tools, &self.config.budget).await?;
            let after = self.config.budget.counter.count_messages(&snapshot.messages, agent.durable_model_name());
            if changed {
                snapshot.compression["context_usage"] = serde_json::json!({
                    "used_tokens": after.saturating_add(self.config.budget.counter.count_tools(&tools, agent.durable_model_name())),
                    "context_window_tokens": self.config.budget.context_tokens,
                    "estimated": true
                });
                self.save(guard.as_ref(), &mut snapshot, "context_compressed")?;
            }
            Ok(serde_json::json!({"result":if changed {"compressed"} else {"noop"},
                "stats":{"raw_total_tokens":before,"total_tokens":after}}))
        }).await
    }

    fn executor(&self, store: Arc<dyn SessionStore>) -> Result<DurableToolExecutor> {
        DurableToolExecutor::new(store, self.gate.clone(), self.tools.clone())
            .map(|e| e.with_commit_lock(self.writes.clone()))
    }
    async fn drive(
        &self,
        store: Arc<dyn SessionStore>,
        mut s: ExecutionSnapshot,
    ) -> Result<ExecutionSnapshot> {
        let mut agent = self.factory.create(&self.context)?;
        agent.isolate_runtime_tools();
        let mut first_model = true;
        loop {
            if matches!(
                s.state,
                RunState::WaitingInput
                    | RunState::RecoveryRequired
                    | RunState::Failed
                    | RunState::Cancelled
                    | RunState::Completed
            ) {
                return Ok(s);
            }
            if s.in_flight.is_some() {
                s.state = RunState::RecoveryRequired;
                self.save(store.as_ref(), &mut s, "recovery_required")?;
                return Ok(s);
            }
            if s.react.as_ref().unwrap().batch_pending {
                s = self
                    .executor(store.clone())?
                    .continue_queued(&self.context)
                    .await?;
                if s.state != RunState::Queued || s.next_call < s.prepared_calls.len() {
                    return Ok(s);
                }
                if let Some(assistant) = s
                    .messages
                    .iter_mut()
                    .rev()
                    .find(|m| m.role == "assistant" && m.tool_calls.is_some())
                {
                    assistant.tool_calls = Some(s.prepared_calls.clone());
                }
                let mut direct_reply = None;
                for result in &s.completed {
                    let mut outcome = serde_json::to_value(&result.outcome).unwrap_or(Value::Null);
                    render_byte_arrays_as_text(&mut outcome);
                    let outcome =
                        cap_tool_outcome(&outcome, self.config.max_tool_field_chars);
                    let mut m = message(
                        "tool",
                        Value::String(serde_json::to_string(&outcome).unwrap()),
                    );
                    m.tool_call_id = Some(result.call_id.clone());
                    s.messages.push(m);
                    if direct_reply.is_none() {
                        direct_reply = result.outcome.final_reply();
                    }
                }
                s.react.as_mut().unwrap().batch_pending = false;
                s.prepared_calls.clear();
                s.completed.clear();
                s.next_call = 0;
                self.save(store.as_ref(), &mut s, "observations_saved")?;
                // 工具已经产出用户可见答复（例如 CUA 任务完成）：直接结束，
                // 不再为“复述结果”支付一轮模型调用。
                if let Some(reply) = direct_reply {
                    let mut m = message("assistant", Value::String(reply.clone()));
                    m.metadata = Some(serde_json::json!({"direct_reply": true}));
                    s.messages.push(m);
                    s.react.as_mut().unwrap().output = Some(Value::String(reply));
                    s.state = RunState::Completed;
                    self.save(store.as_ref(), &mut s, "completed")?;
                    if s.state == RunState::Queued {
                        continue;
                    }
                    let accepted_output = s
                        .react
                        .as_ref()
                        .unwrap()
                        .output
                        .clone()
                        .unwrap_or(Value::Null);
                    if let Err(error) = agent
                        .durable_invoke_completed(&mut s, &accepted_output)
                        .await
                    {
                        s.state = RunState::Failed;
                        s.react.as_mut().unwrap().output = Some(serde_json::json!({"error":error}));
                        self.save(store.as_ref(), &mut s, "completion_hook_failed")?;
                        return Ok(s);
                    }
                    self.save(store.as_ref(), &mut s, "completion_hook_completed")?;
                    return Ok(s);
                }
            }
            if self.context.cancel.is_cancelled()
                || self
                    .context
                    .deadline
                    .is_some_and(|d| d <= tokio::time::Instant::now())
            {
                s.state = RunState::Cancelled;
                self.save(store.as_ref(), &mut s, "cancelled")?;
                return Ok(s);
            }
            if s.react.as_ref().unwrap().iteration >= self.config.max_iterations {
                s.state = RunState::Failed;
                // W1-4a2 (v2-R3-03): the iteration-limit Failed path used to be
                // the only silent one — write the error payload like the other
                // Failed exits so snapshots can attribute the stop.
                s.react.as_mut().unwrap().output = Some(serde_json::json!({"error":{
                    "kind":"InvalidInput","message":format!("iteration limit {} reached", self.config.max_iterations),"retriable":false
                }}));
                self.save(store.as_ref(), &mut s, "iteration_limit")?;
                return Ok(s);
            }
            if let Some(provider) = &self.state_provider {
                if !provider.can_advance(&s.identity)? {
                    s.state = RunState::Queued;
                    self.save(store.as_ref(), &mut s, "paused")?;
                    return Ok(s);
                }
            }
            // Reload input only at a safe boundary; request IDs survive restart.
            let latest = self.owned()?;
            {
                let p = s.react.as_mut().unwrap();
                let q = latest.react.unwrap();
                p.input_requests = q.input_requests;
                p.queued_inputs = q.queued_inputs;
                for input in &p.queued_inputs[p.applied_inputs..] {
                    s.messages.push(message("user", input.clone()));
                }
                p.applied_inputs = p.queued_inputs.len();
            }
            if let Some(provider) = &self.state_provider {
                s.product_state =
                    serde_json::to_value(provider.snapshot(&s.identity)?).map_err(|_| {
                        RuntimeError::new(ErrorKind::InvalidInput, "state serialization failed")
                    })?;
            }
            // W3b ③ (v1-R3-01 b / N01 b, pluggable): with the switch off
            // (default) this is byte-identical to the pre-switch shape — strip
            // and rebuild the state message at position 0. With the switch on,
            // the state message lives at the tail of the message list (python
            // attachment parity) and an unchanged content reuses the persisted
            // message in place, so the conversation prefix stays stable for
            // prompt-cache reuse.
            let state_content = (!s.product_state.is_null()).then(|| {
                format!(
                    "Current task state and project rules: {}",
                    s.product_state
                )
            });
            let mut state_reused = false;
            s.messages.retain(|m| {
                let is_state = m
                    .metadata
                    .as_ref()
                    .is_some_and(|v| v.get("coding_context_state") == Some(&Value::Bool(true)));
                if !is_state {
                    return true;
                }
                if self.config.state_message_tail
                    && !state_reused
                    && matches!(&m.content, Value::String(text) if Some(text.as_str()) == state_content.as_deref())
                {
                    state_reused = true;
                    return true;
                }
                false
            });
            if let Some(content) = state_content {
                if !state_reused {
                    let mut m = message("system", Value::String(content));
                    m.metadata = Some(serde_json::json!({"coding_context_state":true}));
                    if self.config.state_message_tail {
                        s.messages.push(m);
                    } else {
                        s.messages.insert(0, m);
                    }
                }
            }
            self.factory.refresh_model(&self.context, &mut agent)?;
            let model_deadline = run_deadline(self.context.deadline);
            let schemas: Vec<_> = self
                .schemas
                .iter()
                .filter(|t| self.context.allowed_tools.contains(&t.name))
                .cloned()
                .collect();
            let schemas = if let Some(provider) = &self.state_provider {
                provider.tool_schemas(&s.identity, schemas)?
            } else {
                schemas
            };
            // A discovery provider may filter schemas, but may never expand run authority.
            let schemas: Vec<_> = schemas
                .into_iter()
                .filter(|t| self.context.allowed_tools.contains(&t.name))
                .collect();
            s.messages.retain(|m| !m.metadata.as_ref().is_some_and(|v| v["effective_tool_guidance"] == true));
            if !schemas.is_empty() {
                let tools: Vec<_> = schemas.iter().map(|tool| serde_json::json!({
                    "name":tool.name,
                    "required":tool.parameters.get("required").cloned().unwrap_or(serde_json::json!([])),
                    "properties":tool.parameters.get("properties").and_then(Value::as_object).map(|properties| properties.iter().map(|(name, schema)| (name.clone(), schema.get("type").cloned().unwrap_or(Value::Null))).collect::<serde_json::Map<String, Value>>())
                })).collect();
                let mut guidance = message("system", serde_json::json!(format!("Effective tool snapshot for this request (descriptive metadata; user and project rules still apply). Use these exact names and schema fields. Do not send one tool's payload to another tool. Unlisted tools require discovery if available; discovery does not grant permission. {}", serde_json::json!(tools))));
                guidance.metadata = Some(serde_json::json!({"effective_tool_guidance":true}));
                s.messages.push(guidance);
            }
            let prepared = if self.config.context_processing {
                tokio::select! {
                    biased;
                    _ = self.context.cancel.cancelled() => {
                        s.state = RunState::Cancelled;
                        self.save(store.as_ref(), &mut s, "cancelled")?;
                        return Ok(s);
                    },
                    // C-05: compression (offload/summary/chain) shares the same
                    // run deadline as the model step instead of running past it.
                    _ = run_deadline(self.context.deadline) => {
                        s.state = RunState::Cancelled;
                        self.save(store.as_ref(), &mut s, "cancelled")?;
                        return Ok(s);
                    },
                    result = agent.durable_prepare_context(&mut s, &schemas, &self.config.budget, &self.config.compression_chain, self.context.deadline) => match result {
                        Ok(prepared) => prepared,
                        Err(error) if error.kind == ErrorKind::Deadline => {
                            s.state = RunState::Cancelled;
                            self.save(store.as_ref(), &mut s, "cancelled")?;
                            return Ok(s);
                        }
                        Err(error) => {
                            s.state = if error.kind == ErrorKind::RecoveryRequired { RunState::RecoveryRequired } else { RunState::Failed };
                            s.react.as_mut().unwrap().output = Some(serde_json::json!({"error":error}));
                            self.save(store.as_ref(), &mut s, "context_processing_failed")?;
                            return Ok(s);
                        }
                    },
                }
            } else {
                false
            };
            if prepared {
                self.save(store.as_ref(), &mut s, "context_compressed")?;
            }
            s.compression["context_usage"] = serde_json::json!({
                "used_tokens": self.config.budget.counter.count_messages(&s.messages, agent.durable_model_name())
                    .saturating_add(self.config.budget.counter.count_tools(&schemas, agent.durable_model_name())),
                "context_window_tokens": self.config.budget.context_tokens,
                "estimated": true
            });
            if let Some(compression) = s.compression.as_object_mut() {
                compression.remove("request_manifest");
            }
            let attempt = s.compression["model_attempt"]["sequence"].as_u64().unwrap_or(0) + 1;
            s.compression["model_attempt"] = serde_json::json!({"sequence":attempt,"scope":"runtime_model_step","status":"attempted","remote_execution":"unknown"});
            s.state = RunState::Running;
            s.react.as_mut().unwrap().model_in_flight = true;
            self.save(store.as_ref(), &mut s, "model_started")?;
            if first_model {
                s.react.as_mut().unwrap().callback_state.clear();
                first_model = false;
            }
            let text_sink = DurableTextSink {
                store: store.clone(),
                identity: s.identity.clone(),
                writes: self.writes.clone(),
                emitted: Mutex::new((0, 0)),
                events: self.context.events.clone(),
            };
            let http_sink = DurableTextSink { store:store.clone(), identity:s.identity.clone(), writes:self.writes.clone(), emitted:Mutex::new((0,0)), events:self.context.events.clone() };
            let observer: crate::models::http_observation::Observer = Arc::new(move |payload| http_sink.observe_http(payload).map_err(|_| "persistence failed".to_string()));
            let response = tokio::select! {
                biased;
                _=self.context.cancel.cancelled()=>None,
                _=model_deadline=>None,
                r=crate::models::http_observation::scope(observer, Box::pin(agent.durable_model_step(&mut s,&schemas,self.config.streaming,&self.config.budget,Some(&text_sink))))=>Some(r),
            };
            s.react.as_mut().unwrap().model_in_flight = false;
            s.compression["model_attempt"]["status"] = serde_json::json!(match &response { None => "cancelled_or_deadline", Some(Err(_)) => "failed", Some(Ok(_)) => "completed" });
            self.save(store.as_ref(), &mut s, "model_request_observed")?;
            let mut response = match response {
                None => {
                    s.state = RunState::Cancelled;
                    self.save(store.as_ref(), &mut s, "cancelled")?;
                    return Ok(s);
                }
                // 分账账本①（catch-all）：传输/瞬时类可重试错误，独立预算。
                Some(Err(error))
                    if error.retriable
                        && s.react.as_ref().unwrap().model_retries
                            < self.config.max_model_retries =>
                {
                    s.react.as_mut().unwrap().model_retries += 1;
                    let retry = s.react.as_ref().unwrap().model_retries;
                    s.state = RunState::Queued;
                    self.save(store.as_ref(), &mut s, "model_retry_queued")?;
                    let delay = model_retry_backoff(retry);
                    tokio::select! { _=self.context.cancel.cancelled()=>(), _=tokio::time::sleep(delay)=>() }
                    continue;
                }
                Some(Err(error)) => {
                    s.state = RunState::Failed;
                    s.react.as_mut().unwrap().output = Some(serde_json::json!({"error":error}));
                    self.save(store.as_ref(), &mut s, "model_failed")?;
                    return Ok(s);
                }
                Some(Ok(response)) => response,
            };
            if let Some(calls) = response.tool_calls.as_mut() {
                for call in calls {
                    call.index = None;
                }
            }
            let calls = response.tool_calls.clone().unwrap_or_default();
            let truncated = response.finish_reason.as_deref() == Some("length");
            let empty = calls.is_empty() && response.content_str().trim().is_empty();
            let completion_feedback = if !truncated && !empty && calls.is_empty() {
                match &self.state_provider {
                    Some(provider) => provider.completion_feedback(&s.identity)?,
                    None => None,
                }
            } else {
                None
            };
            let unfinished = if truncated {
                Some("Model output was truncated at the output token limit. Return a short complete response. Split large file writes into smaller files or edits; do not repeat completed tools.".to_string())
            } else if empty {
                Some("Model returned no answer and no tool calls. Continue the task with a short complete tool call or a nonempty final answer. Split large file changes into smaller calls; do not repeat completed tools.".to_string())
            } else {
                completion_feedback
            };
            if let Some(feedback) = unfinished {
                // 分账账本②：内容类反馈（截断/空响应/未完成里程碑），
                // 独立预算——py「内容反馈不占异常预算」。
                if s.react.as_ref().unwrap().feedback_retries < self.config.max_feedback_retries {
                    s.react.as_mut().unwrap().feedback_retries += 1;
                    s.messages.push(message("system", Value::String(feedback)));
                    s.state = RunState::Queued;
                    self.save(store.as_ref(), &mut s, "model_retry_queued")?;
                    continue;
                }
                s.state = RunState::Failed;
                let reason = if truncated {
                    "model output token limit reached"
                } else if empty {
                    "model returned an empty response"
                } else {
                    "task milestones remain unfinished"
                };
                s.react.as_mut().unwrap().output = Some(serde_json::json!({"error":{
                    "kind":"Provider","message":format!("{reason} (continuation retries exhausted)"),"retriable":false
                }}));
                self.save(store.as_ref(), &mut s, "model_failed")?;
                return Ok(s);
            }
            let mut ids = BTreeSet::new();
            let invalid_calls = calls.iter().find_map(|call| {
                if call.id.as_deref().unwrap_or("").trim().is_empty() {
                    Some("missing tool call id")
                } else if call.name.trim().is_empty() {
                    Some("missing tool name")
                } else if DurableToolExecutor::validate_call(call).is_err() {
                    Some("arguments must be a complete JSON object")
                } else if !ids.insert(call.id.clone()) {
                    Some("duplicate tool call id")
                } else {
                    None
                }
            });
            if let Some(reason) = invalid_calls {
                // Nothing from an invalid batch has executed. Ask the model to
                // regenerate at this boundary, keeping prior tool results and
                // excluding malformed assistant/tool messages from the wire.
                // 分账账本③：坏 tool-call 修复，独立预算——py 一次性 repair 通道。
                if s.react.as_ref().unwrap().repair_retries < self.config.max_repair_retries {
                    s.react.as_mut().unwrap().repair_retries += 1;
                    s.messages.push(message("system", Value::String(format!(
                        "Your previous tool-call batch was rejected before execution: {reason}. Regenerate it with unique nonempty ids, tool names, and complete JSON object arguments. Keep each response short; split large file changes into smaller calls to avoid the output token limit. Previously completed tools must not be repeated."
                    ))));
                    s.state = RunState::Queued;
                    self.save(store.as_ref(), &mut s, "model_retry_queued")?;
                    continue;
                }
                s.state = RunState::Failed;
                s.react.as_mut().unwrap().output = Some(
                    serde_json::json!({"error":{"kind":"InvalidInput","message":format!("invalid model tool calls: {reason} (repair retries exhausted)"),"retriable":false}}),
                );
                self.save(store.as_ref(), &mut s, "model_failed")?;
                return Ok(s);
            }
            if calls.is_empty() {
                let feedback = match agent.durable_after_invoke(&mut s, &response.content).await {
                    Ok(feedback) => feedback,
                    Err(error) => {
                        s.state = if error.kind == ErrorKind::RecoveryRequired {
                            RunState::RecoveryRequired
                        } else {
                            RunState::Failed
                        };
                        s.react.as_mut().unwrap().output = Some(serde_json::json!({"error":error}));
                        self.save(store.as_ref(), &mut s, "completion_hook_failed")?;
                        return Ok(s);
                    }
                };
                if let Some(feedback) = feedback {
                    if s.react.as_ref().unwrap().feedback_retries >= self.config.max_feedback_retries {
                        s.state = RunState::Failed;
                        s.react.as_mut().unwrap().output = Some(serde_json::json!({"error":{
                            "kind":"InvalidInput","message":"completion hook feedback retries exhausted","retriable":false},
                            "last_feedback":feedback}));
                        self.save(store.as_ref(), &mut s, "completion_feedback_exhausted")?;
                        return Ok(s);
                    }
                    s.react.as_mut().unwrap().feedback_retries += 1;
                    s.messages.push(message(
                        "system",
                        format!("Completion hook requires further work: {}", feedback).into(),
                    ));
                    s.react.as_mut().unwrap().iteration += 1;
                    s.state = RunState::Queued;
                    self.save(store.as_ref(), &mut s, "completion_hook_blocked")?;
                    continue;
                }
            }
            if let Some(usage) = &response.usage_metadata {
                s.compression["context_usage"] = serde_json::json!({
                    "used_tokens": usage.input_tokens,
                    "context_window_tokens": self.config.budget.context_tokens,
                    "estimated": false
                });
            }
            let mut m = message("assistant", response.content.clone());
            m.tool_calls = response.tool_calls;
            m.reasoning_content = response.reasoning_content;
            m.metadata = response
                .usage_metadata
                .map(|u| serde_json::json!({"usage":u}));
            s.messages.push(m);
            s.react.as_mut().unwrap().iteration += 1;
            s.react.as_mut().unwrap().reset_retry_counters();
            if calls.is_empty() {
                s.react.as_mut().unwrap().output = Some(response.content);
                s.state = RunState::Completed;
                self.save(store.as_ref(), &mut s, "completed")?;
                if s.state == RunState::Queued {
                    continue;
                }
                // `save("completed")` is the acceptance boundary. A rail may
                // have requested continuation while inspecting this candidate,
                // so InvokeCompleted must only run after the runtime has
                // committed a terminal state. Persist callback write-back in a
                // separate event; if the hook fails, retain a durable failure
                // marker rather than reporting a successful invocation.
                let accepted_output = s
                    .react
                    .as_ref()
                    .unwrap()
                    .output
                    .clone()
                    .unwrap_or(Value::Null);
                if let Err(error) = agent
                    .durable_invoke_completed(&mut s, &accepted_output)
                    .await
                {
                    s.state = RunState::Failed;
                    s.react.as_mut().unwrap().output = Some(serde_json::json!({"error":error}));
                    self.save(store.as_ref(), &mut s, "completion_hook_failed")?;
                    return Ok(s);
                }
                self.save(store.as_ref(), &mut s, "completion_hook_completed")?;
                return Ok(s);
            }
            s.prepared_calls = calls;
            s.next_call = 0;
            s.completed.clear();
            s.react.as_mut().unwrap().batch_pending = true;
            s.state = RunState::Queued;
            self.save(store.as_ref(), &mut s, "model_response_saved")?;
        }
    }
    /// Explicit safe continuation after a process restart. A model request can be
    /// repeated; an uncertain tool intent still requires host reconciliation.
    pub async fn continue_run(&self) -> Result<ExecutionSnapshot> {
        let _operation = self
            .operation
            .try_lock()
            .map_err(|_| RuntimeError::new(ErrorKind::Conflict, "run advancing"))?;
        let guard = self.claim()?;
        let mut s = self.owned()?;
        if s.in_flight.is_some() {
            return self.executor(guard.clone())?.recover(&self.context);
        }
        if s.react.as_ref().unwrap().model_in_flight {
            s.react.as_mut().unwrap().model_in_flight = false;
            s.state = RunState::Queued;
            self.save(guard.as_ref(), &mut s, "model_retry_queued")?;
        }
        self.run_guarded(guard, s).await
    }
    pub fn resolve_recovery(&self, request: RecoveryRequest) -> Result<ExecutionSnapshot> {
        let _operation = self
            .operation
            .try_lock()
            .map_err(|_| RuntimeError::new(ErrorKind::Conflict, "run advancing"))?;
        let guard = self.claim()?;
        self.executor(guard)?
            .resolve_recovery(&self.context, request)
    }
    async fn run_guarded(
        &self,
        guard: Arc<LeaseGuard>,
        s: ExecutionSnapshot,
    ) -> Result<ExecutionSnapshot> {
        *self.active.lock().unwrap() = Some(guard.clone());
        struct Active<'a>(&'a Mutex<Option<Arc<LeaseGuard>>>);
        impl Drop for Active<'_> {
            fn drop(&mut self) {
                self.0.lock().unwrap().take();
            }
        }
        let _active = Active(&self.active);
        crate::single_agent::rail_writeback::bind_task_scope(
            Some(serde_json::to_string(&self.context.identity).unwrap()),
            guard.drive(&self.context, self.drive(guard.clone(), s)),
        )
        .await
    }
}
pub(crate) fn message(role: &str, content: Value) -> BaseMessage {
    BaseMessage {
        role: role.into(),
        content,
        name: None,
        tool_call_id: None,
        tool_calls: None,
        reasoning_content: None,
        metadata: None,
    }
}
#[async_trait]
impl AgentRuntime for ReactRuntime {
    async fn start(&self, identity: RunIdentity, input: Value) -> Result<ExecutionSnapshot> {
        self.check(&identity)?;
        let query = input
            .as_str()
            .or_else(|| input.get("query").and_then(Value::as_str))
            .filter(|q| !q.trim().is_empty())
            .ok_or_else(|| {
                RuntimeError::new(ErrorKind::InvalidInput, "input requires query text")
            })?;
        let _operation = self
            .operation
            .try_lock()
            .map_err(|_| RuntimeError::new(ErrorKind::Conflict, "run advancing"))?;
        let guard = self.claim()?;
        let old = self.store.load(&identity.session_id)?;
        if self.store.load_run(&identity)?.is_some()
            || old.as_ref().is_some_and(|s| {
                s.identity.run_id == identity.run_id
                    || !matches!(
                        s.state,
                        RunState::Completed | RunState::Failed | RunState::Cancelled
                    )
            })
        {
            return Err(RuntimeError::new(ErrorKind::Conflict, "session owns a run"));
        }
        let mut s = ExecutionSnapshot::new(&self.context, vec![]);
        s.react = Some(ReactPosition::default());
        {
            let request = s.react.as_mut().unwrap();
            request.query = Some(query.to_owned());
            request.query_payload = Some(input.clone());
        }
        s.messages = self
            .factory
            .create(&self.context)?
            .durable_initial_messages(query);
        if let Some(parts) = input.get("content").and_then(Value::as_array) {
            if let Some(user) = s.messages.last_mut() {
                user.content = Value::Array(parts.clone());
            }
        }
        if let Some(old) = old {
            if old.workspace != self.context.workspace
                || old.identity.agent_id != identity.agent_id
                || old.identity.parent_run_id != identity.parent_run_id
            {
                return Err(RuntimeError::new(
                    ErrorKind::Conflict,
                    "session binding changed; use an independent session",
                ));
            }
            s.revision = old.revision;
            // Only completed histories have a guaranteed closed tool exchange.
            // Preserve rules/state separately; rebuild current system prompt and
            // remove previous run's system messages.
            if old.state == RunState::Completed && old.react.is_some() {
                let user = s.messages.pop().unwrap();
                let previous_run_id = old.identity.run_id.clone();
                s.messages.extend(
                    old.messages
                        .into_iter()
                        .map(|mut message| {
                            // Legacy history has no reliable message time. Do not assign
                            // inherited usage or fabricated timestamps to the new turn.
                            let metadata = message
                                .metadata
                                .get_or_insert_with(|| serde_json::json!({}));
                            if metadata.is_object() {
                                if metadata.get("run_id").is_none() {
                                    metadata["run_id"] = previous_run_id.clone().into();
                                }
                                if metadata.get("timestamp").is_none() {
                                    metadata["timestamp"] = Value::Null;
                                }
                            }
                            message
                        })
                        .filter(|m| m.role != "system"),
                );
                s.messages.push(user);
                s.product_state = old.product_state;
                s.compression = old.compression;
            }
        }
        self.save(guard.as_ref(), &mut s, "queued")?;
        self.run_guarded(guard, s).await
    }
    async fn input(&self, identity: &RunIdentity, request: &str, input: Value) -> Result<()> {
        self.check(identity)?;
        if request.trim().is_empty() || !input.is_string() {
            return Err(RuntimeError::new(
                ErrorKind::InvalidInput,
                "input needs request ID and text",
            ));
        }
        let active = self.active.lock().unwrap().clone();
        let guard = match active {
            Some(g) => g,
            None => self.claim()?,
        };
        let _lock = self.writes.lock().unwrap();
        let mut s = self.owned()?;
        let p = s.react.as_mut().unwrap();
        if let Some(old) = p.input_requests.get(request) {
            return if old == &input {
                Ok(())
            } else {
                Err(RuntimeError::new(
                    ErrorKind::Conflict,
                    "input request reused",
                ))
            };
        }
        if !matches!(
            s.state,
            RunState::Running | RunState::Queued | RunState::WaitingInput
        ) {
            return Err(RuntimeError::new(
                ErrorKind::Conflict,
                "run cannot accept input",
            ));
        }
        if p.queued_inputs.len() >= 1024 {
            return Err(RuntimeError::new(
                ErrorKind::Conflict,
                "input queue capacity exceeded",
            ));
        }
        p.input_requests.insert(request.into(), input.clone());
        p.queued_inputs.push(input);
        let revision = s.revision;
        s.revision += 1;
        s.outbox.push(RuntimeEvent {
            sequence: s.revision,
            identity: identity.clone(),
            kind: "input_queued".into(),
            call_id: None,
            payload: serde_json::Value::Null,
        });
        guard.commit(&s, revision)
    }
    async fn resume(
        &self,
        identity: &RunIdentity,
        interrupt: &str,
        request: &str,
        approved: bool,
    ) -> Result<ExecutionSnapshot> {
        self.check(identity)?;
        let _operation = self
            .operation
            .try_lock()
            .map_err(|_| RuntimeError::new(ErrorKind::Conflict, "run advancing"))?;
        let guard = self.claim()?;
        // Heartbeat covers approved tools as well as the subsequent model loop.
        *self.active.lock().unwrap() = Some(guard.clone());
        struct Active<'a>(&'a Mutex<Option<Arc<LeaseGuard>>>);
        impl Drop for Active<'_> {
            fn drop(&mut self) {
                self.0.lock().unwrap().take();
            }
        }
        let _active = Active(&self.active);
        let result = guard
            .drive(&self.context, async {
                let s = self
                    .executor(guard.clone())?
                    .resume(&self.context, interrupt, request, approved)
                    .await?;
                self.drive(guard.clone(), s).await
            })
            .await;
        self.active.lock().unwrap().take();
        result
    }
    async fn reply(
        &self,
        identity: &RunIdentity,
        reply: InteractionReply,
    ) -> Result<ExecutionSnapshot> {
        self.check(identity)?;
        let _operation = self
            .operation
            .try_lock()
            .map_err(|_| RuntimeError::new(ErrorKind::Conflict, "run advancing"))?;
        let guard = self.claim()?;
        *self.active.lock().unwrap() = Some(guard.clone());
        struct Active<'a>(&'a Mutex<Option<Arc<LeaseGuard>>>);
        impl Drop for Active<'_> {
            fn drop(&mut self) {
                self.0.lock().unwrap().take();
            }
        }
        let _active = Active(&self.active);
        let result = guard
            .drive(&self.context, async {
                let s = self
                    .executor(guard.clone())?
                    .reply(&self.context, reply)
                    .await?;
                self.drive(guard.clone(), s).await
            })
            .await;
        self.active.lock().unwrap().take();
        result
    }
    async fn cancel(&self, identity: &RunIdentity) -> Result<()> {
        self.check(identity)?;
        self.owned()?;
        self.context.cancel.cancel();
        let _operation = self.operation.lock().await;
        let guard = self.claim()?;
        let mut s = self.owned()?;
        if let Some(call_id) = s.in_flight.clone() {
            s.state = RunState::RecoveryRequired;
            self.save(guard.as_ref(), &mut s, "recovery_required")?;
            let intent_sequence = s
                .outbox
                .iter()
                .rev()
                .find(|e| e.kind == "tool_started" && e.call_id.as_ref() == Some(&call_id))
                .map_or(0, |e| e.sequence);
            let confirmed = s.outbox.iter().any(|e| {
                e.kind == "tool_stopped"
                    && e.call_id.as_ref() == Some(&call_id)
                    && e.sequence > intent_sequence
            });
            if !confirmed {
                let name = s.prepared_calls.get(s.next_call).map(|c| c.name.as_str());
                let tool = self
                    .tools
                    .iter()
                    .find(|t| Some(t.name()) == name)
                    .ok_or_else(|| {
                        RuntimeError::new(
                            ErrorKind::RecoveryRequired,
                            "cannot locate uncertain tool",
                        )
                    })?;
                guard
                    .drive(&self.context, async {
                        tokio::time::timeout(
                            Duration::from_secs(5),
                            tool.cancel_and_wait(&self.context, &call_id),
                        )
                        .await
                        .map_err(|_| {
                            RuntimeError::new(ErrorKind::RecoveryRequired, "tool stop timed out")
                        })?
                        .map_err(|_| {
                            RuntimeError::new(
                                ErrorKind::RecoveryRequired,
                                "tool stop is unconfirmed",
                            )
                        })
                    })
                    .await?;
            }
        } else if !matches!(
            s.state,
            RunState::Completed | RunState::Cancelled | RunState::Failed
        ) {
            s.pending = None;
            s.state = RunState::Cancelled;
            self.save(guard.as_ref(), &mut s, "cancelled")?;
        }
        Ok(())
    }
    async fn snapshot(&self, identity: &RunIdentity) -> Result<ExecutionSnapshot> {
        self.check(identity)?;
        let saved = self
            .store
            .load_run(identity)?
            .ok_or_else(|| RuntimeError::new(ErrorKind::NotFound, "run not found"))?;
        if saved.workspace != self.context.workspace
            || saved.allowed_tools != self.context.allowed_tools
            || saved.react.is_none()
        {
            return Err(RuntimeError::new(
                ErrorKind::Conflict,
                "snapshot ownership mismatch",
            ));
        }
        Ok(saved)
    }
    async fn stream(&self, identity: &RunIdentity, after: u64) -> Result<Vec<RuntimeEvent>> {
        Ok(self
            .snapshot(identity)
            .await?
            .outbox
            .into_iter()
            .filter(|e| e.sequence > after)
            .collect())
    }
}

#[cfg(test)]
mod retry_backoff_tests {
    use super::*;

    /// Test-only stand-in for a run deadline margin. The production constant
    /// was a bench-derived value (W6 3600s) and is gone (A0004 C-04): callers
    /// that know the real run deadline pass their own margin.
    const TEST_RUN_DEADLINE_MARGIN_SECS: u64 = 3600;

    /// C10 (W6 第 2 单 v2-R1-01 方案 A)：base×2^retry 攀升、封顶 60s、带抖动。
    #[test]
    fn model_retry_backoff_climbs_and_caps() {
        // retry starts at 1 → 500ms base, plus 0..1000ms jitter.
        let first = model_retry_backoff(1);
        assert!(first >= Duration::from_millis(500), "first={first:?}");
        assert!(first < Duration::from_millis(1500), "first={first:?}");

        let second = model_retry_backoff(2);
        assert!(second >= Duration::from_millis(1000), "second={second:?}");
        assert!(second < Duration::from_millis(2000), "second={second:?}");

        // Past the cap: 250<<8 = 64s clamps to 60s (+jitter ≤ 1s).
        let capped = model_retry_backoff(20);
        assert!(capped >= Duration::from_millis(60_000), "capped={capped:?}");
        assert!(capped <= Duration::from_millis(61_000), "capped={capped:?}");
    }

    /// W7 分账：缺省三本账（2/2/2）最坏墙 2520s，落在 3600s run 死线余量内。
    #[test]
    fn default_retry_budgets_fit_run_deadline_margin() {
        let config = ReactRuntimeConfig::default();
        assert_eq!(config.retry_worst_case_wall_secs(), 6 * 420);
        assert_eq!(
            config.retry_calibration_violation(Duration::from_secs(
                TEST_RUN_DEADLINE_MARGIN_SECS
            )),
            None
        );
    }

    /// 标定约束可显形超限配置（W6 v2-R2-03 A2 组合失配）。
    #[test]
    fn oversized_retry_bucket_violates_calibration() {
        let mut config = ReactRuntimeConfig::default();
        config.max_model_retries = 10;
        let violation = config
            .retry_calibration_violation(Duration::from_secs(TEST_RUN_DEADLINE_MARGIN_SECS))
            .expect("10+2+2 attempts × 420s must exceed 3600s");
        assert!(violation.contains("exceeds"), "{violation}");
        assert!(violation.contains("3600"), "{violation}");
    }

    /// 旧快照无 feedback/repair 字段 → 按 0 兼容（v2-R3-07 观测缺口配套）。
    #[test]
    fn legacy_position_defaults_new_retry_counters_to_zero() {
        let legacy = serde_json::json!({
            "iteration": 3,
            "model_in_flight": false,
            "model_retries": 2,
            "batch_pending": false,
            "callback_state": {},
            "input_requests": {},
            "queued_inputs": [],
            "output": null
        });
        let position: ReactPosition = serde_json::from_value(legacy).unwrap();
        assert_eq!(position.model_retries, 2);
        assert_eq!(position.feedback_retries, 0);
        assert_eq!(position.repair_retries, 0);
    }

    /// 整步成功边界统一清零三本账。
    #[test]
    fn successful_step_resets_all_retry_counters() {
        let mut position = ReactPosition {
            model_retries: 2,
            feedback_retries: 1,
            repair_retries: 3,
            ..Default::default()
        };
        position.reset_retry_counters();
        assert_eq!(
            (
                position.model_retries,
                position.feedback_retries,
                position.repair_retries
            ),
            (0, 0, 0)
        );
    }
}

/// A0005 R3：把工具结果里过长的**字符串字段**截短（head+tail＋标记）。
///
/// 只改字符串内容，JSON 结构保持合法；数字/布尔/空值原样保留。
fn cap_tool_outcome(value: &Value, max_chars: usize) -> Value {
    if max_chars == 0 {
        return value.clone();
    }
    match value {
        Value::String(text) => Value::String(cap_text(text, max_chars)),
        Value::Array(items) => Value::Array(
            items
                .iter()
                .map(|item| cap_tool_outcome(item, max_chars))
                .collect(),
        ),
        Value::Object(map) => Value::Object(
            map.iter()
                .map(|(key, item)| (key.clone(), cap_tool_outcome(item, max_chars)))
                .collect(),
        ),
        other => other.clone(),
    }
}

fn cap_text(text: &str, max_chars: usize) -> String {
    let total = text.chars().count();
    if total <= max_chars {
        return text.to_string();
    }
    let head_chars = max_chars * 3 / 4;
    let tail_chars = max_chars - head_chars;
    let head: String = text.chars().take(head_chars).collect();
    let tail: String = text.chars().skip(total - tail_chars).collect();
    format!(
        "{head}\n…[truncated: kept {max_chars} of {total} chars (head+tail); middle omitted]…\n{tail}"
    )
}

#[cfg(test)]
mod tool_field_cap_tests {
    use super::{cap_text, cap_tool_outcome};
    use serde_json::json;

    #[test]
    fn short_strings_untouched_and_structure_kept() {
        let value = json!({"stdout": "ok", "exit": 0, "ok": true, "nested": ["a", "b"]});
        assert_eq!(cap_tool_outcome(&value, 64), value);
    }

    #[test]
    fn long_field_truncated_but_json_valid() {
        let value = json!({"stdout": "x".repeat(4000), "stderr": "", "exit": 1});
        let capped = cap_tool_outcome(&value, 512);
        let text = capped["stdout"].as_str().unwrap();
        assert!(text.contains("truncated: kept 512 of 4000"));
        assert!(text.len() < 800);
        assert_eq!(capped["exit"], json!(1));
        assert_eq!(capped["stderr"], json!(""));
        // Still serializable / parseable.
        let round: serde_json::Value =
            serde_json::from_str(&serde_json::to_string(&capped).unwrap()).unwrap();
        assert_eq!(round["exit"], json!(1));
    }

    #[test]
    fn zero_disables_cap() {
        let value = json!({"stdout": "y".repeat(1000)});
        assert_eq!(cap_tool_outcome(&value, 0), value);
    }

    #[test]
    fn unicode_text_is_char_safe() {
        let out = cap_text(&"界".repeat(1000), 100);
        assert!(out.contains("truncated: kept 100 of 1000"));
    }
}

/// A0005 R4：把工具结果里的 `stdout`/`stderr` 字节数组还原成文本。
///
/// 进程结果以 `[45,45,45,...]`（每个字节一个十进制数）进入 JSON 时，
/// 同一个字符要占约 4 个字符宽度（数字+逗号），实测占工具消息字符的 67%。
/// 模型读到的应当是文本，而不是字节码；转换是 lossless（UTF-8 无效字节用
/// U+FFFD 替代）。只处理 `stdout`/`stderr` 两个键，且要求元素全部是 0..=255
/// 的整数，避免误伤普通数值数组。
fn render_byte_arrays_as_text(value: &mut Value) {
    match value {
        Value::Object(map) => {
            for key in ["stdout", "stderr"] {
                if let Some(Value::Array(items)) = map.get(key) {
                    let mut bytes = Vec::with_capacity(items.len());
                    let mut all_bytes = true;
                    for item in items {
                        match item.as_u64() {
                            Some(byte) if byte <= 255 => bytes.push(byte as u8),
                            _ => {
                                all_bytes = false;
                                break;
                            }
                        }
                    }
                    if all_bytes && !bytes.is_empty() {
                        map.insert(
                            key.to_string(),
                            Value::String(String::from_utf8_lossy(&bytes).into_owned()),
                        );
                    }
                }
            }
            for item in map.values_mut() {
                render_byte_arrays_as_text(item);
            }
        }
        Value::Array(items) => {
            for item in items.iter_mut() {
                render_byte_arrays_as_text(item);
            }
        }
        _ => {}
    }
}

#[cfg(test)]
mod tool_byte_array_tests {
    use super::render_byte_arrays_as_text;
    use serde_json::json;

    #[test]
    fn stdout_bytes_become_text() {
        let mut value = json!({"Success": {"stdout": [104, 105, 10], "stderr": [], "exit": 0}});
        render_byte_arrays_as_text(&mut value);
        assert_eq!(value["Success"]["stdout"], json!("hi\n"));
        assert_eq!(value["Success"]["exit"], json!(0));
    }

    #[test]
    fn non_byte_arrays_untouched() {
        let mut value = json!({"stdout": [1, 999, 3], "numbers": [104, 105]});
        let before = value.clone();
        render_byte_arrays_as_text(&mut value);
        assert_eq!(value, before);
    }

    #[test]
    fn nested_byte_arrays_handled() {
        let mut value = json!({"a": {"b": [{"stdout": [65]}]}});
        render_byte_arrays_as_text(&mut value);
        assert_eq!(value["a"]["b"][0]["stdout"], json!("A"));
    }

    #[test]
    fn invalid_utf8_is_lossy() {
        let mut value = json!({"stderr": [255, 254]});
        render_byte_arrays_as_text(&mut value);
        assert!(value["stderr"].as_str().unwrap().contains('\u{FFFD}'));
    }
}
