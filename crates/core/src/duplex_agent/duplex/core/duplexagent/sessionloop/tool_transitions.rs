//! 单步内的工具报告、结果批次和委派回复。外部调用只登记为待执行的副作用。

use super::super::{
    super::session_api::*,
    call_state::CallState,
    deadline_index::Kind,
    effect::{Effect, Projection, ReplyTask, Trace},
    loop_event::{Projected, ProjectionStage},
    merge_window::MergeWindow,
    pending_input::PendingInput,
    round_state::RoundState,
    session_state::Window,
    settlement::{self, Action},
    tool_group::ToolGroup,
    tool_policy,
    values::*,
};
use super::AsyncReactLoop;
use indexmap::IndexMap;
use serde_json::json;
use std::sync::Arc;

impl AsyncReactLoop {
    pub(super) fn on_withdrawn(&mut self, p: Permit) {
        if let Some(c) = self.state.calls.values_mut().find(|c| c.permit == Some(p)) {
            c.permit = None;
            let id = c.plan.call_id.clone();
            if !c.terminal() {
                self.terminal(&id);
            }
        }
    }

    pub(super) fn on_stopped(&mut self, p: Permit) {
        if let Some(c) = self.state.calls.values_mut().find(|c| c.permit == Some(p)) {
            c.stopped = true;
            self.diagnostics
                .record(&mut self.effects, "TOOL_STOPPED", || {
                    Trace::call(c, &c.plan.name)
                        .facts(json!({"attempt": c.attempt, "permit": p.number}))
                });
        }
    }

    pub(super) fn cancel_delegation(&mut self, id: &str, reason: &str) -> bool {
        let Some(t) = self
            .state
            .delegations
            .values()
            .find(|d| d.input == id && !d.sealed())
            .map(|d| d.target.clone())
        else {
            return false;
        };
        self.seal(&t, "CANCELLED", reason, "CANCELLED");
        true
    }

    pub(super) fn cancel_tool(&mut self, id: &str, reason: &str) -> bool {
        let Some(call) = self.state.calls.get(id) else {
            return false;
        };
        if call.terminal() {
            return false;
        }
        if call.final_fact {
            // 远端已结束，但投影尚未确认。只撤销本地授权，不能再次取消远端。
            self.close_answer(id);
            self.terminal(id);
            self.diagnostics.record(&mut self.effects, "CANCEL", || {
                Trace::call(&self.state.calls[id], reason).facts(json!({"projection":true}))
            });
        } else {
            self.cancel_call(id, reason, None);
        }
        true
    }

    pub(super) fn cancel_call(
        &mut self,
        id: &str,
        reason: &str,
        challenger: Option<(&Call, &Strategy)>,
    ) {
        let c = &mut self.state.calls[id];
        if !c.blocks_dispatch() || c.phase == CallPhase::CancelRequested {
            return;
        }
        c.revoke_projection(&mut self.effects);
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
        c.revoke_projection(&mut self.effects);
        c.phase = CallPhase::Terminal;
        c.retry_cause = None;
        for k in [Kind::Call, Kind::B2, Kind::Retry] {
            self.state.deadlines.remove(k, id);
        }
    }

    pub(super) fn local_failure(&mut self, id: &str, reason: String) {
        self.terminal(id);
        let c = &self.state.calls[id];
        if !c.answer_closed && !self.state.groups[&c.group].answer_closed {
            self.deliver(id, "failure", 1, reason, None, false);
        }
    }

    pub(super) fn record(&mut self, call: Arc<Invocation>, report: Report, digest: ReportDigest) {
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
            self.effects.push(Effect::Accepted(call.clone(), key));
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
        c.revoke_projection(&mut self.effects);
        c.final_fact = terminal;
        if terminal {
            self.state.deadlines.remove(Kind::Retry, id);
            c.retry_cause = None;
            c.phase = CallPhase::InFlight;
        }
        self.next_projection += 1;
        let task = Arc::new(Projection {
            id: self.next_projection,
            call,
            fact,
            authority: Authority::new(c.deadline),
            exception,
            progress_reply: progress_reply.map(Box::new),
        });
        c.stage = Some(ProjectionStage::Projecting);
        c.projecting = Some(task.clone());
        self.effects.push(Effect::Project(task));
    }

