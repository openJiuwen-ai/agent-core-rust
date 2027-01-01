//! 单步内的输入、模型仲裁、输出和持久化确认。冻结和提交由会话循环统一完成。

use super::super::{
    super::session_api::*,
    commit_draft,
    deadline_index::Kind,
    delegation_state::DelegationState,
    effect::{Effect, SendFrame, Trace},
    loop_event::{LoopEvent, Stage},
    output_buffer::Acknowledgement,
    pending_input::PendingInput,
    received_input::ReceivedInput,
    round_state::{Phase, RoundState},
    values::*,
};
use super::AsyncReactLoop;
use serde_json::json;
use std::sync::{atomic::Ordering, Arc};

impl AsyncReactLoop {
    pub(super) fn arrival(&mut self, input: Input) {
        if input.reply_to.as_ref().is_some_and(|k| {
            self.state.delegations.contains_key(k) || self.state.retired_targets.contains(k)
        }) {
            self.respond(&input.input_id, "REJECTED", "duplicate reply target");
            return;
        }
        if input.may_preempt() {
            let active = self
                .state
                .active
                .as_ref()
                .map_or("", |r| r.input.key.as_str());
            if let Some(old) = self.state.inputs.waiting_retry(active).cloned() {
                self.end_waiting(&old, "CANCELLED", "PREEMPTED");
            }
        }
        let deadline = after(self.now, input.remaining_ms());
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
        let key = self
            .state
            .inputs
            .add_user(arrival, self.state.config.clone());
        self.state.deadlines.set(Kind::Input, &key, deadline);
    }

