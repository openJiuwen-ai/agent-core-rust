//! 每代仅一个邮箱任务可进入 step。按到达时间处理输入，异步结果携带原来的代和轮次。
//! 轮次和工具转换同步借用同一个循环，沿用当前事件的时钟、序号和有序副作用队列。

use super::{
    super::session_api::*,
    archive_context_engine::{Approval, ArchiveTask},
    call_state::CallState,
    commit_draft::{CommitDraft, Conflict},
    context_engine::ContextEngine,
    deadline_index::{Entry, Kind},
    effect::{Diagnostics, Effect, ExecutionTask, SendFrame, Step, Trace},
    loop_event::{Envelope, LoopEvent},
    merge_window::{MergeWindow, Missing},
    pending_input::PendingInput,
    preemption::{self, Disposition},
    round_state::{Phase, Proposal, RoundState},
    session_state::SessionState,
    settlement::{self, Release},
    tool_group::ToolGroup,
    tool_policy::{self, Decision},
    values::*,
};
use serde_json::json;
use std::{collections::HashSet, sync::Arc};
use tokio_util::sync::CancellationToken;

// 文件名与 Java 同包类对应。作为循环的私有子模块，两个实现无需向邮箱暴露可变状态。
#[path = "round_transitions.rs"]
mod round_transitions;
#[path = "tool_transitions.rs"]
mod tool_transitions;

pub(super) struct AsyncReactLoop {
    pub(super) state: SessionState,
    context: Arc<ContextEngine>,
    effects: Vec<Effect>,
    diagnostics: Diagnostics,
    await_follow_ups: bool,
    now: Time,
    seq: u64,
    next_projection: u64,
    next_proposal: u64,
}

impl AsyncReactLoop {
    pub(super) fn new(
        state: SessionState,
        context: Arc<ContextEngine>,
        observed: bool,
        await_follow_ups: bool,
    ) -> Self {
        Self {
            diagnostics: Diagnostics::new(&state.identity, observed),
            state,
            context,
            effects: vec![],
            await_follow_ups,
            now: 0,
            seq: 0,
            next_projection: 0,
            next_proposal: 0,
        }
    }

