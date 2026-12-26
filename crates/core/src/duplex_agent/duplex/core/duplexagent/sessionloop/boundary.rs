//! 端口输入校验与执行视图构造。宿主不能改变已冻结的身份或延长时限。
use super::{super::session_api::*, values::*};
use std::time::Duration;

pub(super) fn same_identity(a: &Message, b: &Message) -> bool {
    a.id == b.id
        && a.role == b.role
        && a.calls == b.calls
        && a.call_id == b.call_id
        && a.delivery_id == b.delivery_id
        && a.version == b.version
        && a.progress == b.progress
        && a.incomplete == b.incomplete
        && a.prepared_text == b.prepared_text
}

pub(super) fn valid_message(m: &Message) -> bool {
    !m.id.trim().is_empty()
        && matches!(m.role.as_str(), "U" | "T" | "A")
        && (m.role == "A" || (!m.incomplete && m.calls.is_empty()))
        && (!m.progress || m.role == "T")
        && (m.role != "T" || m.call_id.is_some() && m.delivery_id.is_some())
        && m.calls.iter().all(|p| !p.call_id.trim().is_empty())
}

pub(super) fn same_view(a: &View, b: &View) -> bool {
    a.scope == b.scope
        && a.generation == b.generation
        && a.epoch == b.epoch
        && a.history == b.history
        && a.definition_version == b.definition_version
        && a.catalog_revision == b.catalog_revision
        && a.origin_id == b.origin_id
        && a.source == b.source
        && a.output_target == b.output_target
        && a.segment_seq == b.segment_seq
}

pub(super) fn input(f: &Frozen, now: Time) -> RoundInput {
    RoundInput {
        view: f.view.clone(),
        input: f.items.clone(),
        tools_allowed: true,
        remaining: remaining(f.deadline, now),
    }
}

pub(super) fn remaining(deadline: Time, now: Time) -> Duration {
    Duration::from_nanos(deadline.saturating_sub(now).max(1))
}

pub(super) fn execution(v: &Invocation, now: Time) -> Execution {
    Execution {
        scope: v.identity.scope.clone(),
        group_id: v.group.clone(),
        call: v.plan.clone(),
        attempt: v.attempt,
        operation_key: format!("{}/{}", v.group, v.plan.call_id),
        catalog_revision: v.catalog,
        remaining: remaining(v.deadline, now),
        reply_to: v.reply.clone(),
        from_matcher: v.from_matcher,
        plan_source: v.plan_source.clone(),
        generation: v.identity.generation,
        policy: v.strategy.policy.execution_class,
    }
}

pub(super) fn valid_report(r: &Report) -> bool {
    !r.delivery_id.trim().is_empty()
        && r.finish_scope.is_some() == (r.kind == ReportKind::ForceFinish)
        && (!r.retryable || r.kind == ReportKind::AttemptFailed)
}
