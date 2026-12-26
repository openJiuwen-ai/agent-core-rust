//! 每代仅一个邮箱任务可进入 step。按到达时间处理输入，异步结果携带原来的代和轮次。
use super::{
    super::session_api::*,
    call_state::CallState,
    commit_draft::{self, CommitDraft, Conflict},
    context_engine::ContextEngine,
    deadline_index::{Entry, Kind},
    delegation_state::DelegationState,
    effect::{Diagnostics, Effect, ExecutionTask, Projection, ReplyTask, SendFrame, Step, Trace},
    loop_event::{Envelope, LoopEvent, Projected, Stage},
    merge_window::{MergeWindow, Missing},
    output_buffer::Acknowledgement,
    pending_input::PendingInput,
    preemption::{self, Disposition},
    received_input::ReceivedInput,
    round_state::{Phase, RoundState},
    session_state::SessionState,
    settlement::{self, Action, Release},
    tool_group::ToolGroup,
    tool_policy::{self, Decision},
    values::*,
};
use indexmap::IndexMap;
use serde_json::json;
use std::sync::{atomic::Ordering, Arc};
use tokio_util::sync::CancellationToken;

struct StreamWaiter {
    id: String,
    // 只有端侧控制器能附带逐轮窗口，普通 SessionApi 输入使用定义中的策略。
    window: Option<(u64, u64)>,
    done: tokio::sync::oneshot::Sender<PortResult<()>>,
    result: PortResult<()>,
}

pub(super) struct AsyncReactLoop {
    pub(super) state: SessionState,
    context: Arc<ContextEngine>,
    effects: Vec<Effect>,
    diagnostics: Diagnostics,
    stream_waiters: Vec<StreamWaiter>,
    now: Time,
    seq: u64,
}

impl AsyncReactLoop {
    pub(super) fn new(state: SessionState, context: Arc<ContextEngine>, observed: bool) -> Self {
        Self {
            diagnostics: Diagnostics::new(&state.identity, observed),
            state,
            context,
            effects: vec![],
            stream_waiters: Vec::new(),
            now: 0,
            seq: 0,
        }
    }
    pub(super) fn step(&mut self, envelope: Envelope) -> Step {
        self.diagnostics.receive(envelope.seq, envelope.at);
        self.now = envelope.at;
        self.seq = envelope.seq;
        let reported = if self.diagnostics.enabled() && self.state.window.is_some() {
            let call = match &envelope.event {
                LoopEvent::Reported(call, ..) => Some(call),
                LoopEvent::Projected(event) => Some(&event.task.call),
                _ => None,
            };
            call.and_then(|invocation| self.state.calls.get(&invocation.plan.call_id))
                .map(|call| {
                    (
                        call.plan.call_id.clone(),
                        call.pending.as_ref().map(|d| d.key.clone()),
                    )
                })
        } else {
            None
        };
        self.apply_event(envelope.event);
        if !self.state.closed && self.state.deadlines.next().is_none_or(|due| due > self.now) {
            self.settle();
            if let Some((id, previous)) = reported {
                self.observe_hold(&id, previous);
            }
            self.dispatch_eligible();
            self.drive();
        }
        if !self.state.closed {
            if let Some(r) = &self.state.active {
                self.state
                    .deadlines
                    .set(Kind::Round, "active", r.stage_deadline);
            }
            self.send_next();
            self.lifecycle();
            self.complete_streams();
        }
        let s = &self.state;
        let runnable = !s.closed
            && (s.output.runnable()
                || s.calls.values().any(|c| self.eligible(c))
                || s.active.is_none() && s.inputs.select_next().is_some());
        Step {
            effects: std::mem::take(&mut self.effects),
            deadline: s.deadlines.next(),
            runnable,
            closed: s.closed,
        }
    }

    fn complete_streams(&mut self) {
        for index in (0..self.stream_waiters.len()).rev() {
            let waiter = &self.stream_waiters[index];
            if !waiter.done.is_closed() && self.state.turn_pending(&waiter.id) {
                continue;
            }
            let waiter = self.stream_waiters.swap_remove(index);
            if !self.state.closed {
                let _ = waiter.done.send(waiter.result);
            }
        }
    }
    fn stream_failure(&mut self, id: Option<&String>, reason: &str) {
        if let Some(waiter) = self
            .stream_waiters
            .iter_mut()
            .find(|w| Some(&w.id) == id && w.result.is_ok())
        {
            waiter.result = Err(PortError::invalid(reason));
        }
    }
    fn cancel_turn(&mut self, id: &str, reason: &str) {
        let active = self
            .state
            .active
            .as_ref()
            .is_some_and(|r| SessionState::owns_turn(&r.view, id));
        if active {
            self.with_active(|this, r| this.interrupt(r, reason, false));
        } else if let Some(pending) = self.state.inputs.user(id).cloned() {
            self.end_waiting(&pending, "CANCELLED", reason);
        }
        let members = self
            .state
            .groups
            .values()
            .filter(|g| {
                g.input_attributes
                    .get("inputId")
                    .is_some_and(|owner| owner == id)
            })
            .flat_map(|g| g.members.clone())
            .collect::<Vec<_>>();
        for member in members {
            self.close_answer(&member);
            if self.state.calls[&member].blocks_dispatch() {
                self.cancel_call(&member, reason, None);
            }
        }
    }

    fn apply_event(&mut self, event: LoopEvent) {
        use LoopEvent::*;
        match event {
            Tick => {
                if let Some(entry) = self.state.deadlines.due(self.now) {
                    self.expire(entry)
                }
            }
            Advance => {}
            Drain => {
                self.state.draining = true;
                self.state.deadlines.set(
                    Kind::Drain,
                    "drain",
                    after(self.now, self.state.config.lifecycle.drain_ms),
                );
            }
            Release(reason) => self.close(&reason),
            Input(input, done) => {
                if let Some(done) = done {
                    let window = input
                        .attributes
                        .get("host.mergeWaitMs")
                        .and_then(|ms| ms.parse().ok())
                        .map(|wait| {
                            let extend = input
                                .attributes
                                .get("host.mergeExtendMs")
                                .and_then(|ms| ms.parse().ok())
                                .unwrap_or(0);
                            (wait, extend)
                        });
                    self.stream_waiters.push(StreamWaiter {
                        window,
                        id: input.input_id.clone(),
                        done,
                        result: Ok(()),
                    });
                }
                self.arrival(input)
            }
            CancelTurn(id, reason) => self.cancel_turn(&id, &reason),
            Cancel(req, target, reason) => {
                let applied = self.cancel(&target, &reason);
                let receipt = if applied {
                    Receipt::applied(target.id(), self.state.identity.generation)
                } else {
                    Receipt::new(
                        target.id(),
                        "REJECTED",
                        "unknown or completed target",
                        self.state.identity.generation,
                    )
                };
                self.effects.push(Effect::Cancelled(
                    req,
                    if applied {
                        Receipt { reason, ..receipt }
                    } else {
                        receipt
                    },
                ));
            }
            Refreshed(catalog) => {
                if catalog.revision > self.state.catalog.revision {
                    self.state.catalog = catalog;
                }
            }
            Queued(permit, limit) => {
                if let Some(r) = self
                    .state
                    .active
                    .as_ref()
                    .filter(|r| r.permit == Some(permit))
                {
                    self.diagnostics
                        .record(&mut self.effects, "CAPACITY_WAIT", || {
                            Trace::round(r, "MODEL")
                                .facts(json!({"permit": permit.number, "limit": limit}))
                        });
                }
            }
            Capacity(p) => self.capacity(p),
            Withdrawn(p) => {
                if let Some(c) = self.state.calls.values_mut().find(|c| c.permit == Some(p)) {
                    c.permit = None;
                    let id = c.plan.call_id.clone();
                    if !c.terminal() {
                        self.terminal(&id);
                    }
                }
            }
            Stopped(p) => {
                if let Some(c) = self.state.calls.values_mut().find(|c| c.permit == Some(p)) {
                    c.stopped = true;
                    self.diagnostics
                        .record(&mut self.effects, "TOOL_STOPPED", || {
                            Trace::call(c, &c.plan.name)
                                .facts(json!({"attempt": c.attempt, "permit": p.number}))
                        });
                }
            }
            Reported(call, report, digest) => self.record(call, report, digest),
            Projected(projection) => self.projected(projection),
            Sent(target, epoch, seq, status) => self.on_sent(&target, epoch, seq, status),
            Persisted(commit, revision, confirmed) => {
                self.on_persisted(&commit, revision, confirmed)
            }
            ReplyAck {
                target,
                receipt,
                status,
                ticket,
            } => self.reply_ack(&target, &receipt, &status, ticket),
            other => self.with_active(|this, r| this.round_event(r, other)),
        }
    }

    // 临时取出活动轮，避免对状态和所属轮次的别名可变借用。只有未结束的轮次才重新挂回。
    fn with_active(&mut self, run: impl FnOnce(&mut Self, &mut RoundState)) {
        let Some(mut r) = self.state.active.take() else {
            return;
        };
        run(self, &mut r);
        if r.phase != Phase::Ended {
            self.state.active = Some(r);
        }
    }
    fn round_event(&mut self, r: &mut RoundState, event: LoopEvent) {
        use LoopEvent::*;
        let epoch = r.view.epoch;
        match event {
            Prepared(e, rev, mut env)
                if e == epoch && r.phase == Phase::Preparing && !r.prepared =>
            {
                if rev != r.view.revision {
                    self.failure(r, "PREPARE_FAILED", true);
                    return;
                }
                for key in [
                    "groupId",
                    "inputId",
                    "answeringTools",
                    "persist.environment.writer",
                    "requestWire",
                ] {
                    if let Some(value) = r.view.environment.get(key) {
                        env.insert(key.into(), value.clone());
                    }
                }
                Arc::make_mut(&mut r.view).environment = env;
                r.prepared = true;
            }
            Frame(e, f) if e == epoch && r.phase == Phase::Running => self.frame(r, f),
            Candidate(e, name, result) if e == epoch => self.candidate_result(r, name, result),
            Finished(e, answer) if e == epoch && r.phase == Phase::Finalizing => {
                self.commit_round(r, answer, false)
            }
            Failed(e, stage, error) if e == epoch => {
                let current = match r.phase {
                    Phase::Preparing => !r.prepared && stage == Stage::Prepare,
                    Phase::Running => stage == Stage::Model,
                    Phase::Finalizing if r.fallback_reason.is_some() => stage == Stage::Fallback,
                    Phase::Finalizing => stage == Stage::Finalize,
                    _ => false,
                };
                if !current {
                    return;
                }
                if let PortError::RoundStop { safe, .. } = error {
                    self.deny(r, safe);
                    return;
                }
                let retryable = matches!(
                    error,
                    PortError::Failure {
                        retryable: true,
                        ..
                    }
                );
                self.stage_failure(r, retryable);
            }
            _ => {}
        }
    }