    pub(super) fn step(&mut self, envelope: Envelope) -> Step {
        self.diagnostics.receive(envelope.seq, envelope.at);
        self.now = envelope.at;
        self.seq = envelope.seq;
        let reported = if self.diagnostics.enabled() && !self.state.windows.is_empty() {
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
            self.complete_inputs();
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

    fn complete_inputs(&mut self) {
        if self.state.completions.is_empty() || self.state.closed {
            return;
        }
        let pending = self.state.pending_inputs();
        let ready: Vec<_> = self
            .state
            .completions
            .keys()
            .filter(|id| !pending.contains(id))
            .cloned()
            .collect();
        for id in ready {
            if let Some(receipt) = self.state.completions.shift_remove(&id) {
                self.effects.push(Effect::Settled(receipt));
            }
        }
    }

    fn record_failure(&mut self, id: Option<&String>, reason: &str) {
        if let Some(receipt) = id
            .and_then(|id| self.state.completions.get_mut(id))
            .filter(|r| r.status == "COMMITTED")
        {
            receipt.status = "FAILED".into();
            receipt.reason = reason.to_owned();
        }
    }

    fn cancel_request(&mut self, id: &str, reason: &str) -> bool {
        let applied = self.cancel_input(id, reason);
        if !self.state.completions.contains_key(id) {
            return applied;
        }
        // 冻结的批次可能还有别人的工具。先撤销本轮，再只关闭被取消输入的交付。
        let state = &self.state;
        let owns = |key: &String| {
            let group = &state.groups[&state.calls[key].group];
            group
                .input_attributes
                .get("inputId")
                .is_some_and(|owner| owner == id)
        };
        let frozen = state
            .active
            .as_ref()
            .is_some_and(|r| r.input.members().iter().any(owns));
        let members = state
            .calls
            .keys()
            .filter(|key| owns(key))
            .cloned()
            .collect::<Vec<_>>();
        if frozen {
            self.with_active(|this, r| this.revoke(r));
        }
        let cancelled = applied || !members.is_empty();
        for member in members {
            self.close_answer(&member);
            self.cancel_tool(&member, reason);
        }
        if let Some(receipt) = self
            .state
            .completions
            .get_mut(id)
            .filter(|r| cancelled && r.status == "COMMITTED")
        {
            receipt.status = "CANCELLED".into();
            receipt.reason = reason.to_owned();
        }
        cancelled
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
            Evaluate(input, deadline, reply) => {
                if reply.is_closed() {
                    return;
                }
                // 只读判定使用独立的轮次标识，不占用业务轮序号，也不抢占 active。
                let state = &self.state;
                let view = View {
                    scope: state.identity.scope.clone(),
                    generation: state.identity.generation,
                    epoch: self.seq.wrapping_neg(),
                    revision: state.snapshot.revision,
                    definition_version: state.config.version,
                    catalog_revision: state.catalog.revision,
                    source: "U".into(),
                    origin_id: input.input_id.clone(),
                    output_target: state.identity.scope.session_id.clone(),
                    segment_seq: 0,
                    history: state.snapshot.history.clone(),
                    environment: {
                        let mut env = input.attributes;
                        env.insert("inputId".into(), input.input_id.clone());
                        env
                    },
                };
                let frozen = Frozen {
                    view,
                    items: vec![Message::user(input.input_id, input.text)],
                    cut_seq: self.seq,
                    deadline,
                };
                let permit = self.state.reserve(Resource::Model);
                self.effects
                    .push(Effect::Evaluate(Arc::new(frozen), permit, reply));
            }
            #[cfg(test)]
            History(reply) => {
                let _ = reply.send(self.state.snapshot.history.clone().into());
            }
            #[cfg(test)]
            Reconfigured(config) => self.state.config = config,
            Input(input) => self.arrival(input),
            Cancel(req, target, reason) => {
                let applied = self.cancel(&target, &reason);
                let Some(req) = req else { return };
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
            Withdrawn(p) => self.on_withdrawn(p),
            Stopped(p) => self.on_stopped(p),
            Reported(call, report, digest) => self.record(call, report, digest),
            Projected(projection) => self.projected(projection),
            Archived(key, result) => self.with_active(|this, r| this.archived(r, &key, result)),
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
            Target::Input(id) => self.cancel_request(id, reason),
            Target::Delegation(id) => self.cancel_delegation(id, reason),
            Target::Call(id) => self.cancel_tool(id, reason),
        }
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
            definition_version: input.config.version,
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
        input.deadline = input.deadline.min(after(self.now, input.config.round_ms));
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
                (user.awaiting_tool_answer && !input.config.interrupt_prefix.is_empty())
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
        let until = input.deadline.min(after(self.now, input.config.prepare_ms));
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
                    .min(after(self.now, r.input.config.capacity_ms));
                self.effects.push(Effect::Reserve(p));
            }
        } else if r.phase == Phase::WaitModel && r.granted {
            self.freeze(r);
        }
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
            let raw = r
                .effective_attributes
                .get("query")
                .unwrap_or(&user.event.text);
            let annotated = user.awaiting_tool_answer
                && r.view
                    .environment
                    .get("annotateInterrupt")
                    .is_some_and(|v| v == "true");
            let prefix = if user.answering_tools || annotated {
                r.input.config.interrupt_prefix.as_str()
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

    fn challenge(&mut self, r: &mut RoundState) {
        if r.phase == Phase::Archiving {
            return;
        }
        if !self.state.inputs.has_challenger(&r.input.key) {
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
        if r.phase == Phase::Archiving {
            self.fail(r, "CANCELLED", reason);
            return;
        }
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
            Disposition::Restore => {
                if let Some(batch) = self.state.inputs.get_mut(&r.input.key) {
                    batch.restored_unspoken = r.frozen.is_some() && !r.claimed.is_empty();
                }
                self.revoke(r);
            }
            Disposition::End => self.fail(r, "CANCELLED", reason),
        }
    }

    fn finish_attempt(&mut self, r: &mut RoundState) {
        self.clear_candidates(r);
        self.state.deadlines.remove(Kind::Protect, "protect");
        self.state.deadlines.remove(Kind::Round, "active");
        r.authority.revoked.cancel();
        r.proposal = None;
        if matches!(r.phase, Phase::Finalizing | Phase::Archiving)
            && !self.state.commits.contains_key(&r.commit)
        {
            self.effects.push(Effect::ReleaseGroup(r.commit.clone()));
        }
        r.phase = Phase::Ended;
    }

    fn request_archive(
        &mut self,
        r: &mut RoundState,
        draft: CommitDraft,
        interrupted: bool,
        notify_interruption: bool,
    ) {
        if self.now >= r.input.deadline {
            return self.fail(r, "FAILED", "ROUND_TIMEOUT");
        }
        self.clear_candidates(r);
        self.state.deadlines.remove(Kind::Protect, "protect");
        r.protect_until = None;
        self.next_proposal += 1;
        let key = Arc::new(ArchiveKey {
            scope: r.view.scope.clone(),
            generation: r.view.generation,
            epoch: r.view.epoch,
            commit_id: r.commit.clone(),
            base_revision: r.view.revision,
            proposal: self.next_proposal,
            definition_version: r.view.definition_version,
        });
        r.proposal = Some(Proposal {
            key: key.clone(),
            original: draft.answer,
            interrupted,
            notify_interruption,
        });
        r.phase = Phase::Archiving;
        r.stage_deadline = r
            .input
            .deadline
            .min(after(self.now, self.state.config.after_ms));
        self.effects.push(Effect::Archive(Box::new(ArchiveTask {
            key,
            draft: draft.write,
            origin: r.view.clone(),
            authority: r.begin(),
        })));
    }

    fn archived(&mut self, r: &mut RoundState, key: &ArchiveKey, result: Approval) {
        let Some(proposal) = &r.proposal else { return };
        if *proposal.key != *key || r.authority.revoked.is_cancelled() {
            return;
        }
        r.authority.revoked.cancel();
        if self.now >= r.input.deadline {
            return self.fail(r, "FAILED", "ROUND_TIMEOUT");
        }
        if self.state.snapshot.revision != key.base_revision
            || r.view.definition_version != key.definition_version
            || self.state.inputs.get(&r.input.key).is_none()
        {
            return self.fail(r, "FAILED", "ARCHIVE_CONFLICT");
        }
        let proposal = r.proposal.take().expect("checked proposal");
        self.publish_round(
            r,
            proposal.original,
            proposal.interrupted,
            proposal.notify_interruption,
            Some(result),
        );
    }

    fn commit_round(&mut self, r: &mut RoundState, answer: Answer, interrupted: bool) {
        if r.proposal.is_some() {
            return;
        }
        let notify = interrupted && !(r.phase == Phase::Finalizing && r.interrupted_by == "DENIED");
        self.publish_round(r, answer, interrupted, notify, None);
    }

    fn publish_round(
        &mut self,
        r: &mut RoundState,
        answer: Answer,
        interrupted: bool,
        notify_interruption: bool,
        approval: Option<Approval>,
    ) {
        if let Some(receipt) = self.state.commits.get(&r.commit) {
            let duplicate = receipt.matches(&self.state.snapshot, &answer);
            self.diagnostics.record(&mut self.effects, "REPLAY", || {
                Trace::round(r, if duplicate { "DUPLICATE" } else { "CONFLICT" })
            });
            if !duplicate {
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
        if let Some(result) = approval {
            let invalid = match result {
                Ok(rows) => (!draft.approve(rows)).then_some("INVALID"),
                Err(reason) => Some(reason),
            };
            if let Some(reason) = invalid {
                self.diagnostics
                    .record(&mut self.effects, "ARCHIVE_FALLBACK", || {
                        Trace::round(r, reason)
                    });
            }
        } else if self.context.archive.is_some() {
            return self.request_archive(r, draft, interrupted, notify_interruption);
        }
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
                    after(self.now, r.input.config.budget(&p.name)),
                )
            })
            .collect();
        let group = ToolGroup {
            id: r.commit.clone(),
            config: r.input.config.clone(),
            turn: revision,
            source: r.view.source.clone(),
            reply: r.input.reply.clone(),
            members: plans.iter().map(|c| c.plan.call_id.clone()).collect(),
            input_attributes: self.binding(r),
            from_matcher: r.matched,
            in_window: false,
            released: false,
            restored_deadline: Time::MAX,
            answer_closed: false,
        };
        let mut intents = Vec::new();
        if notify_interruption {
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
            let receipt = Receipt::new(&r.view.origin_id, "COMMITTED", "", revision);
            if self.await_follow_ups {
                self.state
                    .completions
                    .insert(r.view.origin_id.clone(), receipt.clone());
            }
            intents.push(Effect::Response(receipt));
        }
        // 先完成所有可能失败的校验。以下发布区间不挂起，也不调用外部异步端口。
        self.state.snapshot =
            match self
                .context
                .add_messages(&self.state.snapshot, &mut draft.write, &r.view)
            {
                Ok(snapshot) => snapshot,
                Err(_) => return self.fail(r, "FAILED", "ARCHIVE_PUBLICATION_FAILED"),
            };
        self.state.last_answer_blank = draft.answer.text.trim().is_empty();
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
            self.register_window(group, r.input.user().map(|u| &u.event));
        }
        if r.user() {
            // 拒识、纯文本和无关计划都不能把重合并资格留给更晚的一轮。
            self.state.inputs.clear_restored();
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
            CommitReceipt::accepted(
                self.state.snapshot.history.len() - 1,
                &draft.answer,
                self.context.archive.is_some(),
            ),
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
        let config = &self.state.groups[&c.group].config;
        if c.phase == CallPhase::Registered && config.concurrent_policy {
            let b2_ms = config.b2_ms;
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
                let mut need_settlement = false;
                for old in cancel {
                    self.cancel_call(&old, "B1", plan.as_ref().map(|call| (call, &strategy)));
                    need_settlement |= self.state.calls[&old].terminal();
                }
                // 排队调用同步终止后，同组结果可能已齐，不能等下一条回调才放行。
                if need_settlement {
                    self.settle();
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
                    .set(Kind::B2, &id, after(self.now, b2_ms));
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
                    "budgetMs": group.config.budget(&c.plan.name),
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
                attributes: group.input_attributes.clone(),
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
                c.reset_attempt(&mut self.effects);
            }
            self.state.deadlines.remove(Kind::B2, &id);
            c.phase = CallPhase::WaitCapacity;
            c.permit = Some(permit);
            self.effects.push(Effect::Reserve(permit));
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
            Kind::Window => {
                if let Ok(version) = id.parse() {
                    self.window_due(version);
                }
            }
            Kind::Input => self.expire_input(id),
            Kind::Delegation => self.seal(id, "FAILED", "TIMEOUT", "TIMEOUT"),
            Kind::Write => self.write_due(id),
            Kind::Output => {
                if let Some(head) = self.state.output.queues.get(id).and_then(|q| q.front()) {
                    self.effects.push(Effect::WithdrawOutput(id.into()));
                    self.on_sent(id, head.view.epoch, head.seq, "UNKNOWN".into());
                }
            }
            Kind::Reply => self.reply_due(id),
            Kind::Drain => self.close("drain timeout"),
            Kind::Idle => {
                if self.state.idle_since.is_some() {
                    self.close("idle");
                }
            }
            Kind::Round => self.with_active(|this, r| {
                if let Some(proposal) = &r.proposal {
                    let key = proposal.key.clone();
                    this.archived(r, &key, Err("TIMEOUT"));
                } else {
                    this.stage_failure(r, true);
                }
            }),
            Kind::Protect => self.with_active(|this, r| {
                if this.state.inputs.has_challenger(&r.input.key) {
                    this.interrupt(r, "PREEMPTED", true);
                } else {
                    r.protect_until = None;
                }
            }),
            Kind::Candidate => self.with_active(|this, r| this.candidate_due(r, id)),
            Kind::Race => self.with_active(Self::race_due),
            Kind::UserRetry | Kind::BatchRetry => self.input_retry_due(id, entry.at),
        }
    }

    fn window_due(&mut self, version: u64) {
        let Some(current) = self.state.windows.get_mut(&version) else {
            return;
        };
        let w = current.timing;
        let mut missing = Vec::new();
        for g in self
            .state
            .groups
            .values()
            .filter(|g| g.in_window_for(version) && !g.answer_closed)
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
        let (extension, placeholders) = w.at_boundary(
            missing,
            current.config.extend_ms,
            current.config.timeout_settle,
        );
        if let Some(next) = extension {
            current.timing = next;
            self.state
                .deadlines
                .set(Kind::Window, &version.to_string(), next.until);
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
        self.close_window(version);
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
        let s = &mut self.state;
        let wait = !s.windows.is_empty()
            && (s.inputs.waiting_user("") || s.active.as_ref().is_some_and(RoundState::user));
        let mut held = HashSet::new();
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
                            if let Some(entry) =
                                s.inputs
                                    .add_batch(vec![id], group.reply.clone(), &group.config)
                            {
                                self.diagnostics
                                    .record(&mut self.effects, "READY", || Trace::ready(entry));
                            }
                        }
                    }
                }
                Release::HoldWindow => {
                    held.insert(group.config.version);
                }
                Release::ReadyWindow if wait => {
                    held.insert(group.config.version);
                }
                Release::Group => {
                    group.released = true;
                    if let Some(entry) =
                        s.inputs
                            .add_batch(pending.collect(), group.reply.clone(), &group.config)
                    {
                        self.diagnostics
                            .record(&mut self.effects, "READY", || Trace::ready(entry));
                    }
                }
                Release::ReadyWindow | Release::Wait => {}
            }
        }
        let ready: Vec<_> = s
            .windows
            .keys()
            .copied()
            .filter(|version| !held.contains(version))
            .collect();
        for version in ready {
            self.close_window(version);
        }
    }
}