    pub(super) fn projected(&mut self, event: Projected) {
        let task = &event.task;
        let call = &task.call;
        let id = &call.plan.call_id;
        let Some(c) = self.state.calls.get_mut(id) else {
            return;
        };
        if c.stage != Some(event.stage)
            || c.projecting.as_ref().is_none_or(|p| !Arc::ptr_eq(p, task))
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
            c.revoke_projection(&mut self.effects);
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
            if event.stage != ProjectionStage::Projecting {
                return;
            }
            c.stage = Some(ProjectionStage::Confirming);
            self.effects.push(Effect::Confirm(event));
            return;
        }
        task.authority.revoked.cancel();
        c.projecting = None;
        c.stage = None;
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

    pub(super) fn close_answer(&mut self, id: &str) {
        let claimed = self.claimed(id);
        let c = &mut self.state.calls[id];
        c.answer_closed = true;
        c.following = None;
        if !claimed {
            c.pending = None;
        }
    }

    pub(super) fn deliver(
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

    pub(super) fn register_window(&mut self, mut group: ToolGroup, user: Option<&Input>) {
        if let Some(id) = group.members.iter().find(|id| {
            self.state.calls[*id]
                .strategy
                .as_ref()
                .is_some_and(|p| MergeWindow::eligible(&group.config, &group.source, p))
        }) {
            group.in_window = true;
            self.state.window_cycle += 1;
            // 开窗时一起固定两个时长。后来的纯文本输入不能改写在途窗口。
            let config = &group.config;
            let window = MergeWindow::open(
                self.state.window_cycle,
                group.turn,
                self.now,
                config.window_ms,
            );
            self.state
                .deadlines
                .set(Kind::Window, &config.version.to_string(), window.until);
            self.state.windows.insert(
                config.version,
                Window {
                    timing: window,
                    config: config.clone(),
                },
            );
            self.diagnostics.record(&mut self.effects, "WINDOW", || {
                Trace::call(&self.state.calls[id], Trace::window(window))
                    .facts(json!({"window": window}))
            });
        }
        if let Some(tool) = user.and_then(|u| u.attributes.get(Input::REJOIN_TOOL)) {
            self.rejoin_unspoken(&group, tool);
        }
        self.state.groups.insert(group.id.clone(), group);
    }

    // 仅让同一配置版本下的整批终态回执重入窗口，不派发工具、不提前消费。
    fn rejoin_unspoken(&mut self, next: &ToolGroup, tool: &str) {
        let version = next.config.version;
        let Some(window) = self.state.windows.get(&version) else {
            return;
        };
        if !next.in_window
            || next.reply.is_some()
            || tool.trim().is_empty()
            || next
                .members
                .iter()
                .any(|id| self.state.calls[id].plan.name != tool)
        {
            return;
        }
        let boundary = after(window.timing.until, window.config.extend_ms);
        let restored: Vec<_> = self
            .state
            .inputs
            .batches()
            .filter(|b| {
                b.restored_unspoken
                    && b.reply.is_none()
                    && b.deadline > boundary
                    && b.retry_at.is_none()
                    && b.attempt == 0
            })
            .cloned()
            .collect();
        for batch in restored {
            let Some(groups) = self.rejoin_groups(&batch, tool, version) else {
                continue;
            };
            self.remove_input(&batch);
            for id in groups {
                let group = &mut self.state.groups[&id];
                group.released = false;
                group.in_window = true;
                group.restored_deadline = batch.deadline;
            }
            self.diagnostics.record(&mut self.effects, "REJOIN", || {
                Trace::new(&batch.key).facts(json!({"members":batch.members(),"turn":next.turn}))
            });
        }
    }

    fn rejoin_groups(
        &self,
        batch: &PendingInput,
        tool: &str,
        version: u64,
    ) -> Option<indexmap::IndexSet<String>> {
        let mut groups = indexmap::IndexSet::new();
        let members: std::collections::HashSet<_> = batch.members().iter().collect();
        for id in batch.members() {
            let call = self.state.calls.get(id)?;
            if !call.terminal()
                || call.following.is_some()
                || call.pending.as_ref()?.message.progress
                || call.answer_closed
                || call.plan.name != tool
                || !call.strategy.as_ref()?.policy.window_eligible
            {
                return None;
            }
            if !groups.insert(call.group.clone()) {
                continue;
            }
            let group = self.state.groups.get(&call.group)?;
            if group.config.version != version
                || !group.released
                || group.answer_closed
                || group.reply.is_some()
                || group.source != "U"
                || group.members.iter().any(|k| !members.contains(k))
            {
                return None;
            }
        }
        Some(groups)
    }

    pub(super) fn close_window(&mut self, version: u64) {
        let Some(current) = self.state.windows.shift_remove(&version) else {
            return;
        };
        let window = current.timing;
        self.diagnostics
            .record(&mut self.effects, "WINDOW_CLOSE", || {
                let members = self
                    .state
                    .groups
                    .values()
                    .filter(|group| group.in_window_for(version))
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
        let mut combined = IndexMap::<Option<String>, Vec<String>>::new();
        for group in self
            .state
            .groups
            .values_mut()
            .filter(|g| g.in_window_for(version))
        {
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
            if let Some(entry) = self.state.inputs.add_batch(members, reply, &current.config) {
                // 多次插话仍以最早一批的原始截止时间为上限。
                entry.deadline = entry
                    .members()
                    .iter()
                    .map(|id| self.state.groups[&self.state.calls[id].group].restored_deadline)
                    .min()
                    .unwrap_or(Time::MAX);
                if entry.deadline < Time::MAX {
                    self.state
                        .deadlines
                        .set(Kind::Input, &entry.key, entry.deadline);
                }
                self.diagnostics
                    .record(&mut self.effects, "READY", || Trace::ready(entry));
            }
        }
        log::trace!(
            "合并窗口结束 cycle={} elapsed_ns={}",
            window.cycle,
            self.now.saturating_sub(window.start)
        );
        self.state
            .deadlines
            .remove(Kind::Window, &version.to_string());
    }

    pub(super) fn observe_hold(&mut self, id: &str, previous: Option<DeliveryKey>) {
        let Some(call) = self.state.calls.get(id) else {
            return;
        };
        let Some(item) = &call.pending else { return };
        let Some(group) = self.state.groups.get(&call.group) else {
            return;
        };
        if previous.as_ref() == Some(&item.key) || !group.in_window {
            return;
        }
        let version = group.config.version;
        let Some(window) = self.state.windows.get(&version) else {
            return;
        };
        self.diagnostics
            .record(&mut self.effects, "WINDOW_HOLD", || {
                let missing = self
                    .state
                    .groups
                    .values()
                    .filter(|group| group.in_window_for(version))
                    .flat_map(|group| &group.members)
                    .filter(|key| !self.state.calls[*key].satisfied())
                    .collect::<Vec<_>>();
                let pending_user = self.state.inputs.waiting_user("")
                    || self.state.active.as_ref().is_some_and(RoundState::user);
                Trace::call(call, "waiting").facts(json!({
                    "cycle": window.timing.cycle,
                    "missing": missing,
                    "key": item.key,
                    "pendingUser": pending_user
                }))
            });
    }

    pub(super) fn has_work(&self, target: &str) -> bool {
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

    pub(super) fn seal(&mut self, target: &str, kind: &str, reason: &str, status: &str) {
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

    pub(super) fn reply_due(&mut self, id: &str) {
        if let Some(d) = self.state.delegations.get(id) {
            if d.attempts <= self.state.config.lifecycle.retries {
                self.post_reply(id);
            } else {
                self.reply_ack(id, &d.receipt.clone(), "FAILED", d.attempts);
            }
        }
    }

    pub(super) fn reply_ack(&mut self, target: &str, receipt: &str, status: &str, ticket: u32) {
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
            self.effects.push(Effect::ReleaseGroup(g.id.clone()));
            false
        });
    }

    pub(super) fn lifecycle(&mut self) {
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

    pub(super) fn close(&mut self, reason: &str) {
        let targets: Vec<_> = self.state.delegations.keys().cloned().collect();
        for t in targets {
            self.seal(&t, "CANCELLED", reason, "CANCELLED");
        }
        if let Some(r) = &self.state.active {
            r.authority.revoked.cancel();
        }
        for c in self.state.calls.values_mut() {
            c.revoke_projection(&mut self.effects);
        }
        self.state.closed = true;
        self.diagnostics
            .record(&mut self.effects, "CLOSED", || Trace::new(reason));
        self.effects.push(Effect::Closed(reason.into()));
    }
}
