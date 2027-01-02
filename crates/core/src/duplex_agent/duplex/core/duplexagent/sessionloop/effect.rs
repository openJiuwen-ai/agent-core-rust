//! 状态机只产生意图。宿主回调和实际网络操作在邮箱之外运行。
use super::{super::session_api::*, loop_event::Projected, values::*};
use std::sync::Arc;

#[derive(Clone)]
pub(super) struct ExecutionTask {
    pub(super) call: Arc<Invocation>,
    pub(super) permit: Permit,
    pub(super) authority: Arc<Authority>,
}
pub(super) struct Projection {
    pub(super) id: u64,
    pub(super) call: Arc<Invocation>,
    pub(super) fact: Report,
    pub(super) authority: Arc<Authority>,
    pub(super) exception: bool,
    pub(super) progress_reply: Option<Box<ReplyTask>>,
}
#[derive(Clone)]
pub(super) struct ReplyTask {
    pub(super) target: String,
    pub(super) receipt: String,
    pub(super) kind: String,
    pub(super) reason: String,
    pub(super) facts: Vec<String>,
    pub(super) delivered: Vec<String>,
    pub(super) revision: u64,
    pub(super) ticket: u32,
    pub(super) reply_fact_count: usize,
}
#[derive(Clone)]
pub(super) struct SendFrame {
    pub(super) view: Arc<View>,
    pub(super) seq: u64,
    pub(super) text: String,
    pub(super) completion: Option<String>,
}

pub(super) enum Effect {
    Trace(serde_json::Value),
    Invoke(String),
    ModelFault(Arc<Frozen>, u32, String),
    ToolFault(Arc<Invocation>, SendEvidence, String),
    Closed(String),
    Response(Receipt),
    Settled(Receipt),
    Cancelled(u64, Receipt),
    Prepare(Arc<View>, Arc<Authority>),
    Reserve(Permit),
    Fence(Permit, Time),
    Cancel(Permit, String),
    Match(Arc<Frozen>, String),
    Fallback(Arc<Frozen>, String, Arc<Authority>),
    Evaluate(
        Arc<Frozen>,
        Permit,
        tokio::sync::oneshot::Sender<PortResult<Answer>>,
    ),
    Generate(Arc<Frozen>, Permit, Arc<Authority>),
    Finalize(Arc<Frozen>, Answer, Completion, Arc<Authority>),
    Execute(ExecutionTask),
    Project(Arc<Projection>),
    Confirm(Projected),
    RevokeProjection(Arc<Projection>),
    ReleaseGroup(String),
    Accepted(Arc<Invocation>, DeliveryKey),
    Reply(ReplyTask),
    Transmit(SendFrame, Time),
    WithdrawOutput(String),
    End(Arc<View>, String),
    Archive(Box<super::archive_context_engine::ArchiveTask>),
    Persist(Write, tokio_util::sync::CancellationToken),
}

pub(super) struct Step {
    pub(super) effects: Vec<Effect>,
    pub(super) deadline: Option<Time>,
    pub(super) runnable: bool,
    pub(super) closed: bool,
}

// 诊断只读取决策发生时的值，由邮箱按副作用的原始顺序分发。关闭时不构造 JSON 或复制正文。
#[derive(Default)]
pub(super) struct Diagnostics {
    identity: Option<Arc<Identity>>,
    received: u64,
    at: Time,
}

impl Diagnostics {
    pub(super) fn new(id: &Arc<Identity>, enabled: bool) -> Self {
        Self {
            identity: enabled.then(|| id.clone()),
            ..Self::default()
        }
    }

    pub(super) fn enabled(&self) -> bool {
        self.identity.is_some()
    }

    pub(super) fn receive(&mut self, seq: u64, at: Time) {
        self.received = seq;
        self.at = at;
    }

    pub(super) fn record<'a>(
        &self,
        effects: &mut Vec<Effect>,
        action: &str,
        data: impl FnOnce() -> Trace<'a>,
    ) {
        let Some(id) = self.identity.as_ref() else {
            return;
        };
        let item = data();
        let scope = &id.scope;
        effects.push(Effect::Trace(serde_json::json!({
            "identity": {
                "tenant": scope.tenant_id,
                "agent": scope.agent_id,
                "device": scope.device_id,
                "session": scope.session_id,
                "generation": id.generation,
                "instance": id.instance
            },
            "received": self.received,
            "at": self.at,
            "action": action,
            "detail": item.detail,
            "epoch": item.epoch,
            "origin": item.origin,
            "cutSeq": item.cut_seq,
            "commit": item.commit,
            "group": item.group,
            "call": item.call,
            "delivery": item.delivery,
            "readySeq": item.ready_seq,
            "cursor": item.cursor,
            "facts": item.facts.unwrap_or_else(|| serde_json::json!({}))
        })));
    }
}

