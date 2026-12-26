//! 组内并行、跨组长短任务排队，以及考虑发送证据的重试判定。
use super::{
    super::session_api::{ExecutionClass, Policy, Report, SendEvidence},
    values::CallPhase,
};

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(super) enum Decision {
    Parallel,
    CancelEarlier,
    WaitForEarlier,
}
pub(super) fn compare(before: &Policy, next: &Policy, same_group: bool) -> Decision {
    if same_group
        || before.parallel_exempt
        || next.parallel_exempt
        || before.execution_class == next.execution_class
    {
        Decision::Parallel
    } else if before.execution_class == ExecutionClass::Long {
        Decision::CancelEarlier
    } else {
        Decision::WaitForEarlier
    }
}
pub(super) fn eligible(
    phase: CallPhase,
    granted: bool,
    blocked: bool,
    retry_due: bool,
    stopped: bool,
) -> bool {
    match phase {
        CallPhase::Registered => true,
        CallPhase::WaitCapacity => granted,
        CallPhase::WaitDependency => !blocked,
        CallPhase::Backoff => retry_due && stopped,
        _ => false,
    }
}
pub(super) fn timeout_reason(phase: CallPhase, sent: bool, uncertain: bool) -> &'static str {
    if uncertain || sent || matches!(phase, CallPhase::Dispatching | CallPhase::CancelRequested) {
        "执行结果未知"
    } else {
        "未发出"
    }
}
pub(super) fn failure_reason(body: &str, uncertain: bool) -> String {
    if !uncertain {
        return body.into();
    }
    if body.trim().is_empty() || body == "{}" {
        "执行结果未知".into()
    } else {
        format!("执行结果未知：{body}")
    }
}
pub(super) fn may_have_executed(failure: &Report, sent: bool) -> bool {
    match failure.evidence {
        SendEvidence::NotExecuted => false,
        SendEvidence::NotSent => sent,
        _ => true,
    }
}
pub(super) fn retry(policy: &Policy, failure: &Report, attempt: u32, uncertain: bool) -> bool {
    failure.retryable && attempt <= policy.max_retries && (!uncertain || policy.idempotent)
}
