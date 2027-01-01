//! 在邮箱以外执行意图，异步回调只能向原来的一代、一次尝试投递。
use super::{
    super::session_api::*,
    boundary,
    capacity_pool::CapacityPool,
    context_engine::ContextEngine,
    effect::{Effect, ExecutionTask, Projection, ReplyTask, SendFrame},
    hook_dispatch::BoundPorts,
    loop_event::{LoopEvent, Projected, ProjectionStage, Stage},
    persistence_state,
    round_generator::{ack, RoundGenerator},
    scheduler::Clock,
    session_mailbox::SessionMailbox,
    values::*,
};
use futures::{
    future::{BoxFuture, Shared},
    FutureExt,
};
use std::{
    collections::HashMap,
    hash::{BuildHasher, RandomState},
    panic::AssertUnwindSafe,
    sync::{atomic::Ordering, Arc, Mutex, OnceLock},
    time::Duration,
};
use tokio::sync::watch;
use tokio_util::sync::CancellationToken;

pub(super) fn diagnostic(scope: &Scope, generation: u64, action: &str, details: &str, kind: &str) {
    let message = format!("Observer failed action={action} agentId={} sessionId={} generation={} {details} errorType={kind}",
            scope.agent_id, scope.session_id, generation);
    log::warn!(
        "{}",
        message.replace(
            |c: char| c.is_control() || matches!(c, '\u{2028}' | '\u{2029}'),
            "_"
        )
    );
}

// 观察者不能改变已接收的事实。只记录定位信息，避免将回调载荷写入日志。
pub(super) async fn observe(
    scope: &Scope,
    generation: u64,
    action: &str,
    details: impl FnOnce() -> String,
    callback: impl std::future::Future<Output = ()>,
) {
    if AssertUnwindSafe(callback).catch_unwind().await.is_err() {
        diagnostic(scope, generation, action, &details(), "panic");
    }
}

fn tool_keys(call: &Invocation) -> String {
    format!(
        "groupId={} callId={} attempt={}",
        call.group, call.plan.call_id, call.attempt
    )
}

pub(super) type Prepared = watch::Receiver<Option<Input>>;
type PendingOutput = Arc<Mutex<HashMap<String, (u64, u64, bool)>>>;

pub(super) struct EffectExecutor {
    pub(super) models: CapacityPool,
    pub(super) tools: CapacityPool,
    io: Arc<Ports>,
    observed: Shared<BoxFuture<'static, ()>>,
}
struct Ports {
    ports: Arc<BoundPorts>,
    mailbox: SessionMailbox,
    context: Arc<ContextEngine>,
    generator: RoundGenerator,
    tools: CapacityPool,
    clock: Clock,
    config: Arc<Config>,
    output_calls: PendingOutput,
    closed: CancellationToken,
}