    fn arrival(&mut self, input: Input) {
        if input.reply_to.as_ref().is_some_and(|k| {
            self.state.delegations.contains_key(k) || self.state.retired_targets.contains(k)
        }) {
            self.respond(&input.input_id, "REJECTED", "duplicate reply target");
            return;
        }
        let active = self
            .state
            .active
            .as_ref()
            .map_or("", |r| r.input.key.as_str());
        if let Some(old) = self.state.inputs.waiting_retry(active).cloned() {
            self.end_waiting(&old, "CANCELLED", "PREEMPTED");
        }
        let deadline = after(
            self.now,
            input.remaining.as_millis().clamp(1, u64::MAX as u128) as u64,
        );
        let arrival = ReceivedInput {
            event: input,
            seq: self.seq,
            deadline,
            answering_tools: self
                .state
                .active
                .as_ref()
                .is_some_and(|r| !r.user() && r.frozen.is_some()),
            awaiting_tool_answer: self.awaiting_tool_answer(),
        };
        self.diagnostics
            .record(&mut self.effects, "INPUT", || Trace {
                origin: &arrival.event.input_id,
                ..Trace::default().facts(json!({
                    "text": arrival.event.text,
                    "answeringTools": arrival.answering_tools,
                    "reply": arrival.event.reply_to.as_deref().unwrap_or_default(),
                    "revision": self.state.snapshot.revision,
                    "activeEpoch": self.state.active.as_ref().map_or(0, |r| r.view.epoch)
                }))
            });
        if let Some(target) = &arrival.event.reply_to {
            let receipt = format!("{}/reply", self.state.identity.key(self.seq));
            self.state.delegations.insert(
                target.clone(),
                DelegationState::new(&arrival, target.clone(), receipt),
            );
            self.state.deadlines.set(Kind::Delegation, target, deadline);
        }
        self.effects
            .push(Effect::Invoke(arrival.event.input_id.clone()));
        let key = self.state.inputs.add_user(arrival);
        self.state.deadlines.set(Kind::Input, &key, deadline);
    }
    fn awaiting_tool_answer(&self) -> bool {
        self.state.snapshot.history.last().is_some_and(|m| {
            m.role == "A"
                && m.content.trim().is_empty()
                && m.calls
                    .iter()
                    .filter_map(|p| self.state.calls.get(&p.call_id))
                    .any(|c| {
                        c.sent
                            && !c.working
                            && !c.answer_closed
                            && !c.terminal()
                            && c.strategy
                                .as_ref()
                                .is_some_and(|p| p.policy.execution_class == ExecutionClass::Short)
                    })
        })
    }
    fn respond(&mut self, id: &str, status: &str, reason: &str) {
        self.effects.push(Effect::Response(Receipt::new(
            id,
            status,
            reason,
            self.state.snapshot.revision,
        )));
    }
    fn cancel(&mut self, target: &Target, reason: &str) -> bool {
        match target {
            Target::Delegation(id) => {
                let Some(t) = self
                    .state
                    .delegations
                    .values()
                    .find(|d| d.input == *id && !d.sealed())
                    .map(|d| d.target.clone())
                else {
                    return false;
                };
                self.seal(&t, "CANCELLED", reason, "CANCELLED");
            }
            Target::Call(id) => {
                if !self
                    .state
                    .calls
                    .get(id)
                    .is_some_and(CallState::blocks_dispatch)
                {
                    return false;
                }
                self.cancel_call(id, reason, None);
            }
            Target::Input(id) => {
                if self
                    .state
                    .active
                    .as_ref()
                    .is_some_and(|r| r.user() && r.view.origin_id == *id)
                {
                    self.with_active(|this, r| this.interrupt(r, reason, false));
                } else if let Some(pending) = self.state.inputs.user(id).cloned() {
                    self.end_waiting(&pending, "CANCELLED", reason);
                } else {
                    return false;
                }
            }
        }
        true
    }
    fn capacity(&mut self, p: Permit) {
        if let Some(r) = &mut self.state.active {
            if r.permit == Some(p) {
                if r.phase == Phase::WaitModel {
                    self.diagnostics
                        .record(&mut self.effects, "CAPACITY_GRANTED", || {
                            Trace::round(r, "MODEL").facts(json!({"permit": p.number}))
                        });
                    r.granted = true;
                }
                return;
            }
        }
        if let Some(c) = self.state.calls.values_mut().find(|c| c.permit == Some(p)) {
            if c.phase == CallPhase::WaitCapacity {
                c.granted = true;
            }
        } else {
            self.effects.push(Effect::Cancel(p, "stale".into()));
        }
    }
    fn remove_input(&mut self, input: &PendingInput) {
        self.state.deadlines.remove(Kind::Input, &input.key);
        self.state
            .deadlines
            .remove(input.retry_kind(), &input.retry_key());
        self.state.inputs.remove(&input.key);
    }
    fn discard_batch(&mut self, input: &PendingInput) {
        for id in input.members() {
            if let Some(c) = self.state.calls.get_mut(id) {
                c.pending = c.following.take();
            }
        }
    }
    fn end_waiting(&mut self, input: &PendingInput, status: &str, reason: &str) {
        if let Some(target) = &input.reply {
            self.seal(
                target,
                if status == "CANCELLED" {
                    "CANCELLED"
                } else {
                    "FAILED"
                },
                reason,
                status,
            );
            return;
        }
        self.remove_input(input);
        if let Some(user) = input.user() {
            self.respond(&user.event.input_id, status, reason);
        }
    }
    fn controller_window(&self, group: &ToolGroup) -> Option<(u64, u64)> {
        let id = group.input_attributes.get("inputId")?;
        self.stream_waiters.iter().find(|w| w.id == *id)?.window
    }

    fn original_attributes(&self, input: &PendingInput) -> Attributes {
        if let Some(user) = input.user() {
            let mut attrs = user.event.attributes.clone();
            attrs.insert("inputId".into(), user.event.input_id.clone());
            return attrs;
        }
        // 合并后的本地工具回合归最新前台输入。常规 SDK 仍按原始首个回执路由。
        if !self.stream_waiters.is_empty() {
            let owner = input
                .members()
                .iter()
                .filter_map(|id| self.state.calls.get(id))
                .filter(|call| call.pending.is_some())
                .map(|call| &self.state.groups[&call.group])
                .filter(|group| self.controller_window(group).is_some())
                .max_by_key(|group| group.turn);
            if let Some(group) = owner {
                return group.input_attributes.clone();
            }
        }
        input
            .members()
            .iter()
            .filter_map(|id| self.state.calls.get(id))
            .find(|c| c.pending.is_some())
            .map(|c| self.state.groups[&c.group].input_attributes.clone())
            .unwrap_or_default()
    }
    fn view(
        &self,
        input: &PendingInput,
        epoch: u64,
        segment: u64,
        environment: Attributes,
    ) -> View {
        let s = &self.state;
        View {
            scope: s.identity.scope.clone(),
            generation: s.identity.generation,
            epoch,
            revision: s.snapshot.revision,
            definition_version: s.config.version,
            catalog_revision: s.catalog.revision,
            source: if input.user().is_some() { "U" } else { "T" }.into(),
            origin_id: input
                .user()
                .map_or_else(|| input.key.clone(), |u| u.event.input_id.clone()),
            output_target: input
                .reply
                .clone()
                .unwrap_or_else(|| s.identity.scope.session_id.clone()),
            segment_seq: segment,
            history: s.snapshot.history.clone(),
            environment,
        }
    }
    fn drive(&mut self) {
        self.with_active(|this, r| this.challenge(r));
        if self.state.active.is_some() {
            self.with_active(|this, r| this.continue_round(r));
            return;
        }
        let Some(mut input) = self.state.inputs.select_next().cloned() else {
            return;
        };
        if input.deadline <= self.now {
            self.expire_input(&input.key);
            return;
        }
        self.state.deadlines.remove(Kind::Input, &input.key);
        input.deadline = input
            .deadline
            .min(after(self.now, self.state.config.round_ms));
        self.state.inputs.get_mut(&input.key).unwrap().deadline = input.deadline;
        let mut env = self.state.snapshot.environment.clone();
        for (k, v) in &self.state.snapshot.references {
            env.insert(format!("reference.{k}"), v.clone());
        }
        env.extend(self.original_attributes(&input));
        if let Some(user) = input.user() {
            env.insert("answeringTools".into(), user.answering_tools.to_string());
            env.remove("annotateInterrupt");
            env.insert(
                "awaitingToolAnswer".into(),
                (user.awaiting_tool_answer && !self.state.config.interrupt_prefix.is_empty())
                    .to_string(),
            );
            if input.attempt == 0 {
                self.state.iterations = 0;
                self.state.limit_reported = false;
                let mut receipt = Receipt::new(
                    &user.event.input_id,
                    "ADMITTED",
                    "",
                    self.state.snapshot.revision,
                );
                receipt.answering_tools = Some(user.answering_tools);
                self.effects.push(Effect::Response(receipt));
            }
        }
        self.state.epoch += 1;
        self.state.segment += 1;
        let commit = self.state.identity.key(self.state.epoch);
        env.insert("groupId".into(), commit.clone());
        env.insert("attempt".into(), input.attempt.to_string());
        env.insert("iteration".into(), (self.state.iterations + 1).to_string());
        if let Some(writer) = self
            .state
            .snapshot
            .environment
            .get("persist.environment.writer")
        {
            env.insert("persist.environment.writer".into(), writer.clone());
        }
        let view = self.view(&input, self.state.epoch, self.state.segment, env);
        let until = input
            .deadline
            .min(after(self.now, self.state.config.prepare_ms));
        let mut round = RoundState::new(view, input, self.state.catalog.clone(), commit, until);
        self.diagnostics.record(&mut self.effects, "SELECT", || {
            Trace::round(&round, format!("attempt={}", round.input.attempt))
        });
        if self.exhausted(&mut round) {
            return;
        }
        self.effects
            .push(Effect::Prepare(round.view.clone(), round.authority.clone()));
        self.state.active = Some(round);
        self.with_active(|this, r| this.challenge(r));
    }
    fn continue_round(&mut self, r: &mut RoundState) {
        if r.phase == Phase::Preparing && r.prepared {
            if r.safe_answer.is_some() || self.prepared_batch(r) {
                self.freeze(r);
            } else if !self.exhausted(r) {
                r.phase = Phase::WaitModel;
                let p = self.state.reserve(Resource::Model);
                r.permit = Some(p);
                r.stage_deadline = r
                    .input
                    .deadline
                    .min(after(self.now, self.state.config.capacity_ms));
                self.effects.push(Effect::Reserve(p));
            }
        } else if r.phase == Phase::WaitModel && r.granted {
            self.freeze(r);
        }
    }
    fn exhausted(&mut self, r: &mut RoundState) -> bool {
        if self.state.iterations < self.state.config.max_iterations || self.prepared_batch(r) {
            return false;
        }
        self.fail(r, "FAILED", "ITERATION_LIMIT");
        self.state.limit_reported = true;
        true
    }
    fn prepared_batch(&self, r: &RoundState) -> bool {
        !r.user()
            && r.input.members().iter().all(|id| {
                self.state.calls[id]
                    .pending
                    .as_ref()
                    .is_none_or(|d| d.message.prepared_text.is_some())
            })
    }
    fn freeze(&mut self, r: &mut RoundState) {
        if r.frozen.is_some() || r.view.epoch != self.state.epoch {
            return;
        }
        if self.state.inputs.get(&r.input.key).is_none()
            || r.view.revision != self.state.snapshot.revision
            || self.now >= r.input.deadline
        {
            self.fail(r, "TIMEOUT", "expired");
            return;
        }
        r.fixed = r.safe_answer.is_some() || self.prepared_batch(r);
        let items = if let Some(user) = r.input.user() {
            let raw = &user.event.text;
            let annotated = user.awaiting_tool_answer
                && r.view
                    .environment
                    .get("annotateInterrupt")
                    .is_some_and(|v| v == "true");
            let prefix = if user.answering_tools || annotated {
                self.state.config.interrupt_prefix.as_str()
            } else {
                ""
            };
            let text = if raw.starts_with(prefix) {
                raw.clone()
            } else {
                format!("{prefix}{raw}")
            };
            vec![Message::user(&user.event.input_id, text)]
        } else {
            r.claimed = r
                .input
                .members()
                .iter()
                .filter_map(|id| self.state.calls[id].pending.clone())
                .collect();
            if r.claimed.is_empty() {
                self.fail(r, "CANCELLED", "empty");
                return;
            }
            r.claimed.iter().map(|d| d.message.clone()).collect()
        };
        r.progress_only =
            self.state.config.da && !r.user() && r.claimed.iter().all(|d| d.message.progress);
        r.frozen = Some(Arc::new(Frozen {
            view: (*r.view).clone(),
            items,
            cut_seq: self.seq,
            deadline: r.input.deadline,
        }));
        self.diagnostics.record(&mut self.effects, "FREEZE", || {
            let history = &self.state.snapshot.history;
            let detail = if r.safe_answer.is_some() {
                "denied"
            } else if r.fixed {
                "prepared"
            } else {
                "model"
            };
            let query = r
                .frozen
                .as_ref()
                .filter(|_| r.user())
                .and_then(|input| input.items.first())
                .map_or("", |msg| msg.content.as_str());
            Trace::round(r, detail).facts(json!({
                "historyMessages": history.len(),
                "firstRole": history.first().map_or("-", |m| m.role.as_str()),
                "lastRole": history.last().map_or("-", |m| m.role.as_str()),
                "revision": r.view.revision,
                "source": r.view.source,
                "reply": r.view.output_target,
                "effectiveQuery": query,
                "catalog": r.catalog.revision,
                "deliveries": r.claimed.iter().map(|d| &d.key).collect::<Vec<_>>()
            }))
        });
        if r.fixed {
            self.cancel_model(r, "prepared");
        }
        r.phase = Phase::Running;
        r.stage_deadline = r.input.deadline;
        if let Some(a) = r.safe_answer.clone() {
            self.finalize(r, a);
        } else {
            self.run_candidates(r);
        }
    }

