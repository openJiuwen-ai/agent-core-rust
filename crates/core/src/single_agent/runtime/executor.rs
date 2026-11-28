//! Durable tool batches for the existing ReAct loop. No model is called here.
use super::{
    lease::{LeaseClock, LeaseConfig, LeaseGuard},
    store::SessionStore,
    *,
};
use std::collections::{HashMap, HashSet};

pub struct DurableToolExecutor {
    store: Arc<dyn SessionStore>,
    gate: Arc<dyn ToolGate>,
    tools: HashMap<String, Arc<dyn ContextualTool>>,
    lease: Option<LeaseConfig>,
    commit_lock: Option<Arc<std::sync::Mutex<()>>>,
}
impl DurableToolExecutor {
    pub fn new(
        store: Arc<dyn SessionStore>,
        gate: Arc<dyn ToolGate>,
        tools: Vec<Arc<dyn ContextualTool>>,
    ) -> Result<Self> {
        let mut registry = HashMap::new();
        for tool in tools {
            if registry.insert(tool.name().to_owned(), tool).is_some() {
                return Err(RuntimeError::new(
                    ErrorKind::Conflict,
                    "duplicate tool name",
                ));
            }
        }
        Ok(Self {
            store,
            gate,
            tools: registry,
            lease: None,
            commit_lock: None,
        })
    }
    pub(crate) fn with_commit_lock(mut self, lock: Arc<std::sync::Mutex<()>>) -> Self {
        self.commit_lock = Some(lock);
        self
    }
    /// Enable operation-scoped session ownership and automatic heartbeat renewal.
    /// All workers for a leased session must use lease-aware stores/executors.
    pub fn with_worker_lease(
        mut self,
        worker_id: impl Into<String>,
        ttl: std::time::Duration,
        clock: Arc<dyn LeaseClock>,
    ) -> Result<Self> {
        self.lease = Some(LeaseConfig::new(worker_id.into(), ttl, clock)?);
        Ok(self)
    }
    fn claim(&self, ctx: &ToolExecutionContext) -> Result<(Self, Option<Arc<LeaseGuard>>)> {
        let guard = self
            .lease
            .as_ref()
            .map(|config| {
                let token = self.store.acquire_lease(
                    &ctx.identity.session_id,
                    &config.worker_id,
                    config.clock.now_ms()?,
                    config.ttl_ms,
                )?;
                Ok::<_, RuntimeError>(Arc::new(LeaseGuard {
                    store: self.store.clone(),
                    token,
                    config: config.clone(),
                    cancel: ctx.cancel.clone(),
                }))
            })
            .transpose()?;
        let store: Arc<dyn SessionStore> = match &guard {
            Some(guard) => guard.clone(),
            None => self.store.clone(),
        };
        Ok((
            Self {
                store,
                gate: self.gate.clone(),
                tools: self.tools.clone(),
                lease: None,
                commit_lock: self.commit_lock.clone(),
            },
            guard,
        ))
    }
    pub async fn start(
        &self,
        ctx: &ToolExecutionContext,
        calls: Vec<ToolCall>,
    ) -> Result<ExecutionSnapshot> {
        let (executor, guard) = self.claim(ctx)?;
        let operation = executor.start_inner(ctx, calls);
        match guard {
            Some(guard) => guard.drive(ctx, operation).await,
            None => operation.await,
        }
    }
    /// Classify interrupted execution without replaying a tool. A live lease
    /// excludes recovery; expiry alone does not prove external processes stopped.
    pub fn recover(&self, ctx: &ToolExecutionContext) -> Result<ExecutionSnapshot> {
        let (executor, _guard) = self.claim(ctx)?;
        executor.recover_inner(ctx)
    }
    /// Commit a host-verified decision without invoking tools. The host must
    /// first stop/inspect the old process; a lease fences storage, not OS effects.
    pub fn resolve_recovery(
        &self,
        ctx: &ToolExecutionContext,
        request: RecoveryRequest,
    ) -> Result<ExecutionSnapshot> {
        let (executor, _guard) = self.claim(ctx)?;
        executor.resolve_recovery_inner(ctx, request)
    }
    pub async fn resume(
        &self,
        ctx: &ToolExecutionContext,
        interrupt: &str,
        request: &str,
        approved: bool,
    ) -> Result<ExecutionSnapshot> {
        let (executor, guard) = self.claim(ctx)?;
        let operation = executor.resume_inner(ctx, interrupt, request, approved);
        match guard {
            Some(guard) => guard.drive(ctx, operation).await,
            None => operation.await,
        }
    }
    pub async fn reply(
        &self,
        ctx: &ToolExecutionContext,
        reply: InteractionReply,
    ) -> Result<ExecutionSnapshot> {
        let (executor, guard) = self.claim(ctx)?;
        let operation = executor.reply_inner(ctx, reply);
        match guard {
            Some(guard) => guard.drive(ctx, operation).await,
            None => operation.await,
        }
    }
    /// Continue a saved safe position under a fresh operation lease.
    pub async fn continue_queued(&self, ctx: &ToolExecutionContext) -> Result<ExecutionSnapshot> {
        let (executor, guard) = self.claim(ctx)?;
        let operation = executor.continue_queued_inner(ctx);
        match guard {
            Some(guard) => guard.drive(ctx, operation).await,
            None => operation.await,
        }
    }
    fn save(
        &self,
        snapshot: &mut ExecutionSnapshot,
        ctx: &ToolExecutionContext,
        kind: &str,
        call_id: Option<String>,
    ) -> Result<()> {
        self.save_with_payload(snapshot, ctx, kind, call_id, serde_json::Value::Null)
    }
    fn save_with_payload(
        &self,
        snapshot: &mut ExecutionSnapshot,
        ctx: &ToolExecutionContext,
        kind: &str,
        call_id: Option<String>,
        payload: serde_json::Value,
    ) -> Result<()> {
        let _lock = self.commit_lock.as_ref().map(|l| l.lock().unwrap());
        if snapshot.react.is_some() {
            if let Some(latest) = self.store.load(&snapshot.identity.session_id)? {
                if latest.revision > snapshot.revision {
                    if latest.identity != snapshot.identity
                        || latest
                            .outbox
                            .iter()
                            .any(|e| e.sequence > snapshot.revision && e.kind != "input_queued")
                    {
                        return Err(RuntimeError::new(
                            ErrorKind::Conflict,
                            "execution changed during batch",
                        ));
                    }
                    let inbox = latest.react.as_ref().ok_or_else(|| {
                        RuntimeError::new(ErrorKind::Conflict, "missing model position")
                    })?;
                    let local = snapshot.react.as_mut().unwrap();
                    local.input_requests = inbox.input_requests.clone();
                    local.queued_inputs = inbox.queued_inputs.clone();
                    snapshot.revision = latest.revision;
                    snapshot.outbox = latest.outbox;
                }
            }
        }
        let now = chrono::Utc::now().timestamp_millis();
        for message in &mut snapshot.messages {
            let metadata = message
                .metadata
                .get_or_insert_with(|| serde_json::json!({}));
            if metadata.is_object() && metadata.get("timestamp").is_none() {
                metadata["timestamp"] = now.into();
                metadata["run_id"] = snapshot.identity.run_id.clone().into();
            }
        }
        let expected = snapshot.revision;
        snapshot.revision += 1;
        let event = RuntimeEvent {
            sequence: snapshot.revision,
            identity: snapshot.identity.clone(),
            kind: kind.into(),
            call_id,
            payload: match payload {
                serde_json::Value::Object(mut values) => {
                    values.insert("timestamp".into(), now.into());
                    serde_json::Value::Object(values)
                }
                _ => serde_json::json!({"timestamp":now}),
            },
        };
        snapshot.outbox.push(event.clone());
        if let Err(e) = self.store.commit(snapshot, expected) {
            snapshot.revision = expected;
            snapshot.outbox.pop();
            return Err(e);
        }
        // Publish only after commit. C can recover missed delivery from the outbox.
        if let Some(sink) = &ctx.events {
            sink.emit(&event);
        }
        Ok(())
    }
    fn owned(&self, ctx: &ToolExecutionContext) -> Result<ExecutionSnapshot> {
        let s = self
            .store
            .load(&ctx.identity.session_id)?
            .ok_or_else(|| RuntimeError::new(ErrorKind::NotFound, "run not found"))?
            .upgrade_schema()?;
        if s.identity != ctx.identity
            || s.workspace != ctx.workspace
            || s.allowed_tools != ctx.allowed_tools
        {
            return Err(RuntimeError::new(
                ErrorKind::InvalidInput,
                "run or workspace ownership mismatch",
            ));
        }
        Ok(s)
    }
    pub(crate) fn validate_call(call: &ToolCall) -> Result<()> {
        if call.id.as_deref().unwrap_or("").trim().is_empty()
            || call.name.trim().is_empty()
            || !serde_json::from_str::<Value>(&call.arguments)
                .map(|v| v.is_object())
                .unwrap_or(false)
        {
            return Err(RuntimeError::new(
                ErrorKind::InvalidInput,
                "tool requires id, name and JSON object arguments",
            ));
        }
        Ok(())
    }
    async fn start_inner(
        &self,
        ctx: &ToolExecutionContext,
        calls: Vec<ToolCall>,
    ) -> Result<ExecutionSnapshot> {
        if [
            &ctx.identity.session_id,
            &ctx.identity.run_id,
            &ctx.identity.agent_id,
            &ctx.workspace.project_id,
        ]
        .iter()
        .any(|v| v.trim().is_empty())
        {
            return Err(RuntimeError::new(
                ErrorKind::InvalidInput,
                "run/session/agent/project identity must be nonempty",
            ));
        }
        let mut ids = HashSet::new();
        for call in &calls {
            Self::validate_call(call)?;
            if !ids.insert(call.id.clone()) {
                return Err(RuntimeError::new(
                    ErrorKind::InvalidInput,
                    "duplicate call id",
                ));
            }
        }
        let mut s = ExecutionSnapshot::new(ctx, calls);
        if let Some(old) = self.store.load(&ctx.identity.session_id)? {
            if old.identity.run_id == ctx.identity.run_id
                || !matches!(
                    old.state,
                    RunState::Completed | RunState::Cancelled | RunState::Failed
                )
            {
                return Err(RuntimeError::new(
                    ErrorKind::Conflict,
                    "session already owns a run",
                ));
            }
            s.revision = old.revision;
        }
        self.save(&mut s, ctx, "queued", None)?;
        self.advance(ctx, s).await
    }
    /// Recovery is explicit and requires the caller to have stopped the old worker.
    /// Running/in-flight snapshots are never replayed automatically.
    fn recover_inner(&self, ctx: &ToolExecutionContext) -> Result<ExecutionSnapshot> {
        let mut s = self.owned(ctx)?;
        if s.state != RunState::RecoveryRequired
            && (s.in_flight.is_some() || s.state == RunState::Running)
        {
            s.state = RunState::RecoveryRequired;
            self.save(&mut s, ctx, "recovery_required", None)?;
        }
        Ok(s)
    }
    pub fn snapshot(&self, ctx: &ToolExecutionContext) -> Result<ExecutionSnapshot> {
        self.owned(ctx)
    }
    /// Persist a verified recovery decision without invoking any tool. Call
    /// continue_queued separately to advance; retries always pass the gate again.
    /// This is a trusted host API, not approval input or a model-accessible tool.
    /// As with recover, the caller must ensure the previous worker has stopped.
    fn resolve_recovery_inner(
        &self,
        ctx: &ToolExecutionContext,
        request: RecoveryRequest,
    ) -> Result<ExecutionSnapshot> {
        let mut s = self.owned(ctx)?;
        if let Some(previous) = s
            .recovery_resolutions
            .iter()
            .find(|r| r.request_id == request.request_id)
        {
            return if previous == &request {
                Ok(s)
            } else {
                Err(RuntimeError::new(
                    ErrorKind::Conflict,
                    "recovery request key reused",
                ))
            };
        }
        if request.request_id.trim().is_empty()
            || request.call_id.trim().is_empty()
            || request.evidence_reference.trim().is_empty()
            || matches!(&request.resolution, RecoveryResolution::VerifiedFailure { code, .. } if code.trim().is_empty())
        {
            return Err(RuntimeError::new(
                ErrorKind::InvalidInput,
                "recovery requires request, call and evidence identifiers",
            ));
        }
        if Self::approval_request_used(&s, &request.request_id)
            || s.revision != request.expected_revision
        {
            return Err(RuntimeError::new(
                ErrorKind::Conflict,
                "recovery revision or request conflict",
            ));
        }
        if s.state != RunState::RecoveryRequired
            || s.in_flight.as_deref() != Some(&request.call_id)
            || s.prepared_calls
                .get(s.next_call)
                .and_then(|c| c.id.as_deref())
                != Some(&request.call_id)
            || s.pending.is_some()
        {
            return Err(RuntimeError::new(
                ErrorKind::InvalidInput,
                "run has no matching uncertain call",
            ));
        }
        let id = request.call_id.clone();
        s.state = RunState::Queued;
        s.authorized_call = None;
        match &request.resolution {
            RecoveryResolution::VerifiedSuccess(value) => {
                self.finish_call(&mut s, id.clone(), ToolOutcome::Success(value.clone()));
            }
            RecoveryResolution::VerifiedFailure { code, retriable } => {
                self.finish_call(
                    &mut s,
                    id.clone(),
                    ToolOutcome::Failure {
                        code: code.clone(),
                        retriable: *retriable,
                        message: None,
                    },
                );
            }
            RecoveryResolution::VerifiedNotExecuted => s.in_flight = None,
            RecoveryResolution::Abort => {
                s.in_flight = None;
                s.state = RunState::Failed;
                // 与其它失败出口一致：原因写进 `react.output`，宿主只读这一处。
                // 非 ReAct 运行没有这个位置，跳过即可。
                if let Some(position) = s.react.as_mut() {
                    position.output = Some(serde_json::json!({"error":{
                        "kind":"RecoveryRequired",
                        "message":format!("recovery aborted for uncertain call {id}"),
                        "retriable":false
                    }}));
                }
            }
        }
        s.recovery_resolutions.push(request);
        self.save(&mut s, ctx, "recovery_resolved", Some(id))?;
        Ok(s)
    }
    fn approval_request_used(s: &ExecutionSnapshot, request: &str) -> bool {
        s.consumed_requests.iter().any(|k| {
            serde_json::from_str::<(String, String, bool)>(k)
                .map(|v| v.0 == request)
                .unwrap_or(false)
        })
    }
    async fn resume_inner(
        &self,
        ctx: &ToolExecutionContext,
        interrupt: &str,
        request: &str,
        approved: bool,
    ) -> Result<ExecutionSnapshot> {
        let s = self.owned(ctx)?;
        if let Some(previous) = s.consumed_interactions.get(request) {
            let previous: InteractionReply = serde_json::from_str(previous).map_err(|_| {
                RuntimeError::new(ErrorKind::Storage, "invalid stored interaction reply")
            })?;
            let same_decision = matches!(
                (&previous.decision, approved),
                (InteractionDecision::Authorize, true)
                    | (InteractionDecision::Reject { .. }, false)
            );
            return if previous.interrupt_id == interrupt && same_decision {
                Ok(s)
            } else {
                Err(RuntimeError::new(
                    ErrorKind::Conflict,
                    "request key reused with different reply",
                ))
            };
        }
        let call_id = s
            .pending
            .as_ref()
            .filter(|p| p.id == interrupt)
            .map(|p| p.call_id.clone())
            .unwrap_or_default();
        let decision = if approved {
            InteractionDecision::Authorize
        } else {
            InteractionDecision::Reject {
                reason: "approval denied".into(),
            }
        };
        self.reply_owned(
            ctx,
            s,
            InteractionReply {
                request_id: request.into(),
                interrupt_id: interrupt.into(),
                tool_call_id: call_id,
                decision,
            },
        )
        .await
    }