impl EffectExecutor {
    pub(super) fn new(
        ports: Arc<BoundPorts>,
        mailbox: SessionMailbox,
        context: Arc<ContextEngine>,
        clock: Clock,
        config: Arc<Config>,
        models: CapacityPool,
        tools: CapacityPool,
    ) -> Self {
        let generator = RoundGenerator::new(
            ports.clone(),
            clock,
            context.clone(),
            mailbox.clone(),
            models.clone(),
        );
        Self {
            models,
            tools: tools.clone(),
            observed: futures::future::ready(()).boxed().shared(),
            io: Arc::new(Ports {
                ports,
                mailbox,
                context,
                generator,
                tools,
                clock,
                config,
                output_calls: Default::default(),
                closed: CancellationToken::new(),
            }),
        }
    }
    pub(super) fn close(&self, generation: u64) {
        self.io.closed.cancel();
        self.models.release(generation);
        self.tools.release(generation);
    }
    fn pool(&self, p: Permit) -> &CapacityPool {
        match p.resource {
            Resource::Model => &self.models,
            Resource::Tool => &self.tools,
        }
    }
    pub(super) fn execute(&mut self, effect: Effect, prepared: Option<Prepared>) {
        let io = self.io.clone();
        match effect {
            Effect::Reserve(id) => self.pool(id).request(id, io.mailbox.clone()),
            Effect::Evaluate(input, permit, mut reply) => {
                let queued = self.models.reserve_model(permit);
                tokio::spawn(async move {
                    let run = async {
                        let lease = queued.await;
                        let answer = io.generator.evaluate(input, permit).await;
                        if answer.is_ok() {
                            lease.complete();
                        }
                        answer
                    };
                    tokio::select! {
                        biased;
                        _ = io.closed.cancelled() => {},
                        _ = reply.closed() => {},
                        answer = run => { let _ = reply.send(answer); }
                    }
                });
            }
            Effect::Fence(id, until) => self.pool(id).fence(id, until),
            Effect::Cancel(id, reason) => {
                if self.pool(id).cancel(id, reason) && id.resource == Resource::Tool {
                    io.mailbox.post(LoopEvent::Withdrawn(id));
                }
            }
            Effect::Accepted(call, key) => {
                let observer = io.ports.executors[&call.strategy.executor].clone();
                let previous = self.observed.clone();
                let task = tokio::spawn(async move {
                    previous.await;
                    observe(
                        &call.identity.scope,
                        call.identity.generation,
                        "toolCompletion",
                        || {
                            format!(
                                "executor={} {} version={}",
                                call.strategy.executor,
                                tool_keys(&call),
                                key.version
                            )
                        },
                        observer.legacy.accepted(
                            &key.group,
                            &key.call_id,
                            key.attempt,
                            key.version,
                        ),
                    )
                    .await;
                });
                self.observed = async move {
                    let _ = task.await;
                }
                .boxed()
                .shared();
            }
            Effect::Transmit(frame, until) => io.transmit(frame, until),
            Effect::WithdrawOutput(target) => {
                let mut calls = io.output_calls.lock().unwrap_or_else(|e| e.into_inner());
                if calls
                    .get(&target)
                    .is_some_and(|(_, _, invoking)| !*invoking)
                {
                    calls.remove(&target);
                }
            }
            other => {
                let observe = matches!(
                    other,
                    Effect::ReleaseGroup(_)
                        | Effect::Prepare(..)
                        | Effect::Execute(..)
                        | Effect::Generate(..)
                        | Effect::Reply(_)
                )
                .then(|| self.observed.clone());
                let notify = matches!(
                    other,
                    Effect::Reply(_)
                        | Effect::End(..)
                        | Effect::ModelFault(..)
                        | Effect::ReleaseGroup(_)
                        | Effect::RevokeProjection(_)
                        | Effect::ToolFault(..)
                ) || matches!(
                    &other,
                    Effect::Finalize(_, _, completion, _) if completion.kind == "INTERRUPTED"
                );
                tokio::spawn(async move {
                    let run = async {
                        if let Some(barrier) = observe {
                            barrier.await;
                        }
                        io.run(other, prepared).await;
                    };
                    if notify {
                        run.await;
                    } else {
                        tokio::select! {
                            biased;
                            _ = io.closed.cancelled() => {},
                            _ = run => {},
                        }
                    }
                });
            }
        }
    }
}

async fn guarded<T>(future: impl std::future::Future<Output = PortResult<T>>) -> PortResult<T> {
    AssertUnwindSafe(future)
        .catch_unwind()
        .await
        .unwrap_or_else(|_| Err(PortError::invalid("port failed")))
}