    fn run_candidates(&mut self, r: &mut RoundState) {
        let config = self.state.config.clone();
        let p = &config.generation;
        if let Some(name) = p.required.get(r.pre_index) {
            r.pre_index += 1;
            self.candidate(r, name);
        } else if r.fixed {
            let text: String = r
                .frozen()
                .items
                .iter()
                .filter_map(|m| m.prepared_text.as_deref())
                .collect();
            self.finalize(
                r,
                Answer {
                    silent: text.is_empty(),
                    text,
                    ..Answer::default()
                },
            );
        } else if let Some(name) = p.pre.get(r.pre_index - p.required.len()) {
            r.pre_index += 1;
            self.candidate(r, name);
        } else {
            r.racing = true;
            for name in &p.race {
                self.candidate(r, name);
            }
            r.model_winner = r.pending.is_empty();
            r.stage_deadline = r.input.deadline.min(after(self.now, config.model_ms));
            let permit = r.permit.expect("模型生成需要容量");
            self.effects.push(Effect::Fence(
                permit,
                r.stage_deadline.min(r.protect_until.unwrap_or(Time::MAX)),
            ));
            self.effects
                .push(Effect::Generate(r.frozen(), permit, r.begin()));
        }
    }
    fn candidate(&mut self, r: &mut RoundState, name: &str) {
        r.pending.insert(name.into());
        let until = r
            .input
            .deadline
            .min(after(self.now, self.state.config.generation.matcher_ms));
        self.state.deadlines.set(Kind::Candidate, name, until);
        self.diagnostics
            .record(&mut self.effects, "CANDIDATE", || Trace::round(r, name));
        self.effects.push(Effect::Match(r.frozen(), name.into()));
    }
    fn candidate_result(&mut self, r: &mut RoundState, name: String, result: PortResult<Match>) {
        if r.phase != Phase::Running || !r.pending.remove(&name) {
            return;
        }
        self.state.deadlines.remove(Kind::Candidate, &name);
        self.diagnostics
            .record(&mut self.effects, "CANDIDATE_RESULT", || {
                let outcome = match &result {
                    Ok(Match::Deny(_)) | Err(PortError::RoundStop { .. }) => "DENY",
                    Ok(Match::Hit { .. }) => "HIT",
                    Ok(Match::Miss) => "MISS",
                    Err(_) => "ERROR",
                };
                Trace::round(r, format!("{name} {outcome}"))
            });
        let p = &self.state.config.generation;
        let required = p.required.contains(&name);
        match result {
            Ok(Match::Deny(safe)) | Err(PortError::RoundStop { safe, .. }) => {
                self.deny(r, safe);
                return;
            }
            Ok(Match::Hit { answer, .. }) if required => {
                self.deny(r, Some(answer));
                return;
            }
            Err(_) if required => {
                self.deny(r, None);
                return;
            }
            Err(_) if p.stop_on_error.contains(&name) => {
                self.failure(r, "MATCHER_FAILED", false);
                return;
            }
            Ok(Match::Hit {
                answer,
                covered_ids,
            }) if r.user() || r.frozen().items.iter().all(|m| covered_ids.contains(&m.id)) => {
                if !r.racing {
                    self.matched(r, &name, answer);
                    return;
                }
                r.candidates.insert(name, answer);
            }
            _ => {}
        }
        if r.racing {
            self.decide(r, false)
        } else {
            self.run_candidates(r)
        }
    }
    fn clear_candidates(&mut self, r: &mut RoundState) {
        for name in r.pending.drain() {
            self.state.deadlines.remove(Kind::Candidate, &name);
        }
        r.candidates.clear();
        self.state.deadlines.remove(Kind::Race, "race");
    }
    fn cancel_model(&mut self, r: &mut RoundState, reason: &str) {
        if let Some(p) = r.permit.take() {
            self.effects.push(Effect::Cancel(p, reason.into()));
        }
    }
    fn matched(&mut self, r: &mut RoundState, name: &str, answer: Answer) {
        self.diagnostics.record(&mut self.effects, "MATCH", || {
            Trace::round(r, name).facts(json!({
                "answer": answer.text,
                "calls": Trace::plans(&answer.calls),
                "silent": answer.silent,
                "racing": r.racing,
                "modelFinished": r.model_answer.is_some(),
                "bufferedFrames": r.frames.len()
            }))
        });
        self.clear_candidates(r);
        r.matched = true;
        r.winner = name.into();
        self.cancel_model(r, "matcher");
        self.finalize(r, answer);
    }
    fn deny(&mut self, r: &mut RoundState, safe: Option<Answer>) {
        if r.output.cursor > 0 {
            self.interrupt(r, "DENIED", false);
            return;
        }
        let Some(answer) = safe
            .filter(|a| a.calls.is_empty() && commit_draft::safe_content(a, r.frozen.is_some()))
        else {
            self.fail(r, "REJECTED", "DENIED");
            return;
        };
        r.safe_answer = Some(answer.clone());
        if r.phase == Phase::Preparing {
            r.prepared = true;
            return;
        }
        r.fixed = true;
        if r.phase == Phase::Finalizing {
            self.commit_round(r, answer, false);
            return;
        }
        self.clear_candidates(r);
        self.cancel_model(r, "denied");
        self.finalize(r, answer);
    }
    fn decide(&mut self, r: &mut RoundState, expired: bool) {
        if r.model_winner || r.phase != Phase::Running {
            return;
        }
        if !expired {
            for name in &self.state.config.generation.race {
                if r.pending.contains(name) {
                    return;
                }
                if let Some(a) = r.candidates.remove(name) {
                    self.matched(r, &name.clone(), a);
                    return;
                }
            }
        }
        self.clear_candidates(r);
        if let Some((reason, retryable)) = r.model_error.take() {
            self.failure(r, &reason, retryable);
            return;
        }
        self.diagnostics
            .record(&mut self.effects, "MODEL_SELECTED", || {
                Trace::round(
                    r,
                    if expired {
                        "race deadline"
                    } else {
                        "candidates settled"
                    },
                )
                .facts(json!({"bufferedFrames": r.frames.len()}))
            });
        r.model_winner = true;
        for i in 0..r.frames.len() {
            let f = &r.frames[i];
            self.accept(r, f.text_delta.clone(), f.has_tool_delta);
            if r.phase == Phase::Ended {
                return;
            }
        }
        if let Some(a) = r.model_answer.clone() {
            self.finalize(r, a);
        }
    }
    fn frame(&mut self, r: &mut RoundState, f: Frame) {
        if !r.racing || r.model_answer.is_some() || r.model_error.is_some() {
            return;
        }
        if f.seq > 0 && r.frames.get((f.seq - 1) as usize) == Some(&f) {
            return;
        }
        if f.seq != r.frames.len() as u64 + 1 {
            self.model_failed(r, "FRAME_GAP", true);
            return;
        }
        if f.seq == 1 {
            self.diagnostics
                .record(&mut self.effects, "FIRST_FRAME", || {
                    Trace::round(r, "").facts(json!({"tool": f.has_tool_delta}))
                });
        }
        if f.final_answer.is_some() {
            self.diagnostics.record(&mut self.effects, "MODEL_END", || {
                Trace::round(r, "").facts(json!({"frames": f.seq}))
            });
        }
        if r.model_winner {
            self.accept(r, f.text_delta.clone(), f.has_tool_delta);
        }
        if r.phase == Phase::Ended {
            return;
        }
        let answer = f.final_answer.clone();
        r.frames.push(f);
        if let Some(answer) = answer {
            r.model_answer = Some(answer.clone());
            if r.model_winner {
                self.finalize(r, answer)
            } else {
                self.start_race_timer(r)
            }
        }
    }
    fn start_race_timer(&mut self, r: &mut RoundState) {
        r.stage_deadline = r.input.deadline;
        self.state.deadlines.set(
            Kind::Race,
            "race",
            r.input
                .deadline
                .min(after(self.now, self.state.config.generation.race_ms)),
        );
    }
    fn model_failed(&mut self, r: &mut RoundState, reason: &str, retryable: bool) {
        if r.model_answer.is_none()
            && r.model_error.is_none()
            && (!r.authority.completed.load(Ordering::Acquire) || reason == "FRAME_GAP")
            && r.authority.notify_once()
        {
            self.effects.push(Effect::ModelFault(
                r.frozen(),
                r.input.attempt + 1,
                reason.into(),
            ));
        }
        if !r.racing || r.model_winner || self.now >= r.input.deadline {
            self.failure(r, reason, retryable);
        } else if r.model_answer.is_none() && r.model_error.is_none() {
            r.model_error = Some((reason.into(), retryable));
            self.cancel_model(r, reason);
            self.start_race_timer(r);
        }
    }
    fn accept(&mut self, r: &mut RoundState, text: String, tool_delta: bool) {
        r.tool_delta |= tool_delta;
        if !text.is_empty() {
            self.enqueue(r, text);
        }
        if self.state.inputs.waiting_user(&r.input.key) {
            self.challenge(r);
        }
    }
    fn enqueue(&mut self, r: &mut RoundState, text: String) {
        r.output.prefix.push_str(&text);
        r.output.cursor += 1;
        self.diagnostics.record(&mut self.effects, "ACCEPT", || {
            Trace::round(r, format!("length={}", text.encode_utf16().count()))
        });
        r.authority
            .prefix
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .clone_from(&r.output.prefix);
        self.state.output.enqueue(SendFrame {
            view: r.view.clone(),
            seq: r.output.cursor,
            text,
            completion: None,
        });
    }
    fn send_next(&mut self) {
        let s = &mut self.state;
        for (target, queue) in &s.output.queues {
            if !s.output.sending.insert(target.clone()) {
                continue;
            }
            let until = if let Some(d) = s.delegations.get(target) {
                d.deadline
            } else {
                let until = after(self.now, s.config.lifecycle.ack_ms);
                s.deadlines.set(Kind::Output, target, until);
                until
            };
            self.effects.push(Effect::Transmit(queue[0].clone(), until));
            return;
        }
    }
    fn on_sent(&mut self, target: &str, epoch: u64, seq: u64, status: String) {
        let s = &mut self.state;
        let Some(queue) = s.output.queues.get_mut(target) else {
            return;
        };
        if !s.output.sending.contains(target)
            || queue
                .front()
                .is_none_or(|head| head.view.epoch != epoch || head.seq != seq)
        {
            return;
        }
        let head = queue.pop_front().unwrap();
        let ack = s
            .output
            .acknowledgements
            .entry(target.into())
            .or_insert_with(|| Acknowledgement {
                epoch,
                ..Default::default()
            });
        let seal = head.completion.is_some();
        let failed = status != "APPLIED";
        if ack.first_unconfirmed.is_none() {
            if status != "APPLIED" {
                ack.first_unconfirmed = Some((status.clone(), seq - u64::from(seal)));
            } else if !seal {
                ack.confirmed_bytes += head.text.len();
            }
        }
        self.diagnostics.record(&mut self.effects, "OUTPUT", || {
            let unconfirmed = ack.first_unconfirmed.as_ref();
            Trace {
                epoch,
                origin: &head.view.origin_id,
                cursor: seq,
                commit: s.identity.key(epoch),
                ..Trace::new(&status).facts(json!({
                    "text": head.text,
                    "target": target,
                    "seal": head.completion.as_deref().unwrap_or_default(),
                    "cursor": seq - u64::from(seal),
                    "unconfirmedCursor": unconfirmed.map_or(0, |x| x.1),
                    "segmentStatus": unconfirmed.map_or("APPLIED", |x| x.0.as_str())
                }))
            }
        });
        if seal {
            let confirmed = ack.first_unconfirmed.is_none();
            s.output.acknowledgements.remove(target);
            if let Some(d) = s.delegations.get_mut(target) {
                let commit = s.identity.key(epoch);
                if let Some(text) = d.pending_output.remove(&commit).filter(|_| confirmed) {
                    d.delivered.insert(commit, text);
                }
            }
        }
        s.deadlines.remove(Kind::Output, target);
        s.output.sending.remove(target);
        if queue.is_empty() {
            s.output.queues.shift_remove(target);
        }
        if failed {
            self.stream_failure(head.view.environment.get("inputId"), "OUTPUT_FAILED");
        }
    }
    fn challenge(&mut self, r: &mut RoundState) {
        if !self.state.inputs.waiting_user(&r.input.key) {
            if r.protect_until.take().is_some() {
                self.state.deadlines.remove(Kind::Protect, "protect");
                if let Some(p) = r.permit {
                    self.effects.push(Effect::Fence(p, r.stage_deadline));
                }
            }
            return;
        }
        let Some(until) = preemption::decide(
            r.user(),
            r.output.cursor > 0,
            r.tool_delta,
            &self.state.config.generation,
            self.now,
        ) else {
            self.interrupt(r, "PREEMPTED", true);
            return;
        };
        if r.protect_until.is_none() {
            r.protect_until = Some(until);
            if let Some(p) = r.permit {
                self.effects
                    .push(Effect::Fence(p, r.stage_deadline.min(until)));
            }
            self.state.deadlines.set(Kind::Protect, "protect", until);
            self.diagnostics.record(&mut self.effects, "PROTECT", || {
                Trace::round(r, &r.view.source).facts(json!({"until": until}))
            });
        }
    }
    fn interrupt(&mut self, r: &mut RoundState, reason: &str, by_user: bool) {
        self.diagnostics
            .record(&mut self.effects, "INTERRUPT", || Trace::round(r, reason));
        r.interrupted_by = reason.into();
        match preemption::interruption(r.user(), r.output.cursor > 0, by_user) {
            Disposition::Truncate => {
                self.cancel_model(r, reason);
                let text = format!("{}[incomplete_say]", r.output.prefix);
                self.commit_round(
                    r,
                    Answer {
                        text,
                        ..Default::default()
                    },
                    true,
                );
            }
            Disposition::Restore => self.revoke(r),
            Disposition::End => self.fail(r, "CANCELLED", reason),
        }
    }
    fn finish_attempt(&mut self, r: &mut RoundState) {
        self.clear_candidates(r);
        self.state.deadlines.remove(Kind::Protect, "protect");
        self.state.deadlines.remove(Kind::Round, "active");
        r.authority.revoked.cancel();
        r.phase = Phase::Ended;
    }
    fn revoke(&mut self, r: &mut RoundState) {
        self.cancel_model(r, "revoke");
        for delivery in &r.claimed {
            let c = &mut self.state.calls[&delivery.key.call_id];
            if c.following.is_some() {
                c.pending = c.following.take();
            }
            if c.answer_closed || self.state.groups[&c.group].answer_closed {
                c.pending = None;
            }
        }
        self.finish_attempt(r);
        self.state
            .deadlines
            .set(Kind::Input, &r.input.key, r.input.deadline);
    }
    fn fail(&mut self, r: &mut RoundState, status: &str, reason: &str) {
        self.cancel_model(r, reason);
        self.remove_input(&r.input);
        if r.user() && r.input.reply.is_none() {
            self.respond(&r.view.origin_id, status, reason);
        }
        if !r.user() {
            self.stream_failure(r.view.environment.get("inputId"), reason);
            self.discard_batch(&r.input);
            if reason != "ITERATION_LIMIT" || !self.state.limit_reported {
                self.effects
                    .push(Effect::End(r.view.clone(), reason.into()));
            }
        }
        self.diagnostics
            .record(&mut self.effects, "CLOSE", || Trace::round(r, reason));
        self.finish_attempt(r);
        if let Some(target) = &r.input.reply {
            self.seal(
                target,
                if status == "CANCELLED" {
                    "CANCELLED"
                } else {
                    "FAILED"
                },
                reason,
                status,
            );
        }
    }
    fn stage_failure(&mut self, r: &mut RoundState, retryable: bool) {
        match r.phase {
            Phase::Preparing => self.failure(r, "PREPARE_FAILED", retryable),
            Phase::WaitModel => self.failure(r, "CAPACITY_FAILED", retryable),
            Phase::Running => self.model_failed(r, "MODEL_FAILED", retryable),
            Phase::Finalizing => self.failure(r, "FINALIZE_FAILED", retryable),
            Phase::Ended => {}
        }
    }
    fn failure(&mut self, r: &mut RoundState, reason: &str, retryable: bool) {
        if r.output.cursor > 0 {
            self.interrupt(r, "MODEL_FAILED", false);
            return;
        }
        if r.safe_answer.is_some() {
            self.fail(r, "REJECTED", "DENIED");
            return;
        }
        if r.user() && self.state.inputs.waiting_user(&r.input.key) {
            self.fail(r, "CANCELLED", "PREEMPTED");
            return;
        }
        if let Some(cause) = r.fallback_reason.take() {
            self.fail(r, "FAILED", &cause);
            return;
        }
        let p = &self.state.config.generation;
        if retryable && r.input.attempt < p.retries && self.now < r.input.deadline {
            let retry_at = r.input.deadline.min(after(self.now, p.retry_ms));
            self.revoke(r);
            let input = self.state.inputs.get_mut(&r.input.key).unwrap();
            input.attempt += 1;
            input.retry_at = Some(retry_at);
            self.state
                .deadlines
                .set(input.retry_kind(), &input.retry_key(), retry_at);
            self.diagnostics
                .record(&mut self.effects, "BACKOFF", || Trace::round(r, reason));
            return;
        }
        if r.frozen.is_none() || r.fixed || self.now >= r.input.deadline {
            self.fail(r, "FAILED", reason);
            return;
        }
        self.clear_candidates(r);
        self.cancel_model(r, reason);
        r.fallback_reason = Some(reason.into());
        r.phase = Phase::Finalizing;
        r.stage_deadline = r
            .input
            .deadline
            .min(after(self.now, self.state.config.after_ms));
        self.effects
            .push(Effect::Fallback(r.frozen(), reason.into()));
    }
    fn expire_input(&mut self, key: &str) {
        let Some(input) = self
            .state
            .inputs
            .get(key)
            .cloned()
            .filter(|p| p.deadline <= self.now)
        else {
            return;
        };
        if input.user().is_some() {
            self.end_waiting(
                &input,
                "TIMEOUT",
                if input.reply.is_some() {
                    "TIMEOUT"
                } else {
                    "expired"
                },
            );
        } else {
            let view = self.view(&input, 0, 0, self.original_attributes(&input));
            self.remove_input(&input);
            self.discard_batch(&input);
            self.stream_failure(view.environment.get("inputId"), "expired");
            self.effects
                .push(Effect::End(view.into(), "expired".into()));
            if let Some(target) = input.reply {
                self.seal(&target, "FAILED", "expired", "TIMEOUT");
            }
        }
    }
    fn finalize(&mut self, r: &mut RoundState, answer: Answer) {
        r.phase = Phase::Finalizing;
        r.stage_deadline = r
            .input
            .deadline
            .min(after(self.now, self.state.config.after_ms));
        let completion = Completion {
            kind: "COMPLETE".into(),
            prefix: r.output.prefix.clone(),
            winner: r.winner(),
            commit: String::new(),
            revision: r.view.revision,
        };
        self.effects
            .push(Effect::Finalize(r.frozen(), answer, completion, r.begin()));
    }