#[derive(Default)]
pub(super) struct Trace<'a> {
    pub(super) epoch: u64,
    pub(super) origin: &'a str,
    pub(super) cut_seq: u64,
    pub(super) commit: String,
    pub(super) group: &'a str,
    pub(super) call: &'a str,
    pub(super) delivery: &'a str,
    pub(super) ready_seq: u64,
    pub(super) cursor: u64,
    pub(super) detail: String,
    pub(super) facts: Option<serde_json::Value>,
}

impl<'a> Trace<'a> {
    pub(super) fn new(detail: impl Into<String>) -> Self {
        Self {
            detail: detail.into(),
            ..Self::default()
        }
    }

    pub(super) fn round(
        round: &'a super::round_state::RoundState,
        detail: impl Into<String>,
    ) -> Self {
        Self {
            epoch: round.view.epoch,
            origin: &round.view.origin_id,
            commit: round.commit.clone(),
            cut_seq: round.frozen.as_ref().map_or(0, |input| input.cut_seq),
            ready_seq: round.input.ready_seq,
            cursor: round.output.cursor,
            ..Self::new(detail)
        }
    }

    // 内部计划遵循 Java Plan 的字段名，接口 Call 的 argumentsJson 只用于宿主传输。
    pub(super) fn plans(calls: &[Call]) -> Vec<serde_json::Value> {
        calls
            .iter()
            .map(|call| {
                serde_json::json!({
                    "callId": call.call_id,
                    "name": call.name,
                    "arguments": call.arguments_json,
                })
            })
            .collect()
    }

    // detail 是 Java 诊断日志的可读部分，保留 record 的字段顺序和拼写。
    pub(super) fn deliveries(keys: &[&DeliveryKey]) -> String {
        let items = keys
            .iter()
            .map(|key| {
                format!(
                    "DeliveryKey[group={}, callId={}, attempt={}, deliveryId={}, version={}]",
                    key.group, key.call_id, key.attempt, key.delivery_id, key.version
                )
            })
            .collect::<Vec<_>>();
        format!("[{}]", items.join(", "))
    }

    pub(super) fn window(window: super::merge_window::MergeWindow) -> String {
        format!(
            "MergeWindow[cycle={}, latestTurn={}, start={}, until={}, extended={}]",
            window.cycle, window.latest_turn, window.start, window.until, window.extended
        )
    }

    pub(super) fn call(call: &'a super::call_state::CallState, detail: impl Into<String>) -> Self {
        Self {
            group: &call.group,
            call: &call.plan.call_id,
            delivery: call
                .pending
                .as_ref()
                .map_or("", |item| item.key.delivery_id.as_str()),
            ..Self::new(detail)
        }
    }

    pub(super) fn ready(entry: &'a super::pending_input::PendingInput) -> Self {
        Self {
            origin: &entry.key,
            ready_seq: entry.ready_seq,
            ..Self::new(format!("[{}]", entry.members().join(", "))).facts(serde_json::json!({
                "members": entry.members(), "reply": entry.reply.as_deref().unwrap_or_default()
            }))
        }
    }

    pub(super) fn started(
        call: &'a super::call_state::CallState,
        group: &super::tool_group::ToolGroup,
    ) -> Self {
        Self::call(call, &call.plan.name).facts(serde_json::json!({
            "attempt": call.attempt, "revision": group.turn, "source": group.source
        }))
    }

    // 会话诊断使用已绑定执行器的内部策略，与对外的 Policy 字段名不同。
    pub(super) fn policy(strategy: &Strategy) -> serde_json::Value {
        let policy = &strategy.policy;
        serde_json::json!({
            "executor": strategy.executor,
            "slow": policy.execution_class == ExecutionClass::Long,
            "exempt": policy.parallel_exempt,
            "window": policy.window_eligible,
            "mock": policy.progress_allowed,
            "idempotent": policy.idempotent,
            "retries": policy.max_retries
        })
    }

    pub(super) fn kind(kind: ReportKind) -> String {
        serde_json::json!(kind)
            .as_str()
            .unwrap_or_default()
            .to_owned()
    }

    pub(super) fn ignored(
        key: &'a DeliveryKey,
        kind: ReportKind,
        old: Option<&ReportDigest>,
        digest: ReportDigest,
    ) -> Self {
        let detail = if old.is_some_and(|prior| *prior != digest) {
            "CONFLICT"
        } else {
            "STALE"
        };
        Self {
            group: &key.group,
            call: &key.call_id,
            delivery: &key.delivery_id,
            ..Self::new(detail).facts(serde_json::json!({"kind": kind, "key": key}))
        }
    }

    pub(super) fn facts(mut self, data: serde_json::Value) -> Self {
        self.facts = Some(data);
        self
    }
}