impl Ports {
    async fn run(&self, effect: Effect, prepared: Option<Prepared>) {
        match effect {
            Effect::Match(input, name) => self.generator.match_input(input, name).await,
            Effect::Generate(input, p, authority) => {
                self.generator.generate(input, p, authority).await
            }
            Effect::Prepare(view, authority) => self.prepare(view, authority, prepared).await,
            Effect::ModelFault(input, attempt, reason) => {
                observe(
                    &input.view.scope,
                    input.view.generation,
                    "modelFault",
                    || format!("epoch={} attempt={attempt}", input.view.epoch),
                    self.ports.hooks.on_model_exception(
                        boundary::input(&input, self.clock.now()),
                        attempt,
                        reason,
                    ),
                )
                .await;
            }
            Effect::ToolFault(call, evidence, reason) => {
                observe(
                    &call.identity.scope,
                    call.identity.generation,
                    "toolFault",
                    || tool_keys(&call),
                    self.ports.executors[&call.strategy.executor].on_tool_exception(
                        &call,
                        &boundary::execution(&call, self.clock.now()),
                        evidence,
                        &reason,
                    ),
                )
                .await;
            }
            Effect::Fallback(frozen, reason, authority) => {
                let epoch = frozen.view.epoch;
                let result = guarded(self.ports.hooks.failure(
                    frozen.view.clone(),
                    frozen.items.clone(),
                    reason,
                    authority.live(self.clock),
                ))
                .await;
                self.finish(epoch, Stage::Fallback, result);
            }
            Effect::Finalize(frozen, answer, completion, authority) => {
                let notification = completion.kind == "INTERRUPTED";
                let result = guarded(self.ports.hooks.after_round(
                    boundary::input(&frozen, self.clock.now()),
                    answer,
                    completion,
                    authority.live(self.clock),
                ))
                .await;
                if !notification {
                    self.finish(frozen.view.epoch, Stage::Finalize, result);
                }
            }
            Effect::Execute(task) => self.tool(task).await,
            Effect::Project(task) => self.project(task).await,
            Effect::Confirm(event) => self.confirm(event),
            Effect::RevokeProjection(task) => {
                let exec = boundary::execution(&task.call, self.clock.now());
                let port = &self.ports.executors[&task.call.strategy.executor];
                if std::panic::catch_unwind(AssertUnwindSafe(|| port.revoke(&task, exec))).is_err()
                {
                    log::warn!("撤销工具投影失败，编号 {}", task.id);
                }
            }
            Effect::ReleaseGroup(id) => {
                for adapter in &self.ports.adapters {
                    if std::panic::catch_unwind(AssertUnwindSafe(|| adapter.release_group(&id)))
                        .is_err()
                    {
                        log::warn!("释放工具组失败");
                    }
                }
            }
            Effect::Reply(task) => self.reply(task).await,
            Effect::End(view, reason) => {
                let _ = self.ports.raw.output.end(&view, &reason).await;
            }
            Effect::Archive(task) => {
                let Some(port) = &self.context.archive else {
                    return;
                };
                let result = tokio::select! {
                    biased;
                    _ = task.authority.revoked.cancelled() => return,
                    result = task.prepare(port.as_ref(),self.clock) => result,
                };
                if task.authority.valid(self.clock.now()) {
                    self.mailbox.post(LoopEvent::Archived(task.key, result));
                }
            }
            Effect::Persist(write, sealed) => {
                let commit = write.commit_id.clone();
                let revision = write.revision;
                let persisted = persistence_state::persist(
                    self.context.port.clone(),
                    write,
                    &self.config,
                    sealed,
                );
                let confirmed = AssertUnwindSafe(persisted)
                    .catch_unwind()
                    .await
                    .unwrap_or(false);
                self.mailbox
                    .post(LoopEvent::Persisted(commit, revision, confirmed));
            }
            _ => unreachable!("同步意图由邮箱所有者处理"),
        }
    }
    fn finish(&self, epoch: u64, stage: Stage, result: PortResult<Answer>) {
        self.mailbox.post(match result {
            Ok(a) => LoopEvent::Finished(epoch, a),
            Err(e) => LoopEvent::Failed(epoch, stage, e),
        });
    }
    async fn prepare(
        &self,
        view: Arc<View>,
        authority: Arc<Authority>,
        prepared: Option<Prepared>,
    ) {
        let mut view = (*view).clone();
        let mut effective = Attributes::new();
        if let Some(mut pending) = prepared {
            let Ok(value) = pending.wait_for(Option::is_some).await else {
                return;
            };
            if let Some(input) = value.as_ref() {
                for (key, value) in &input.attributes {
                    if Input::editable_attribute(key) || Input::routing_attribute(key) {
                        effective.insert(key.clone(), value.clone());
                    }
                }
                effective.insert("query".into(), input.text.clone());
                view.environment.extend(effective.clone());
            }
        }
        if !authority.valid(self.clock.now()) {
            return;
        }
        let budget = Duration::from_nanos(authority.until.saturating_sub(self.clock.now()));
        let result = guarded(self.ports.hooks.before_round(
            view.clone(),
            budget,
            authority.live(self.clock),
        ))
        .await;
        let event = match result {
            Ok(v) if boundary::same_view(&view, &v) => {
                LoopEvent::Prepared(v.epoch, v.revision, v.environment, effective)
            }
            Ok(_) => LoopEvent::Failed(
                view.epoch,
                Stage::Prepare,
                PortError::invalid("changed round identity"),
            ),
            Err(e) => LoopEvent::Failed(view.epoch, Stage::Prepare, e),
        };
        self.mailbox.post(event);
    }