    fn commit_round(&mut self, r: &mut RoundState, answer: Answer, interrupted: bool) {
        if let Some(&(index, silent)) = self.state.commits.get(&r.commit) {
            let row = &self.state.snapshot.history[index];
            self.diagnostics.record(&mut self.effects, "REPLAY", || {
                Trace::round(
                    r,
                    if silent == answer.silent
                        && row.content == answer.text
                        && row.calls == answer.calls
                    {
                        "DUPLICATE"
                    } else {
                        "CONFLICT"
                    },
                )
            });
            if silent != answer.silent || row.content != answer.text || row.calls != answer.calls {
                log::warn!("拒绝冲突的轮次重放");
            }
            return;
        }
        if r.frozen.is_none()
            || self.state.snapshot.revision != r.view.revision
            || self.state.epoch != r.view.epoch
            || self.state.inputs.get(&r.input.key).is_none()
        {
            return;
        }
        let mut draft = match CommitDraft::build(&self.state, r, answer, interrupted) {
            Ok(draft) => draft,
            Err(Conflict::Unsafe) => return self.fail(r, "REJECTED", "DENIED"),
            Err(Conflict::Prefix) => return self.interrupt(r, "PREFIX_CONFLICT", false),
            Err(Conflict::Plan(_)) if !interrupted && r.output.cursor > 0 => {
                return self.interrupt(r, "PLAN_CONFLICT", false)
            }
            Err(Conflict::Plan(reason)) => return self.fail(r, "FAILED", &reason),
        };
        let revision = draft.write.revision;
        let Some(iterations) = self.state.iterations.checked_add(draft.increment) else {
            return self.fail(r, "FAILED", "iteration overflow");
        };
        let plans: Vec<_> = draft
            .answer
            .calls
            .iter()
            .map(|p| {
                CallState::new(
                    r.commit.clone(),
                    p.clone(),
                    &r.catalog,
                    after(self.now, self.state.config.budget(&p.name)),
                )
            })
            .collect();
        let group = ToolGroup {
            id: r.commit.clone(),
            turn: revision,
            source: r.view.source.clone(),
            reply: r.input.reply.clone(),
            members: plans.iter().map(|c| c.plan.call_id.clone()).collect(),
            input_attributes: self.original_attributes(&r.input),
            from_matcher: r.matched,
            in_window: false,
            released: false,
            answer_closed: false,
        };
        let mut intents = Vec::new();
        if interrupted && !(r.phase == Phase::Finalizing && r.interrupted_by == "DENIED") {
            let completion = Completion {
                kind: "INTERRUPTED".into(),
                prefix: draft.answer.text.clone(),
                winner: r.winner(),
                commit: r.commit.clone(),
                revision,
            };
            intents.push(Effect::Finalize(
                r.frozen(),
                draft.answer.clone(),
                completion,
                Authority::new(after(self.now, self.state.config.after_ms)),
            ));
        }
        if r.user() && r.input.reply.is_none() {
            intents.push(Effect::Response(Receipt::new(
                &r.view.origin_id,
                "COMMITTED",
                "",
                revision,
            )));
        }
        // 先完成所有可能失败的校验。以下发布区间不挂起，也不调用外部异步端口。
        self.state.snapshot =
            self.context
                .add_messages(&self.state.snapshot, &mut draft.write, &r.view);
        self.state.consumed.extend(draft.consumed);
        self.remove_input(&r.input);
        for d in &r.claimed {
            let c = &mut self.state.calls[&d.key.call_id];
            c.pending = c.following.take();
        }
        if !plans.is_empty() {
            for c in plans {
                self.state
                    .deadlines
                    .set(Kind::Call, &c.plan.call_id, c.deadline);
                self.state.calls.insert(c.plan.call_id.clone(), c);
            }
            self.register_window(group);
        }
        self.state.iterations = iterations;
        let sealed = CancellationToken::new();
        self.state.writes.insert(
            r.commit.clone(),
            PendingWrite {
                input_id: r.view.environment.get("inputId").cloned(),
                revision,
                reply: r.input.reply.clone(),
                sealed: sealed.clone(),
            },
        );
        self.effects.push(Effect::Persist(draft.write, sealed));
        self.state.deadlines.set(
            Kind::Write,
            &r.commit,
            after(self.now, self.persistence_limit()),
        );
        self.state.commits.insert(
            r.commit.clone(),
            (self.state.snapshot.history.len() - 1, draft.answer.silent),
        );
        let suffix = &draft.answer.text[r.output.prefix.len()..];
        if !interrupted && !draft.answer.silent && !r.progress_only && !suffix.is_empty() {
            self.enqueue(r, suffix.into());
        }
        let mut sealed_view = (*r.view).clone();
        sealed_view.environment.insert(
            "committedMatcher".into(),
            if interrupted {
                String::new()
            } else {
                r.winner.clone()
            },
        );
        sealed_view.environment.insert(
            "committedToolCount".into(),
            draft.answer.calls.len().to_string(),
        );
        self.state.output.enqueue(SendFrame {
            view: sealed_view.into(),
            seq: r.output.cursor + 1,
            text: String::new(),
            completion: Some(
                if interrupted {
                    "INTERRUPTED"
                } else {
                    "COMPLETE"
                }
                .into(),
            ),
        });
        self.finish_attempt(r);
        if let Some(target) = &r.input.reply {
            let d = &mut self.state.delegations[target];
            d.committed = true;
            if !r.progress_only {
                d.silent = draft.answer.silent && draft.answer.calls.is_empty();
            }
            d.required_revision = revision;
            if !r.progress_only && !draft.answer.silent && !r.output.prefix.is_empty() {
                d.pending_output
                    .insert(r.commit.clone(), r.output.prefix.clone());
            }
            if interrupted && !self.has_work(target) {
                if r.interrupted_by == "MODEL_FAILED" {
                    self.seal(target, "FAILED", "MODEL_FAILED", "FAILED");
                } else {
                    self.seal(target, "CANCELLED", "INTERRUPTED", "CANCELLED");
                }
            }
        }
        log::trace!(
            "COMMIT epoch={} cut={} revision={revision}",
            r.view.epoch,
            r.frozen().cut_seq
        );
        if draft.increment != 0 {
            self.diagnostics.record(&mut self.effects, "COUNT", || {
                Trace::round(r, iterations.to_string())
            });
        }
        if !r.user() {
            self.diagnostics.record(&mut self.effects, "CONSUME", || {
                let keys = r.claimed.iter().map(|d| &d.key).collect::<Vec<_>>();
                Trace::round(r, Trace::deliveries(&keys)).facts(json!({"deliveries": keys}))
            });
        }
        self.diagnostics.record(&mut self.effects, "COMMIT", || {
            let answer = &draft.answer;
            Trace::round(r, revision.to_string()).facts(json!({
                "revision": revision,
                "source": r.view.source,
                "answer": answer.text,
                "silent": answer.silent,
                "calls": Trace::plans(&answer.calls),
                "matcher": r.winner,
                "interrupted": interrupted,
                "reply": r.view.output_target,
                "members": answer.calls.iter().map(|c| &c.call_id).collect::<Vec<_>>()
            }))
        });
        self.effects.extend(intents);
    }

