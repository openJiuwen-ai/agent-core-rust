use super::values::{after, Generation, Time};
pub(super) enum Disposition {
    Truncate,
    Restore,
    End,
}

/// 没有保护期时立即打断。保护期一经确定，后续输入不能延长它。
pub(super) fn decide(
    user: bool,
    text: bool,
    tools: bool,
    policy: &Generation,
    now: Time,
) -> Option<Time> {
    let protect = tools || if text { !policy.interrupt } else { user };
    protect.then(|| after(now, if user { policy.ua_ms } else { policy.ta_ms }))
}
pub(super) fn interruption(user: bool, visible: bool, by_user: bool) -> Disposition {
    if visible {
        Disposition::Truncate
    } else if by_user && !user {
        Disposition::Restore
    } else {
        Disposition::End
    }
}