    async fn reply_inner(
        &self,
        ctx: &ToolExecutionContext,
        reply: InteractionReply,
    ) -> Result<ExecutionSnapshot> {
        let s = self.owned(ctx)?;
        self.reply_owned(ctx, s, reply).await
    }

    async fn reply_owned(
        &self,
        ctx: &ToolExecutionContext,
        mut s: ExecutionSnapshot,
        reply: InteractionReply,
    ) -> Result<ExecutionSnapshot> {
        let canonical = serde_json::to_string(&reply).map_err(|_| {
            RuntimeError::new(
                ErrorKind::InvalidInput,
                "interaction reply is not serializable",
            )
        })?;
        if let Some(previous) = s.consumed_interactions.get(&reply.request_id) {
            return if previous == &canonical {
                Ok(s)
            } else {
                Err(RuntimeError::new(
                    ErrorKind::Conflict,
                    "request key reused with different reply",
                ))
            };
        }
        if reply.request_id.trim().is_empty()
            || Self::approval_request_used(&s, &reply.request_id)
            || s.recovery_resolutions
                .iter()
                .any(|r| r.request_id == reply.request_id)
        {
            return Err(RuntimeError::new(
                ErrorKind::Conflict,
                "request key reused with different reply",
            ));
        }
        let pending = s
            .pending
            .as_ref()
            .filter(|p| {
                p.id == reply.interrupt_id
                    && p.call_id == reply.tool_call_id
                    && s.state == RunState::WaitingInput
            })
            .cloned()
            .ok_or_else(|| {
                RuntimeError::new(ErrorKind::InvalidInput, "stale or unknown interaction")
            })?;
        match (&pending.action, &reply.decision) {
            (InteractionAction::AuthorizeTool, InteractionDecision::Authorize)
            | (InteractionAction::AuthorizeTool, InteractionDecision::Reject { .. })
            | (InteractionAction::ResolveTool, InteractionDecision::Resolve { .. })
            | (InteractionAction::ResolveTool, InteractionDecision::Reject { .. }) => {}
            _ => {
                return Err(RuntimeError::new(
                    ErrorKind::InvalidInput,
                    "interaction decision does not match pending action",
                ));
            }
        }
        s.consumed_interactions
            .insert(reply.request_id.clone(), canonical);
        s.pending = None;
        s.state = RunState::Queued;
        match &reply.decision {
            InteractionDecision::Authorize => {
                s.authorized_call = Some(pending.call_id.clone());
            }
            InteractionDecision::Resolve { tool_result, .. } => {
                self.finish_call(
                    &mut s,
                    pending.call_id.clone(),
                    ToolOutcome::Success(tool_result.clone()),
                );
            }
            InteractionDecision::Reject { reason } => {
                self.finish_call(
                    &mut s,
                    pending.call_id.clone(),
                    ToolOutcome::Denied {
                        reason: reason.clone(),
                    },
                );
            }
        }
        let payload = serde_json::to_value(&reply).map_err(|_| {
            RuntimeError::new(
                ErrorKind::InvalidInput,
                "interaction reply is not serializable",
            )
        })?;
        self.save_with_payload(
            &mut s,
            ctx,
            "interaction_resolved",
            Some(pending.call_id),
            payload,
        )?;
        self.advance(ctx, s).await
    }
    /// Continue a durable queued position after a restart before tool intent.
    async fn continue_queued_inner(&self, ctx: &ToolExecutionContext) -> Result<ExecutionSnapshot> {
        let s = self.owned(ctx)?;
        if s.state != RunState::Queued || s.in_flight.is_some() {
            return Err(RuntimeError::new(
                ErrorKind::Conflict,
                "run is not at a safe queued position",
            ));
        }
        self.advance(ctx, s).await
    }
    fn finish_call(&self, s: &mut ExecutionSnapshot, id: String, outcome: ToolOutcome) {
        s.completed.push(CompletedCall {
            call_id: id,
            outcome,
        });
        s.next_call += 1;
        s.in_flight = None;
    }
    async fn advance(
        &self,
        ctx: &ToolExecutionContext,
        mut s: ExecutionSnapshot,
    ) -> Result<ExecutionSnapshot> {
        let mut replacements = 0;
        while s.next_call < s.prepared_calls.len() {
            if self.gate.should_pause(ctx)? {
                s.state = RunState::Queued;
                self.save(&mut s, ctx, "paused", None)?;
                return Ok(s);
            }
            if ctx.cancel.is_cancelled()
                || ctx
                    .deadline
                    .is_some_and(|d| d <= tokio::time::Instant::now())
            {
                s.state = RunState::Cancelled;
                self.save(&mut s, ctx, "cancelled", None)?;
                return Ok(s);
            }
            let mut call = s.prepared_calls[s.next_call].clone();
            let id = call.id.clone().unwrap();
            let decision = if !ctx.allowed_tools.contains(&call.name) {
                ToolDecision::Deny {
                    reason: "tool forbidden by execution policy".into(),
                }
            } else if s.authorized_call.as_deref() == Some(&id) {
                self.gate.validate_authorized(ctx, &call).await?
            } else {
                let deadline = async {
                    match ctx.deadline {
                        Some(d) => tokio::time::sleep_until(d).await,
                        None => std::future::pending::<()>().await,
                    }
                };
                tokio::select! {
                    biased;
                    _ = ctx.cancel.cancelled() => { s.state = RunState::Cancelled; self.save(&mut s, ctx, "cancelled", None)?; return Ok(s); }
                    _ = deadline => { s.state = RunState::Cancelled; self.save(&mut s, ctx, "cancelled", None)?; return Ok(s); }
                    result = self.gate.decide(ctx, &call) => result?,
                }
            };
            s.authorized_call = None;
            match decision {
                ToolDecision::Suspend { prompt } => {
                    let pending = PendingInterrupt {
                        id: uuid::Uuid::new_v4().to_string(),
                        call_id: id.clone(),
                        prompt,
                        kind: "tool_approval".into(),
                        input_schema: Value::Null,
                        presentation: Value::Null,
                        action: InteractionAction::AuthorizeTool,
                    };
                    s.pending = Some(pending);
                    s.state = RunState::WaitingInput;
                    let payload = serde_json::to_value(s.pending.as_ref().unwrap()).unwrap();
                    self.save_with_payload(&mut s, ctx, "waiting_input", Some(id), payload)?;
                    return Ok(s);
                }
                ToolDecision::RequestInput { request } => {
                    let pending = PendingInterrupt {
                        id: uuid::Uuid::new_v4().to_string(),
                        call_id: id.clone(),
                        prompt: request.prompt,
                        kind: request.kind,
                        input_schema: request.input_schema,
                        presentation: request.presentation,
                        action: request.action,
                    };
                    s.pending = Some(pending);
                    s.state = RunState::WaitingInput;
                    let payload = serde_json::to_value(s.pending.as_ref().unwrap()).unwrap();
                    self.save_with_payload(&mut s, ctx, "waiting_input", Some(id), payload)?;
                    return Ok(s);
                }
                ToolDecision::Deny { reason } => {
                    self.finish_call(&mut s, id.clone(), ToolOutcome::Denied { reason });
                    self.save(&mut s, ctx, "tool_denied", Some(id))?;
                    continue;
                }
                ToolDecision::Replace { call: replacement } => {
                    replacements += 1;
                    if replacements > 8 {
                        return Err(RuntimeError::new(
                            ErrorKind::InvalidInput,
                            "too many tool replacements",
                        ));
                    }
                    Self::validate_call(&replacement)?;
                    if replacement.id != call.id || !ctx.allowed_tools.contains(&replacement.name) {
                        return Err(RuntimeError::new(
                            ErrorKind::InvalidInput,
                            "replacement changed identity or exceeded policy",
                        ));
                    }
                    if replacement != call {
                        call = replacement;
                        s.prepared_calls[s.next_call] = call.clone();
                        // Changed calls must pass the same permission gate before side effects.
                        self.save(&mut s, ctx, "tool_replaced", Some(id))?;
                        continue;
                    }
                }
                ToolDecision::Allow => {}
            }
            let Some(tool) = self.tools.get(&call.name) else {
                // 模型可能调到一个当前执行器没有注册的工具：静态提示词会推荐
                // 运行时未启用的能力（例如未配置搜索服务时的 file_list），
                // 动态工具也可能在轮间卸载。这是这一条调用的问题，不是整条
                // run 的——按工具级失败交回模型改道，不让一次调用把 run 判死。
                log::warn!(
                    target: "openjiuwen.tool",
                    "tool call: name={} outcome=unregistered",
                    call.name
                );
                self.finish_call(
                    &mut s,
                    id.clone(),
                    ToolOutcome::Failure {
                        code: "NotFound".into(),
                        retriable: false,
                        message: None,
                    },
                );
                self.save(&mut s, ctx, "tool_finished", Some(id))?;
                continue;
            };
            s.state = RunState::Running;
            s.in_flight = Some(id.clone());
            // Commit intent before any side effect. CAS excludes a second worker.
            self.save(&mut s, ctx, "tool_started", Some(id.clone()))?;
            let started = std::time::Instant::now();
            let args_bytes = call.arguments.len();
            let target = tool_target(&call.arguments);
            let deadline = async {
                match ctx.deadline {
                    Some(d) => tokio::time::sleep_until(d).await,
                    None => std::future::pending::<()>().await,
                }
            };
            let result = tokio::select! {
                biased;
                _ = ctx.cancel.cancelled() => None,
                _ = deadline => None,
                result = tool.invoke(ctx, serde_json::from_str(&call.arguments).unwrap()) => Some(result),
            };
            // 一次工具调用的规模与耗时。模型的一「步」可以是若干个工具调用，
            // 只有工具层能回答这些步是必需动作还是原地打转（反复读同一文件、
            // 写完又自检又改）。只记规模，不记参数与结果正文——那里可能有文件
            // 内容与用户数据。
            {
                let (outcome, result_bytes) = match &result {
                    Some(Ok(v)) => (
                        "success".to_string(),
                        serde_json::to_string(v).map_or(0, |s| s.len()),
                    ),
                    // 只记 kind 的话，同一个 RecoveryRequired 到底来自哪一处
                    // 无从分辨；message 是固定文案，不带参数与用户数据。
                    Some(Err(e)) => (format!("error:{:?}:{}", e.kind, e.message), 0),
                    None => ("cancelled".to_string(), 0),
                };
                log::info!(
                    target: "openjiuwen.tool",
                    "tool call: name={} target={target} args_bytes={args_bytes} elapsed_ms={} \
                     outcome={outcome} result_bytes={result_bytes}",
                    call.name,
                    started.elapsed().as_millis()
                );
            }
            let outcome = match result {
                Some(Ok(v)) => ToolOutcome::Success(v),
                Some(Err(e)) if e.kind == ErrorKind::RecoveryRequired => {
                    // An adapter may have completed a side effect before its receipt failed.
                    // Preserve the intent for host reconciliation; do not finish or replay it.
                    s.state = RunState::RecoveryRequired;
                    // 与其它失败出口一致：原因写进 `react.output`，宿主只读这一处。
                    // 不写的话，产品层拼出来的收尾原因永远是空的，用户只能看到
                    // 状态名，排查时无从下手。
                    if let Some(position) = s.react.as_mut() {
                        position.output = Some(serde_json::json!({"error": e}));
                    }
                    self.save(&mut s, ctx, "recovery_required", Some(id))?;
                    return Ok(s);
                }
                Some(Err(e)) => ToolOutcome::Failure {
                    code: format!("{:?}", e.kind),
                    retriable: e.retriable,
                    message: Some(public_tool_diagnostic(&e.message)),
                },
                None => {
                    // Await B's explicit stop/join boundary when installed. Even a
                    // confirmed stop does not resolve whether a write already occurred.
                    let stopped = tokio::time::timeout(
                        std::time::Duration::from_secs(5),
                        tool.cancel_and_wait(ctx, &id),
                    )
                    .await;
                    if matches!(stopped, Ok(Ok(()))) {
                        self.save(&mut s, ctx, "tool_stopped", Some(id.clone()))?;
                        if tool.cancellation_is_durable() {
                            self.finish_call(
                                &mut s,
                                id.clone(),
                                ToolOutcome::Failure {
                                    code: "Cancelled".into(),
                                    retriable: true,
                                    message: None,
                                },
                            );
                            s.state = RunState::Cancelled;
                            self.save(&mut s, ctx, "cancelled", Some(id))?;
                            return Ok(s);
                        }
                    }
                    s.state = RunState::RecoveryRequired;
                    self.save(&mut s, ctx, "recovery_required", Some(id))?;
                    return Ok(s);
                }
            };
            self.finish_call(&mut s, id.clone(), outcome);
            s.state = RunState::Queued;
            self.save(&mut s, ctx, "tool_finished", Some(id))?;
        }
        if s.react.is_some() {
            s.state = RunState::Queued;
            self.save(&mut s, ctx, "batch_completed", None)?;
        } else {
            s.state = RunState::Completed;
            self.save(&mut s, ctx, "completed", None)?;
        }
        Ok(s)
    }
}

// Only bounded public diagnostic text crosses the tool-result boundary. Never
// serialize RuntimeError wholesale (it may grow private fields in the future).
fn public_tool_diagnostic(message: &str) -> String {
    let lower = message.to_ascii_lowercase();
    if [
        "authorization",
        "bearer ",
        "token",
        "password",
        "secret",
        "api_key",
        "api-key",
        "://",
    ]
    .iter()
    .any(|marker| lower.contains(marker))
    {
        return "Tool failed; diagnostic withheld because it may contain credentials.".into();
    }
    message.chars().take(4096).collect()
}

#[cfg(test)]
mod diagnostic_tests {
    use super::*;
    #[test]
    fn public_diagnostics_are_bounded_and_credentials_are_withheld() {
        assert_eq!(
            public_tool_diagnostic("file does not exist"),
            "file does not exist"
        );
        for secret in [
            "Authorization: Basic abc",
            "password=abc",
            "https://user:pass@host",
            "api_key=abc",
        ] {
            assert!(!public_tool_diagnostic(secret).contains("abc"));
        }
        assert_eq!(
            public_tool_diagnostic(&"中".repeat(5000)).chars().count(),
            4096
        );
    }
}