    fn eligible(&self, c: &CallState) -> bool {
        let blocked = c.phase == CallPhase::WaitDependency
            && c.blockers.iter().any(|id| {
                self.state
                    .calls
                    .get(id)
                    .is_some_and(CallState::blocks_dispatch)
            });
        tool_policy::eligible(c.phase, c.granted, blocked, c.retry_due, c.stopped)
    }
    fn dispatch_eligible(&mut self) {
        let Some((id, c)) = self.state.calls.iter().find(|(_, c)| self.eligible(c)) else {
            return;
        };
        let id = id.clone();
        let Some(strategy) = c.strategy.clone() else {
            self.local_failure(&id, "unroutable".into());
            self.settle();
            return;
        };
        if c.phase == CallPhase::Registered && self.state.config.concurrent_policy {
            let mut cancel = Vec::new();
            let mut wait = Vec::new();
            for (old_id, old) in &self.state.calls {
                if *old_id == id {
                    break;
                }
                if !old.blocks_dispatch() {
                    continue;
                }
                let Some(p) = &old.strategy else { continue };
                match tool_policy::compare(&p.policy, &strategy.policy, old.group == c.group) {
                    Decision::CancelEarlier => cancel.push(old_id.clone()),
                    Decision::WaitForEarlier => wait.push(old_id.clone()),
                    Decision::Parallel => {}
                }
            }
            if !cancel.is_empty() {
                let plan = self.diagnostics.enabled().then(|| c.plan.clone());
                for old in cancel {
                    self.cancel_call(&old, "B1", plan.as_ref().map(|call| (call, &strategy)));
                }
            }
            if !wait.is_empty() {
                let c = &mut self.state.calls[&id];
                c.blockers = wait;
                c.phase = CallPhase::WaitDependency;
                self.diagnostics.record(&mut self.effects, "B2", || {
                    Trace::call(c, format!("[{}]", c.blockers.join(", "))).facts(json!({
                        "blockers": c.blockers,
                        "policy": Trace::policy(&strategy),
                        "name": c.plan.name
                    }))
                });
                self.state
                    .deadlines
                    .set(Kind::B2, &id, after(self.now, self.state.config.b2_ms));
                return;
            }
        }
        if self.state.calls[&id].phase == CallPhase::WaitCapacity {
            let c = &mut self.state.calls[&id];
            c.phase = CallPhase::Dispatching;
            let group = &self.state.groups[&c.group];
            self.diagnostics.record(&mut self.effects, "DISPATCH", || {
                Trace::call(c, format!("attempt={}", c.attempt)).facts(json!({
                    "name": c.plan.name,
                    "attempt": c.attempt,
                    "catalog": c.catalog,
                    "policy": Trace::policy(&strategy),
                    "budgetMs": self.state.config.budget(&c.plan.name),
                    "deadline": c.deadline
                }))
            });
            let call = Arc::new(Invocation {
                identity: self.state.identity.clone(),
                group: c.group.clone(),
                plan: c.plan.clone(),
                attempt: c.attempt,
                catalog: c.catalog,
                deadline: c.deadline,
                reply: group.reply.clone(),
                strategy,
                from_matcher: group.from_matcher,
                plan_source: group.source.clone(),
            });
            let permit = c.permit.unwrap();
            let task = ExecutionTask {
                call,
                permit,
                authority: Authority::new(c.deadline),
            };
            c.execution = Some(task.clone());
            self.effects.push(Effect::Fence(permit, c.deadline));
            self.effects.push(Effect::Execute(task));
        } else {
            let permit = self.state.reserve(Resource::Tool);
            let c = &mut self.state.calls[&id];
            if c.phase == CallPhase::Backoff {
                c.reset_attempt();
            }
            self.state.deadlines.remove(Kind::B2, &id);
            c.phase = CallPhase::WaitCapacity;
            c.permit = Some(permit);
            self.effects.push(Effect::Reserve(permit));
        }
    }
    fn cancel_call(&mut self, id: &str, reason: &str, challenger: Option<(&Call, &Strategy)>) {
        let c = &mut self.state.calls[id];
        if !c.blocks_dispatch() || c.phase == CallPhase::CancelRequested {
            return;
        }
        if let Some(p) = c.permit {
            self.effects.push(Effect::Cancel(p, reason.into()));
        }
        self.diagnostics.record(&mut self.effects, "CANCEL", || {
            let trace = Trace::call(c, reason);
            if let Some((plan, strategy)) = challenger {
                trace.facts(json!({
                    "challenger": plan.call_id,
                    "challengerName": plan.name,
                    "policy": Trace::policy(strategy)
                }))
            } else {
                trace
            }
        });
        if matches!(c.phase, CallPhase::Dispatching | CallPhase::InFlight) {
            c.phase = CallPhase::CancelRequested;
        } else {
            self.terminal(id);
        }
    }
    fn terminal(&mut self, id: &str) {
        let c = &mut self.state.calls[id];
        c.revoke_projection();
        c.phase = CallPhase::Terminal;
        c.retry_cause = None;
        for k in [Kind::Call, Kind::B2, Kind::Retry] {
            self.state.deadlines.remove(k, id);
        }
    }
    fn local_failure(&mut self, id: &str, reason: String) {
        self.terminal(id);
        let c = &self.state.calls[id];
        if !c.answer_closed && !self.state.groups[&c.group].answer_closed {
            self.deliver(id, "failure", 1, reason, None, false);
        }
    }
    fn expire(&mut self, entry: Entry) {
        let id = entry.id.as_str();
        match entry.kind {
            Kind::Call => {
                let Some(c) = self.state.calls.get(id).filter(|c| !c.terminal()) else {
                    return;
                };
                self.diagnostics
                    .record(&mut self.effects, "TOOL_TIMEOUT", || {
                        Trace::call(c, "expired").facts(json!({
                            "deadline": c.deadline,
                            "attempt": c.attempt,
                            "sent": c.sent,
                            "name": c.plan.name
                        }))
                    });
                if !c.final_fact && c.phase != CallPhase::CancelRequested {
                    if let Some(task) = c
                        .execution
                        .as_ref()
                        .filter(|t| t.call.attempt == c.attempt && t.authority.notify_once())
                    {
                        let evidence = if c.sent {
                            SendEvidence::Sent
                        } else {
                            SendEvidence::Unknown
                        };
                        self.effects.push(Effect::ToolFault(
                            task.call.clone(),
                            evidence,
                            "TIMEOUT".into(),
                        ));
                    }
                }
                if let Some(p) = c.permit {
                    self.effects.push(Effect::Cancel(p, "timeout".into()));
                }
                let reason = if c.final_fact {
                    "工具结果处理超时"
                } else {
                    tool_policy::timeout_reason(c.phase, c.sent, c.uncertain)
                };
                self.local_failure(id, reason.into());
            }
            Kind::B2 => {
                if let Some(c) = self
                    .state
                    .calls
                    .get(id)
                    .filter(|c| c.phase == CallPhase::WaitDependency)
                {
                    self.diagnostics
                        .record(&mut self.effects, "B2_TIMEOUT", || {
                            let pending = c
                                .blockers
                                .iter()
                                .filter(|key| {
                                    self.state
                                        .calls
                                        .get(*key)
                                        .is_some_and(CallState::blocks_dispatch)
                                })
                                .collect::<Vec<_>>();
                            Trace::call(c, "").facts(json!({"pending": pending}))
                        });
                }
                if let Some(c) = self
                    .state
                    .calls
                    .get_mut(id)
                    .filter(|c| c.phase == CallPhase::WaitDependency)
                {
                    c.blockers.clear();
                }
            }
            Kind::Retry => {
                if let Some(c) = self
                    .state
                    .calls
                    .get_mut(id)
                    .filter(|c| c.phase == CallPhase::Backoff)
                {
                    c.retry_due = true;
                }
            }
            Kind::Window => self.window_due(),
            Kind::Input => self.expire_input(id),
            Kind::Delegation => self.seal(id, "FAILED", "TIMEOUT", "TIMEOUT"),
            Kind::Write => {
                if let Some(w) = self.state.writes.get(id) {
                    self.on_persisted(id, w.revision, false);
                }
            }
            Kind::Output => {
                if let Some(head) = self.state.output.queues.get(id).and_then(|q| q.front()) {
                    self.effects.push(Effect::WithdrawOutput(id.into()));
                    self.on_sent(id, head.view.epoch, head.seq, "UNKNOWN".into());
                }
            }
            Kind::Reply => {
                if let Some(d) = self.state.delegations.get(id) {
                    if d.attempts <= self.state.config.lifecycle.retries {
                        self.post_reply(id);
                    } else {
                        self.reply_ack(id, &d.receipt.clone(), "FAILED", d.attempts);
                    }
                }
            }
            Kind::Drain => self.close("drain timeout"),
            Kind::Idle => {
                if self.state.idle_since.is_some() {
                    self.close("idle");
                }
            }
            Kind::Round => self.with_active(|this, r| this.stage_failure(r, true)),
            Kind::Protect => self.with_active(|this, r| {
                if this.state.inputs.waiting_user(&r.input.key) {
                    this.interrupt(r, "PREEMPTED", true);
                } else {
                    r.protect_until = None;
                }
            }),
            Kind::Candidate => self.with_active(|this, r| {
                this.diagnostics
                    .record(&mut this.effects, "CANDIDATE_TIMEOUT", || {
                        Trace::round(r, id).facts(json!({
                            "timeoutMs": this.state.config.generation.matcher_ms,
                            "bufferedFrames": r.frames.len()
                        }))
                    });
                this.candidate_result(r, id.into(), Err(PortError::invalid("matcher timeout")))
            }),
            Kind::Race => self.with_active(|this, r| {
                this.diagnostics
                    .record(&mut this.effects, "RACE_TIMEOUT", || {
                        let pending = this
                            .state
                            .config
                            .generation
                            .race
                            .iter()
                            .filter(|name| r.pending.contains(*name))
                            .collect::<Vec<_>>();
                        Trace::round(r, "").facts(json!({"pending": pending}))
                    });
                this.decide(r, true);
            }),
            Kind::UserRetry | Kind::BatchRetry => {
                let Some((key, _)) = id.rsplit_once('/') else {
                    return;
                };
                if let Some(p) = self.state.inputs.get_mut(key) {
                    if p.retry_key() == id && p.retry_at == Some(entry.at) && self.now < p.deadline
                    {
                        p.retry_at = None;
                    }
                }
            }
        }
    }
    fn record(&mut self, call: Arc<Invocation>, report: Report, digest: ReportDigest) {
        let id = &call.plan.call_id;
        let key = DeliveryKey {
            group: call.group.clone(),
            call_id: id.clone(),
            attempt: call.attempt,
            delivery_id: report.delivery_id.clone(),
            version: report.version,
        };
        let Some(c) = self.state.calls.get_mut(id) else {
            if let Some(past) = self
                .state
                .retired
                .get(id)
                .filter(|p| p.group == call.group && p.attempt == call.attempt)
            {
                self.diagnostics.record(&mut self.effects, "IGNORE", || {
                    Trace::ignored(&key, report.kind, past.reports.get(&key), digest)
                });
                Self::ignored(past.reports.get(&key), digest);
            }
            return;
        };
        if c.group != call.group || c.attempt != call.attempt {
            return;
        }
        let group = &self.state.groups[&c.group];
        let action = settlement::classify(
            &report,
            self.state.config.da,
            call.strategy.policy.window_eligible,
        );
        if action == Action::Invalid || action == Action::Reply && group.reply.is_none() {
            self.diagnostics.record(&mut self.effects, "INVALID", || {
                Trace::call(c, Trace::kind(report.kind))
            });
            return;
        }
        let old = c.reports.get(&key);
        if old.is_some() || c.terminal() || c.final_fact || self.now >= c.deadline {
            self.diagnostics.record(&mut self.effects, "IGNORE", || {
                Trace::ignored(&key, report.kind, old, digest)
            });
            Self::ignored(old, digest);
            return;
        }
        let confirms_send = !c.sent && report.evidence == SendEvidence::Sent;
        if c.phase == CallPhase::Backoff
            && !action.settles_answer()
            && report.kind != ReportKind::CancelRequested
        {
            if confirms_send {
                self.diagnostics
                    .record(&mut self.effects, "START", || Trace::started(c, group));
                c.reports.insert(key, digest);
                c.sent = true;
                if let Some(cause) = c.retry_cause.clone() {
                    self.failed_attempt(id, cause);
                }
            } else {
                self.diagnostics.record(&mut self.effects, "IGNORE", || {
                    Trace::ignored(&key, report.kind, None, digest)
                });
            }
            return;
        }
        c.reports.insert(key.clone(), digest);
        let repeated_progress = action == Action::Progress && c.working;
        if !repeated_progress {
            self.diagnostics.record(&mut self.effects, "REPORT", || {
                Trace::call(c, Trace::kind(report.kind))
                    .facts(json!({"key": key, "action": action, "sent": report.evidence}))
            });
        }
        if confirms_send {
            self.diagnostics
                .record(&mut self.effects, "START", || Trace::started(c, group));
            c.sent = true;
            if !matches!(c.phase, CallPhase::CancelRequested | CallPhase::Backoff) {
                c.phase = CallPhase::InFlight;
            }
        }
        if repeated_progress {
            self.diagnostics.record(&mut self.effects, "IGNORE", || {
                Trace::call(c, "PROGRESS_ALREADY_RECORDED")
                    .facts(json!({"kind": report.kind, "key": key}))
            });
            return;
        }
        let mut progress_reply = None;
        if let Some(target) = &group.reply {
            let d = &mut self.state.delegations[target];
            if d.sealed() {
                return;
            }
            if report.kind == ReportKind::Working
                && c.sent
                && !c.progress_replied
                && c.projecting.is_none()
            {
                let standalone = report.answerable && group.members.len() == 1;
                let reply = ReplyTask {
                    target: target.clone(),
                    receipt: format!("{}/working/{}/{}", d.receipt, c.group, id),
                    kind: "PROGRESS".into(),
                    reason: if standalone { "WORKING" } else { "CONTROL" }.into(),
                    facts: vec![report.payload_json.clone()],
                    delivered: vec![],
                    revision: self.state.persisted,
                    ticket: 0,
                    reply_fact_count: 0,
                };
                // 单工具的可呈现进度与本地结果共用一次确认。先保留回执，避免宿主
                // 在结果被接纳前就收到进度，或在终态撤销投影后收到过期进度。
                if standalone && action == Action::Progress {
                    progress_reply = Some(reply);
                } else {
                    c.progress_replied = true;
                    self.effects.push(Effect::Reply(reply));
                }
            }
            if action == Action::Final {
                d.facts.push(report.payload_json.clone());
                d.needs_input |= report.kind == ReportKind::NeedsInput;
            }
        }
        if matches!(report.kind, ReportKind::Completed | ReportKind::Failed) {
            self.effects
                .push(Effect::Accepted(call.strategy.executor.clone(), key));
        }
        let working = report.kind == ReportKind::Working && report.answerable && c.sent;
        if action == Action::Final || working {
            if working && (c.working || c.projecting.is_some()) {
                return;
            }
            self.project(call, report, progress_reply);
            return;
        }
        if action == Action::FailedAttempt {
            let unknown = c.uncertain || tool_policy::may_have_executed(&report, c.sent);
            if c.phase == CallPhase::CancelRequested
                || !tool_policy::retry(&call.strategy.policy, &report, c.attempt, unknown)
            {
                let failed = Report {
                    payload_json: tool_policy::failure_reason(&report.payload_json, unknown),
                    prepared_text: None,
                    answerable: true,
                    retryable: false,
                    ..report
                };
                self.project(call, failed, None);
                return;
            }
            if c.execution
                .as_ref()
                .is_some_and(|t| t.authority.notify_once())
            {
                self.effects.push(Effect::ToolFault(
                    call.clone(),
                    report.evidence,
                    "TRANSPORT".into(),
                ));
            }
        }
        self.settle_report(id, action, report, confirms_send);
    }