    fn awaiting_tool_answer(&self) -> bool {
        self.state.snapshot.history.last().is_some_and(|m| {
            m.role == "A"
                && self.state.last_answer_blank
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

    pub(super) fn cancel_input(&mut self, id: &str, reason: &str) -> bool {
        if self
            .state
            .active
            .as_ref()
            .is_some_and(|r| r.user() && r.view.origin_id == id)
        {
            self.with_active(|this, r| this.interrupt(r, reason, false));
        } else if let Some(pending) = self.state.inputs.user(id).cloned() {
            self.end_waiting(&pending, "CANCELLED", reason);
        } else {
            return false;
        }
        true
    }

    pub(super) fn end_waiting(&mut self, input: &PendingInput, status: &str, reason: &str) {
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

    pub(super) fn expire_input(&mut self, key: &str) {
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
            self.record_failure(view.environment.get("inputId"), "expired");
            self.effects
                .push(Effect::End(view.into(), "expired".into()));
            if let Some(target) = input.reply {
                self.seal(&target, "FAILED", "expired", "TIMEOUT");
            }
        }
    }

    pub(super) fn input_retry_due(&mut self, id: &str, at: Time) {
        let Some((key, _)) = id.rsplit_once('/') else {
            return;
        };
        if let Some(p) = self.state.inputs.get_mut(key) {
            if p.retry_key() == id && p.retry_at == Some(at) && self.now < p.deadline {
                p.retry_at = None;
            }
        }
    }

    pub(super) fn original_attributes(&self, input: &PendingInput) -> Attributes {
        if let Some(user) = input.user() {
            // 改写完成前只继承投递标识，删除业务属性后应能重新看到快照中的值。
            let mut attrs: Attributes = user
                .event
                .attributes
                .iter()
                .filter(|(k, _)| Input::routing_attribute(k))
                .map(|(k, v)| (k.clone(), v.clone()))
                .collect();
            attrs.insert("inputId".into(), user.event.input_id.clone());
            return attrs;
        }
        // 只改变查找方向，不改变按工具组提交顺序冻结的回执。
        let mut pending = input
            .members()
            .iter()
            .filter_map(|id| self.state.calls.get(id))
            .filter(|call| call.pending.is_some());
        let owner = if input.config.merge_bind_latest_input {
            pending.next_back()
        } else {
            pending.next()
        };
        owner
            .map(|c| self.state.groups[&c.group].input_attributes.clone())
            .unwrap_or_default()
    }

    pub(super) fn binding(&self, r: &RoundState) -> Attributes {
        let Some(user) = r.input.user() else {
            return self.original_attributes(&r.input);
        };
        let mut attrs = r.effective_attributes.clone();
        attrs.insert("inputId".into(), user.event.input_id.clone());
        attrs
    }

    pub(super) fn exhausted(&mut self, r: &mut RoundState) -> bool {
        if self.state.iterations < self.state.config.max_iterations || self.prepared_batch(r) {
            return false;
        }
        self.fail(r, "FAILED", "ITERATION_LIMIT");
        self.state.limit_reported = true;
        true
    }

    pub(super) fn prepared_batch(&self, r: &RoundState) -> bool {
        !r.user()
            && r.input.members().iter().all(|id| {
                self.state.calls[id]
                    .pending
                    .as_ref()
                    .is_none_or(|d| d.message.prepared_text.is_some())
            })
    }

    pub(super) fn round_event(&mut self, r: &mut RoundState, event: LoopEvent) {
        use LoopEvent::*;
        let epoch = r.view.epoch;
        match event {
            Prepared(e, rev, mut env, effective)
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
                if let Some(user) = r.input.user() {
                    env.extend(effective.clone());
                    r.effective_attributes = if effective.is_empty() {
                        user.event.attributes.clone()
                    } else {
                        effective
                    };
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

    pub(super) fn run_candidates(&mut self, r: &mut RoundState) {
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

    pub(super) fn candidate_due(&mut self, r: &mut RoundState, id: &str) {
        self.diagnostics
            .record(&mut self.effects, "CANDIDATE_TIMEOUT", || {
                Trace::round(r, id).facts(json!({
                    "timeoutMs": self.state.config.generation.matcher_ms,
                    "bufferedFrames": r.frames.len()
                }))
            });
        // 仅候选自身超时可放行。整轮耗尽、显式拒绝和回调异常仍走原来的失败路径。
        let result = if self.now < r.input.deadline
            && self
                .state
                .config
                .generation
                .pass_on_matcher_timeout
                .contains(id)
        {
            Ok(Match::Miss)
        } else {
            Err(PortError::invalid("matcher timeout"))
        };
        self.candidate_result(r, id.into(), result)
    }

    pub(super) fn race_due(&mut self, r: &mut RoundState) {
        self.diagnostics
            .record(&mut self.effects, "RACE_TIMEOUT", || {
                let pending = self
                    .state
                    .config
                    .generation
                    .race
                    .iter()
                    .filter(|name| r.pending.contains(*name))
                    .collect::<Vec<_>>();
                Trace::round(r, "").facts(json!({"pending": pending}))
            });
        self.decide(r, true);
    }

    pub(super) fn clear_candidates(&mut self, r: &mut RoundState) {
        for name in r.pending.drain() {
            self.state.deadlines.remove(Kind::Candidate, &name);
        }
        r.candidates.clear();
        self.state.deadlines.remove(Kind::Race, "race");
    }

    pub(super) fn cancel_model(&mut self, r: &mut RoundState, reason: &str) {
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

    pub(super) fn enqueue(&mut self, r: &mut RoundState, text: String) {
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

    pub(super) fn send_next(&mut self) {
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

    pub(super) fn on_sent(&mut self, target: &str, epoch: u64, seq: u64, status: String) {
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
            self.record_failure(head.view.environment.get("inputId"), "OUTPUT_FAILED");
        }
    }

    pub(super) fn stage_failure(&mut self, r: &mut RoundState, retryable: bool) {
        match r.phase {
            Phase::Preparing => self.failure(r, "PREPARE_FAILED", retryable),
            Phase::WaitModel => self.failure(r, "CAPACITY_FAILED", retryable),
            Phase::Running => self.model_failed(r, "MODEL_FAILED", retryable),
            Phase::Finalizing => self.failure(r, "FINALIZE_FAILED", retryable),
            Phase::Archiving | Phase::Ended => {}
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
        if r.user() && self.state.inputs.has_challenger(&r.input.key) {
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
            .push(Effect::Fallback(r.frozen(), reason.into(), r.begin()));
    }

    pub(super) fn revoke(&mut self, r: &mut RoundState) {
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

    fn discard_batch(&mut self, input: &PendingInput) {
        for id in input.members() {
            if let Some(c) = self.state.calls.get_mut(id) {
                c.pending = c.following.take();
            }
        }
    }

    pub(super) fn fail(&mut self, r: &mut RoundState, status: &str, reason: &str) {
        self.cancel_model(r, reason);
        self.remove_input(&r.input);
        if r.user() && r.input.reply.is_none() {
            self.respond(&r.view.origin_id, status, reason);
            if r.phase == Phase::Archiving && r.output.cursor > 0 {
                self.effects
                    .push(Effect::End(r.view.clone(), reason.into()));
            }
        }
        if !r.user() {
            self.record_failure(r.view.environment.get("inputId"), reason);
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

    pub(super) fn finalize(&mut self, r: &mut RoundState, answer: Answer) {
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

    pub(super) fn persistence_limit(&self) -> u64 {
        let p = &self.state.config.lifecycle;
        (p.retries as u64 + 1)
            .saturating_mul(
                p.ack_ms
                    .saturating_mul(2)
                    .saturating_add(self.state.config.generation.retry_ms),
            )
            .saturating_add(1)
    }

    pub(super) fn on_persisted(&mut self, commit: &str, revision: u64, confirmed: bool) {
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
            self.record_failure(item.input_id.as_ref(), "PERSIST_FAILED");
            if let Some(target) = item.reply {
                self.seal(&target, "FAILED", "PERSIST_FAILED", "FAILED");
            }
        }
    }

    pub(super) fn write_due(&mut self, id: &str) {
        if let Some(w) = self.state.writes.get(id) {
            self.on_persisted(id, w.revision, false);
        }
    }
}