    async fn tool(&self, task: ExecutionTask) {
        let permit = task.permit;
        let call = task.call;
        let pool = self.tools.clone();
        let clock = self.clock;
        if !pool.valid(permit, clock.now()) {
            return;
        }
        let port = &self.ports.executors[&call.strategy.executor];
        let mut exec = boundary::execution(&call, clock.now());
        let live = Live(Arc::new(move || pool.valid(permit, clock.now())));
        let result = guarded(port.before_tool_call(&call, &exec, live.clone())).await;
        if !live.active() {
            return;
        }
        match result {
            Ok(PreparedCall::Local(r))
                if r.evidence == SendEvidence::NotSent
                    && !r.retryable
                    && matches!(r.kind, ReportKind::Completed | ReportKind::Failed) =>
            {
                self.tools.stopped(permit);
                let local = Report {
                    prepared_text: r.prepared_text,
                    evidence: r.evidence,
                    ..Report::new(r.kind, format!("local/{}", exec.attempt), r.payload_json)
                };
                post_report(&self.mailbox, &call, local);
                return;
            }
            Ok(PreparedCall::Execute(next)) if next.call_id == exec.call.call_id => {
                exec.call = next
            }
            error => {
                self.tools.stopped(permit);
                let body = match error {
                    Err(PortError::ToolRejected(payload)) => payload,
                    _ => r#"{"reason":"before tool failed"}"#.into(),
                };
                post_report(
                    &self.mailbox,
                    &call,
                    tool_error(SendEvidence::NotSent, body),
                );
                return;
            }
        }
        exec.remaining = boundary::remaining(call.deadline, clock.now());
        if !self.tools.take(permit, clock.now()) {
            return;
        }
        task.authority.started.store(true, Ordering::Release);
        let target = call.clone();
        let mailbox = self.mailbox.clone();
        let bound = BoundCall(Arc::new(move |mut report| {
            let id = report.delivery_id.clone();
            if !boundary::valid_report(&report) {
                return Receipt::new(id, "REJECTED", "invalid report", 0);
            }
            report.delivery_id = DeliveryKey::from_wire(&id);
            ack(&id, post_report(&mailbox, &target, report))
        }));
        match std::panic::catch_unwind(AssertUnwindSafe(|| port.legacy.execute(exec, bound))) {
            Ok(handle) => self.tools.bind(permit, handle),
            Err(_) => {
                self.tools.unconfirmed(permit);
                post_report(
                    &self.mailbox,
                    &call,
                    tool_error(
                        SendEvidence::Unknown,
                        r#"{"reason":"execution unknown"}"#.into(),
                    ),
                );
            }
        }
    }
    async fn project(&self, task: Arc<Projection>) {
        let live = task.authority.live(self.clock);
        if !live.active() {
            return;
        }
        let port = &self.ports.executors[&task.call.strategy.executor];
        let fact = &task.fact;
        if task.exception {
            let execution = boundary::execution(&task.call, self.clock.now());
            observe(
                &task.call.identity.scope,
                task.call.identity.generation,
                "toolTransport",
                || tool_keys(&task.call),
                port.on_tool_exception(&task.call, &execution, fact.evidence, "TRANSPORT"),
            )
            .await;
            if !live.active() {
                return;
            }
        }
        let execution = boundary::execution(&task.call, self.clock.now());
        let projected =
            guarded(port.after_tool_call(&task, &execution, fact.clone(), live.clone())).await;
        if !live.active() {
            return;
        }
        let (result, actions) = match projected {
            Ok((r, actions))
                if actions.keys().all(|key| !key.trim().is_empty())
                    && boundary::valid_report(&r)
                    && r.evidence == fact.evidence
                    && r.delivery_id == fact.delivery_id
                    && r.version == fact.version
                    && (r.kind == fact.kind
                        || r.kind == ReportKind::ForceFinish
                            && fact.kind != ReportKind::Working) =>
            {
                (
                    Some(Report {
                        receipt_id: fact.receipt_id.clone(),
                        answerable: fact.answerable,
                        retryable: false,
                        ..r
                    }),
                    actions,
                )
            }
            _ => (None, Default::default()),
        };
        self.mailbox.post(LoopEvent::Projected(Projected {
            stage: ProjectionStage::Projecting,
            task,
            result,
            actions,
        }));
    }
    fn confirm(&self, mut event: Projected) {
        let task = &event.task;
        if !task.authority.valid(self.clock.now()) {
            return;
        }
        let port = &self.ports.executors[&task.call.strategy.executor];
        let exec = boundary::execution(&task.call, self.clock.now());
        let actions = std::mem::take(&mut event.actions);
        if !matches!(
            std::panic::catch_unwind(AssertUnwindSafe(|| port.confirm(
                task,
                exec,
                actions,
                task.authority.live(self.clock)
            ))),
            Ok(Ok(()))
        ) {
            event.result = None;
        }
        event.stage = ProjectionStage::Confirming;
        self.mailbox.post(LoopEvent::Projected(event));
    }
    async fn reply(&self, task: ReplyTask) {
        let Some(port) = &self.ports.raw.replies else {
            return;
        };
        let payload_json = serde_json::json!({
            "facts": task.facts,
            "delivered": task.delivered,
            "revision": task.revision,
            "replyFactCount": task.reply_fact_count,
        })
        .to_string();
        let reply = Reply {
            target: task.target.clone(),
            receipt_id: task.receipt.clone(),
            kind: task.kind,
            reason: task.reason,
            payload_json,
        };
        let status = guarded(port.reply(reply))
            .await
            .ok()
            .filter(|r| r.id == task.receipt)
            .map(|r| r.status)
            .unwrap_or_else(|| "UNKNOWN".into());
        self.mailbox.post(LoopEvent::ReplyAck {
            target: task.target,
            receipt: task.receipt,
            status,
            ticket: task.ticket,
        });
    }