    fn ignored(old: Option<&ReportDigest>, digest: ReportDigest) {
        log::trace!(
            "忽略工具投递 {}",
            if old.is_some_and(|prior| *prior != digest) {
                "CONFLICT"
            } else {
                "STALE"
            }
        );
    }
    fn project(&mut self, call: Arc<Invocation>, fact: Report, progress_reply: Option<ReplyTask>) {
        let terminal = fact.kind != ReportKind::Working;
        let id = &call.plan.call_id;
        let c = &mut self.state.calls[id];
        let exception = fact.kind == ReportKind::AttemptFailed
            && c.phase != CallPhase::CancelRequested
            && c.execution
                .as_ref()
                .is_some_and(|t| t.authority.notify_once());
        c.revoke_projection();
        c.final_fact = terminal;
        if terminal {
            self.state.deadlines.remove(Kind::Retry, id);
            c.retry_cause = None;
            c.phase = CallPhase::InFlight;
        }
        let task = Arc::new(Projection {
            call,
            fact,
            authority: Authority::new(c.deadline),
            exception,
            progress_reply: progress_reply.map(Box::new),
        });
        c.projecting = Some(task.clone());
        self.effects.push(Effect::Project(task));
    }
    fn projected(&mut self, event: Projected) {
        let task = &event.task;
        let call = &task.call;
        let id = &call.plan.call_id;
        let Some(c) = self.state.calls.get_mut(id) else {
            return;
        };
        if c.projecting.as_ref().is_none_or(|p| !Arc::ptr_eq(p, task))
            || c.terminal()
            || self.now >= c.deadline
            || c.attempt != call.attempt
            || !Arc::ptr_eq(&self.state.identity, &call.identity)
            || c.group != call.group
        {
            return;
        }
        if let Some(t) = &call.reply {
            if self.state.delegations.get(t).is_none_or(|d| d.sealed()) {
                return;
            }
        }
        let Some(mut report) = event.result.clone() else {
            c.revoke_projection();
            if c.final_fact {
                self.local_failure(id, "工具结果处理失败".into());
            }
            return;
        };
        if report.kind == ReportKind::AttemptFailed {
            report.kind = ReportKind::Failed;
            report.delivery_id = "failure".into();
        }
        let action = settlement::classify(
            &report,
            self.state.config.da,
            call.strategy.policy.window_eligible,
        );
        if action == Action::Invalid {
            self.local_failure(id, "invalid projection".into());
            return;
        }
        if !event.actions.is_empty() {
            self.effects.push(Effect::Confirm(event));
            return;
        }
        c.revoke_projection();
        if !c.final_fact && c.working {
            return;
        }
        if task.progress_reply.is_some() {
            c.progress_replied = true;
        }
        if c.final_fact && matches!(action, Action::FinishCall | Action::FinishGroup) {
            self.terminal(id);
        }
        self.settle_report(id, action, report, false);
        if let Some(reply) = task.progress_reply.as_deref() {
            self.effects.push(Effect::Reply(reply.clone()));
        }
    }
    fn settle_report(&mut self, id: &str, action: Action, report: Report, confirms_send: bool) {
        let c = &mut self.state.calls[id];
        let group = &mut self.state.groups[&c.group];
        match action {
            Action::Status => {
                if report.kind == ReportKind::CancelRequested {
                    c.phase = CallPhase::CancelRequested;
                    c.retry_cause = None;
                    self.state.deadlines.remove(Kind::Retry, id);
                }
            }
            Action::FinishCall | Action::FinishGroup => {
                let pending_retry = confirms_send && c.phase == CallPhase::Backoff;
                let cause = c.retry_cause.clone();
                let ids = if action == Action::FinishGroup {
                    group.answer_closed = true;
                    group.in_window = false;
                    group.members.clone()
                } else {
                    vec![id.into()]
                };
                for member in ids {
                    self.close_answer(&member);
                }
                if let Some(cause) = cause.filter(|_| pending_retry) {
                    self.failed_attempt(id, cause);
                }
            }
            Action::Reply => {
                self.diagnostics
                    .record(&mut self.effects, "REPLY_INTENT", || {
                        Trace::call(c, Trace::kind(report.kind))
                    });
                let d = &mut self.state.delegations[group.reply.as_ref().unwrap()];
                let question = report.kind == ReportKind::ReplyQuestion;
                let text = report.prepared_text.unwrap_or_default();
                if !question && text.is_empty() {
                    d.silent = true;
                } else {
                    if d.pending_output.get(&c.group) == Some(&text) {
                        d.pending_output.remove(&c.group);
                    }
                    if d.delivered.get(&c.group) == Some(&text) {
                        d.delivered.shift_remove(&c.group);
                    }
                    d.reply_facts.push(report.payload_json);
                    d.reply_intents.push(text);
                    d.needs_input |= question;
                }
                self.terminal(id);
                self.close_answer(id);
            }
            Action::Silent => {
                self.terminal(id);
                self.close_answer(id);
            }
            Action::FailedAttempt => self.failed_attempt(id, report),
            Action::Progress | Action::Final => {
                let progress = action == Action::Progress;
                if progress && !c.sent {
                    return;
                }
                let closed = c.answer_closed || group.answer_closed;
                if progress {
                    c.working = true;
                } else {
                    self.terminal(id);
                }
                if !closed {
                    self.deliver(
                        id,
                        &report.delivery_id,
                        report.version,
                        report.payload_json,
                        report.prepared_text,
                        progress,
                    );
                }
            }
            Action::Invalid => {}
        }
    }
    fn failed_attempt(&mut self, id: &str, failure: Report) {
        let c = &mut self.state.calls[id];
        c.uncertain |= tool_policy::may_have_executed(&failure, c.sent);
        if c.phase != CallPhase::CancelRequested
            && c.strategy
                .as_ref()
                .is_some_and(|p| tool_policy::retry(&p.policy, &failure, c.attempt, c.uncertain))
        {
            if c.phase == CallPhase::Backoff {
                return;
            }
            c.phase = CallPhase::Backoff;
            c.retry_cause = Some(failure);
            self.state.deadlines.set(
                Kind::Retry,
                id,
                after(self.now, self.state.config.tool_backoff_ms),
            );
        } else {
            let reason = tool_policy::failure_reason(&failure.payload_json, c.uncertain);
            self.local_failure(id, reason);
        }
    }
    fn claimed(&self, id: &str) -> bool {
        self.state
            .active
            .as_ref()
            .is_some_and(|r| r.claimed.iter().any(|d| d.key.call_id == id))
    }
    fn close_answer(&mut self, id: &str) {
        let claimed = self.claimed(id);
        let c = &mut self.state.calls[id];
        c.answer_closed = true;
        c.following = None;
        if !claimed {
            c.pending = None;
        }
    }
    fn deliver(
        &mut self,
        id: &str,
        delivery: &str,
        version: i64,
        body: String,
        prepared_text: Option<String>,
        progress: bool,
    ) {
        // 独立 DA 调用已发布进度并放行了本地答复。宿主收到进度后可能立即送达终态，
        // 此时即使 before_round 还没返回，也要把终态留给下一轮，不能抹去已发布的答复。
        let current = &self.state.calls[id];
        let group = &self.state.groups[&current.group];
        let published_progress = !progress
            && current.progress_replied
            && group.reply.is_some()
            && group.released
            && group.members.len() == 1
            && current
                .pending
                .as_ref()
                .is_some_and(|d| d.message.progress && d.message.prepared_text.is_some());
        let following = self.claimed(id) || published_progress;
        let c = &mut self.state.calls[id];
        let key = c.key(delivery, version);
        self.diagnostics.record(&mut self.effects, "RESULT", || {
            let pending_user = self.state.inputs.waiting_user("")
                || self.state.active.as_ref().is_some_and(RoundState::user);
            Trace {
                group: &c.group,
                call: id,
                delivery,
                ..Trace::new(format!("{delivery}@{version}")).facts(json!({
                    "key": key,
                    "progress": progress,
                    "following": following,
                    "pendingUser": pending_user,
                    "body": body
                }))
            }
        });
        let message = Message {
            role: "T".into(),
            call_id: Some(id.into()),
            delivery_id: Some(delivery.into()),
            version,
            prepared_text,
            progress,
            ..Message::user(key.message_id(), body)
        };
        let next = Some(Delivery { key, message });
        if following {
            c.following = next;
        } else {
            c.pending = next;
        }
    }

    fn register_window(&mut self, mut group: ToolGroup) {
        let host = self.controller_window(&group);
        if let Some(id) = group.members.iter().find(|id| {
            self.state.calls[*id].strategy.as_ref().is_some_and(|p| {
                MergeWindow::eligible(&self.state.config, &group.source, p)
                    || (host.is_some() && group.source == "U" && p.policy.window_eligible)
            })
        }) {
            group.in_window = true;
            self.state.window_cycle += 1;
            let window = MergeWindow::open(
                self.state.window_cycle,
                group.turn,
                self.now,
                host.map_or(self.state.config.window_ms, |(wait, _)| wait),
            );
            self.state
                .deadlines
                .set(Kind::Window, "window", window.until);
            self.state.window = Some(window);
            self.diagnostics.record(&mut self.effects, "WINDOW", || {
                Trace::call(&self.state.calls[id], Trace::window(window))
                    .facts(json!({"window": window}))
            });
        }
        self.state.groups.insert(group.id.clone(), group);
    }
    fn window_due(&mut self) {
        let Some(w) = self.state.window else { return };
        let mut missing = Vec::new();
        for g in self
            .state
            .groups
            .values()
            .filter(|g| g.in_window && !g.answer_closed)
        {
            for id in &g.members {
                let c = &self.state.calls[id];
                if !c.satisfied() {
                    missing.push(Missing {
                        call_id: id,
                        turn: g.turn,
                        policy: c.strategy.as_ref(),
                    });
                }
            }
        }
        let extend = self
            .state
            .groups
            .values()
            .find(|g| g.in_window && g.turn == w.latest_turn)
            .and_then(|g| self.controller_window(g))
            .map_or(self.state.config.extend_ms, |(_, ms)| ms);
        let (extension, placeholders) =
            w.at_boundary(missing, extend, self.state.config.timeout_settle);
        if let Some(next) = extension {
            self.state.window = Some(next);
            self.state.deadlines.set(Kind::Window, "window", next.until);
            self.diagnostics.record(&mut self.effects, "EXTEND", || {
                Trace::new(Trace::window(next)).facts(json!({"window": next}))
            });
            return;
        }
        for id in placeholders {
            let c = &mut self.state.calls[&id];
            c.working = true;
            let body = format!(
                "{} {}",
                c.plan.name,
                MergeWindow::progress(c.sent, c.phase == CallPhase::Dispatching)
            );
            self.deliver(&id, &format!("window-{}", w.cycle), 1, body, None, true);
            self.diagnostics.record(&mut self.effects, "MOCK", || {
                Trace::call(&self.state.calls[&id], Trace::window(w))
            });
        }
        self.close_window();
    }

    fn close_window(&mut self) {
        if let Some(window) = self.state.window {
            self.diagnostics
                .record(&mut self.effects, "WINDOW_CLOSE", || {
                    let members = self
                        .state
                        .groups
                        .values()
                        .filter(|group| group.in_window)
                        .flat_map(|group| &group.members)
                        .collect::<Vec<_>>();
                    let placeholder = format!("window-{}", window.cycle);
                    let mocks = members
                        .iter()
                        .filter(|id| {
                            self.state.calls[**id]
                                .pending
                                .as_ref()
                                .is_some_and(|d| d.key.delivery_id == placeholder)
                        })
                        .collect::<Vec<_>>();
                    let reason = if self.now >= window.until {
                        "timeout"
                    } else {
                        "ready"
                    };
                    Trace::new(reason).facts(json!({
                        "cycle": window.cycle,
                        "start": window.start,
                        "until": window.until,
                        "extended": window.extended,
                        "members": members,
                        "placeholders": mocks,
                        "latestTurn": window.latest_turn
                    }))
                });
        }
        let mut combined = IndexMap::<Option<String>, Vec<String>>::new();
        for group in self.state.groups.values_mut().filter(|g| g.in_window) {
            group.in_window = false;
            if group.answer_closed
                || group.released
                || !group
                    .members
                    .iter()
                    .all(|id| self.state.calls[id].satisfied())
            {
                continue;
            }
            group.released = true;
            combined.entry(group.reply.clone()).or_default().extend(
                group
                    .members
                    .iter()
                    .filter(|id| self.state.calls[*id].pending.is_some())
                    .cloned(),
            );
        }
        for (reply, members) in combined {
            if let Some(entry) = self.state.inputs.add_batch(members, reply) {
                self.diagnostics
                    .record(&mut self.effects, "READY", || Trace::ready(entry));
            }
        }
        if let Some(w) = self.state.window.take() {
            log::trace!(
                "合并窗口结束 cycle={} elapsed_ns={}",
                w.cycle,
                self.now.saturating_sub(w.start)
            );
        }
        self.state.deadlines.remove(Kind::Window, "window");
    }