    fn transmit(self: Arc<Self>, frame: SendFrame, until: Time) {
        let target = frame.view.output_target.clone();
        let key = (frame.view.epoch, frame.seq);
        {
            let mut calls = self.output_calls.lock().unwrap_or_else(|e| e.into_inner());
            if calls.contains_key(&target) {
                self.mailbox
                    .post(LoopEvent::Sent(target, key.0, key.1, "NOT_SENT".into()));
                return;
            }
            calls.insert(target.clone(), (key.0, key.1, false));
        }
        tokio::spawn(async move {
            {
                let mut calls = self.output_calls.lock().unwrap_or_else(|e| e.into_inner());
                if calls.get(&target) != Some(&(key.0, key.1, false)) {
                    return;
                }
                if self.clock.now() >= until {
                    calls.remove(&target);
                    return;
                }
                calls.insert(target.clone(), (key.0, key.1, true));
            }
            let send = async {
                if let Some(completion) = frame.completion {
                    self.ports
                        .raw
                        .output
                        .seal(&frame.view, frame.seq - 1, &completion)
                        .await
                } else {
                    self.ports
                        .raw
                        .output
                        .send(&frame.view, frame.seq, frame.text)
                        .await
                }
            };
            // Rust 异步函数第一次轮询才会进入端口。同步部分返回之前不能让下一块超车。
            let mut send = Box::pin(guarded(send));
            let mut started = false;
            let dispatch = std::future::poll_fn(|cx| {
                let poll = std::future::Future::poll(send.as_mut(), cx);
                if !started {
                    started = true;
                    self.output_calls
                        .lock()
                        .unwrap_or_else(|e| e.into_inner())
                        .remove(&target);
                }
                poll
            });
            let status = tokio::select! {
                result = dispatch => result.map(|r| r.status).unwrap_or_else(|_| "UNKNOWN".into()),
                _ = self.clock.until(Some(until)) => "UNKNOWN".into(),
                _ = self.closed.cancelled() => return,
            };
            self.mailbox
                .post(LoopEvent::Sent(target, key.0, key.1, status));
        });
    }
}
fn tool_error(evidence: SendEvidence, payload: String) -> Report {
    Report {
        evidence,
        answerable: false,
        ..Report::new(ReportKind::AttemptFailed, "attempt-error", payload)
    }
}

fn post_report(mailbox: &SessionMailbox, call: &Arc<Invocation>, report: Report) -> bool {
    // 证据只在进程内用于区分重复与冲突。对各字段分别编码，避免拼接歧义和保留正文。
    static HASHERS: OnceLock<[RandomState; 4]> = OnceLock::new();
    let keys = HASHERS.get_or_init(|| std::array::from_fn(|_| RandomState::new()));
    let digest = std::array::from_fn(|i| keys[i].hash_one(&report));
    mailbox.post(LoopEvent::Reported(call.clone(), report, digest))
}