    fn settle(&mut self) {
        let obsolete: Vec<_> = self
            .state
            .inputs
            .batches()
            .filter(|b| {
                !self
                    .state
                    .active
                    .as_ref()
                    .is_some_and(|r| r.input.key == b.key && r.frozen.is_some())
                    && b.members()
                        .iter()
                        .all(|id| self.state.calls[id].pending.is_none())
            })
            .cloned()
            .collect();
        for batch in obsolete {
            if self
                .state
                .active
                .as_ref()
                .is_some_and(|r| r.input.key == batch.key)
            {
                self.with_active(|this, r| this.revoke(r));
            }
            self.remove_input(&batch);
        }
        let mut wait = self.state.inputs.waiting_user("")
            || self.state.active.as_ref().is_some_and(RoundState::user);
        let mut has_member = false;
        let s = &mut self.state;
        for group in s.groups.values_mut().filter(|g| !g.answer_closed) {
            let complete =
                !group.released && group.members.iter().all(|id| s.calls[id].satisfied());
            let pending = group
                .members
                .iter()
                .filter(|id| s.calls[*id].pending.is_some())
                .cloned();
            match settlement::release(group.released, group.in_window, complete) {
                Release::Following => {
                    for id in pending {
                        if !s.inputs.references(&id) {
                            if let Some(entry) = s.inputs.add_batch(vec![id], group.reply.clone()) {
                                self.diagnostics
                                    .record(&mut self.effects, "READY", || Trace::ready(entry));
                            }
                        }
                    }
                }
                Release::HoldWindow => {
                    has_member = true;
                    wait = true;
                }
                Release::ReadyWindow => has_member = true,
                Release::Group => {
                    group.released = true;
                    if let Some(entry) = s.inputs.add_batch(pending.collect(), group.reply.clone())
                    {
                        self.diagnostics
                            .record(&mut self.effects, "READY", || Trace::ready(entry));
                    }
                }
                Release::Wait => {}
            }
        }
        if s.window.is_some() && (!has_member || !wait) {
            self.close_window();
        }
    }
    fn observe_hold(&mut self, id: &str, previous: Option<DeliveryKey>) {
        let Some(window) = self.state.window else {
            return;
        };
        let Some(call) = self.state.calls.get(id) else {
            return;
        };
        let Some(item) = &call.pending else { return };
        if previous.as_ref() == Some(&item.key) || !self.state.groups[&call.group].in_window {
            return;
        }
        self.diagnostics
            .record(&mut self.effects, "WINDOW_HOLD", || {
                let missing = self
                    .state
                    .groups
                    .values()
                    .filter(|group| group.in_window)
                    .flat_map(|group| &group.members)
                    .filter(|key| !self.state.calls[*key].satisfied())
                    .collect::<Vec<_>>();
                let pending_user = self.state.inputs.waiting_user("")
                    || self.state.active.as_ref().is_some_and(RoundState::user);
                Trace::call(call, "waiting").facts(json!({
                    "cycle": window.cycle,
                    "missing": missing,
                    "key": item.key,
                    "pendingUser": pending_user
                }))
            });
    }

    fn persistence_limit(&self) -> u64 {
        let p = &self.state.config.lifecycle;
        (p.retries as u64 + 1)
            .saturating_mul(
                p.ack_ms
                    .saturating_mul(2)
                    .saturating_add(self.state.config.generation.retry_ms),
            )
            .saturating_add(1)
    }
    fn on_persisted(&mut self, commit: &str, revision: u64, confirmed: bool) {
        if self
            .state
            .writes
            .get(commit)
            .is_none_or(|w| w.revision != revision)
        {
            return;
        }
        let item = self.state.writes.remove(commit).unwrap();
        self.state.deadlines.remove(Kind::Write, commit);
        item.sealed.cancel();
        if confirmed {
            self.state.confirm_revision(revision);
            self.diagnostics.record(&mut self.effects, "PERSISTED", || {
                Trace::new(format!("{commit}/{}", self.state.persisted))
            });
        } else {
            self.diagnostics
                .record(&mut self.effects, "PERSIST_FAILED", || Trace::new(commit));
            self.stream_failure(item.input_id.as_ref(), "PERSIST_FAILED");
            if let Some(target) = item.reply {
                self.seal(&target, "FAILED", "PERSIST_FAILED", "FAILED");
            }
        }
    }
    fn has_work(&self, target: &str) -> bool {
        let s = &self.state;
        s.active
            .as_ref()
            .is_some_and(|r| r.input.reply.as_deref() == Some(target))
            || s.inputs.by_reply(target).next().is_some()
            || s.groups
                .values()
                .filter(|g| g.reply.as_deref() == Some(target))
                .any(|g| {
                    g.members.iter().any(|id| {
                        let call = &s.calls[id];
                        !call.terminal() || call.pending.is_some() || call.following.is_some()
                    })
                })
    }
    fn consider_replies(&mut self) {
        let targets: Vec<_> = self
            .state
            .delegations
            .values()
            .filter(|d| {
                !d.sealed()
                    && d.committed
                    && self.state.persisted >= d.required_revision
                    && !self.state.output.queues.contains_key(&d.target)
            })
            .map(|d| d.target.clone())
            .collect();
        for target in targets {
            let working = self.has_work(&target);
            let d = &mut self.state.delegations[&target];
            if working {
                if !d.reply_intents.is_empty() && !d.stage_sent && !d.needs_input {
                    let reply_fact_count = d.reply_facts.len();
                    let mut facts = d.facts.clone();
                    facts.append(&mut d.reply_facts);
                    self.effects.push(Effect::Reply(ReplyTask {
                        target: target.clone(),
                        receipt: format!("{}/stage", d.receipt),
                        kind: "PROGRESS".into(),
                        reason: "STAGE".into(),
                        facts,
                        delivered: std::mem::take(&mut d.reply_intents),
                        revision: d.required_revision,
                        ticket: 0,
                        reply_fact_count,
                    }));
                    d.stage_sent = true;
                }
                continue;
            }
            let silent = d.silent
                && d.facts.is_empty()
                && d.delivered.is_empty()
                && d.reply_intents.is_empty();
            let reason = if d.needs_input {
                "NEEDS_INPUT"
            } else if silent {
                "SILENT"
            } else {
                ""
            };
            self.seal(&target, "FINAL", reason, "REPLIED");
        }
    }
    fn seal(&mut self, target: &str, kind: &str, reason: &str, status: &str) {
        let s = &mut self.state;
        let Some(d) = s.delegations.get_mut(target).filter(|d| !d.sealed()) else {
            return;
        };
        d.status = status.into();
        let mut delivered: Vec<_> = std::mem::take(&mut d.delivered).into_values().collect();
        if let Some(ack) = s
            .output
            .acknowledgements
            .remove(target)
            .filter(|a| a.confirmed_bytes > 0)
        {
            if let Some(prefix) = d
                .pending_output
                .get(&s.identity.key(ack.epoch))
                .and_then(|text| text.get(..ack.confirmed_bytes))
            {
                delivered.push(prefix.into());
            }
        }
        d.pending_output.clear();
        let mut facts = std::mem::take(&mut d.facts);
        let original = facts.len();
        if kind == "FINAL" {
            delivered.append(&mut d.reply_intents);
            facts.append(&mut d.reply_facts);
        }
        d.terminal = Some(ReplyTask {
            target: target.into(),
            receipt: d.receipt.clone(),
            kind: kind.into(),
            reason: reason.into(),
            reply_fact_count: facts.len() - original,
            facts,
            delivered,
            revision: d.required_revision,
            ticket: 0,
        });
        d.reply_intents.clear();
        d.reply_facts.clear();
        s.deadlines.remove(Kind::Delegation, target);
        let removed: Vec<_> = s.inputs.by_reply(target).cloned().collect();
        for input in removed {
            self.remove_input(&input);
        }
        if self
            .state
            .active
            .as_ref()
            .is_some_and(|r| r.input.reply.as_deref() == Some(target))
        {
            self.with_active(|this, r| {
                this.cancel_model(r, reason);
                this.finish_attempt(r);
            });
        }
        let mut members = Vec::new();
        for g in self
            .state
            .groups
            .values_mut()
            .filter(|g| g.reply.as_deref() == Some(target))
        {
            g.answer_closed = true;
            members.extend(g.members.clone());
        }
        for id in members {
            let c = &self.state.calls[&id];
            if let Some(p) = c.permit.filter(|_| !c.terminal()) {
                self.effects.push(Effect::Cancel(p, reason.into()));
            }
            self.close_answer(&id);
            self.terminal(&id);
        }
        for pending in self
            .state
            .writes
            .values()
            .filter(|w| w.reply.as_deref() == Some(target))
        {
            pending.sealed.cancel();
        }
        self.state.output.queues.shift_remove(target);
        if self.state.output.sending.remove(target) {
            self.effects.push(Effect::WithdrawOutput(target.into()));
        }
        self.post_reply(target);
    }
    fn post_reply(&mut self, target: &str) {
        let d = &mut self.state.delegations[target];
        let Some(mut task) = d.terminal.clone() else {
            return;
        };
        d.attempts += 1;
        task.ticket = d.attempts;
        self.effects.push(Effect::Reply(task));
        self.state.deadlines.set(
            Kind::Reply,
            target,
            after(self.now, self.state.config.lifecycle.ack_ms),
        );
    }
    fn reply_ack(&mut self, target: &str, receipt: &str, status: &str, ticket: u32) {
        let Some(d) = self.state.delegations.get(target) else {
            return;
        };
        if !d.sealed() || d.receipt != receipt || ticket != d.attempts {
            return;
        }
        self.state.deadlines.remove(Kind::Reply, target);
        let applied = matches!(status, "APPLIED" | "DUPLICATE" | "REPLIED");
        if !applied && d.attempts <= self.state.config.lifecycle.retries {
            self.state.deadlines.set(
                Kind::Reply,
                target,
                after(self.now, self.state.config.generation.retry_ms),
            );
            return;
        }
        let d = self.state.delegations.shift_remove(target).unwrap();
        self.state.retired_targets.insert(target.into());
        if applied {
            self.respond(&d.input, &d.status, &d.terminal.unwrap().reason);
        } else {
            self.respond(&d.input, "FAILED", "REPLY_FAILED");
        }
    }
    fn retire_groups(&mut self) {
        let s = &mut self.state;
        s.groups.retain(|_, g| {
            if g.in_window
                || s.writes.contains_key(&g.id)
                || g.reply
                    .as_ref()
                    .is_some_and(|t| s.delegations.contains_key(t))
            {
                return true;
            }
            for id in &g.members {
                let c = &s.calls[id];
                if !c.terminal()
                    || c.pending.is_some()
                    || c.following.is_some()
                    || s.inputs.references(id)
                    || (c.permit.is_some() && !c.stopped)
                {
                    return true;
                }
            }
            for id in &g.members {
                let call = s.calls.shift_remove(id).unwrap();
                s.retired.insert(
                    id.clone(),
                    CallReceipt {
                        group: g.id.clone(),
                        attempt: call.attempt,
                        reports: call.reports,
                    },
                );
            }
            false
        });
    }
    fn lifecycle(&mut self) {
        if self.state.config.da {
            self.consider_replies();
        }
        self.retire_groups();
        let s = &mut self.state;
        let idle = s.active.is_none()
            && s.inputs.is_empty()
            && s.writes.is_empty()
            && s.output.queues.is_empty()
            && s.calls.values().all(CallState::terminal)
            && s.delegations.is_empty();
        if !idle {
            s.idle_since = None;
            s.deadlines.remove(Kind::Idle, "idle");
        } else if s.draining {
            self.close("drained");
        } else if s.idle_since.is_none() {
            self.diagnostics.record(&mut self.effects, "QUIET", || {
                Trace::new("settled")
                    .facts(json!({"revision": s.snapshot.revision, "persisted": s.persisted}))
            });
            s.idle_since = Some(self.now);
            if s.config.da {
                s.deadlines.set(
                    Kind::Idle,
                    "idle",
                    after(self.now, s.config.lifecycle.idle_ms),
                );
            }
        }
    }
    fn close(&mut self, reason: &str) {
        let targets: Vec<_> = self.state.delegations.keys().cloned().collect();
        for t in targets {
            self.seal(&t, "CANCELLED", reason, "CANCELLED");
        }
        if let Some(r) = &self.state.active {
            r.authority.revoked.cancel();
        }
        for c in self.state.calls.values_mut() {
            c.revoke_projection();
        }
        self.state.closed = true;
        self.diagnostics
            .record(&mut self.effects, "CLOSED", || Trace::new(reason));
        self.effects.push(Effect::Closed(reason.into()));
    }
}
