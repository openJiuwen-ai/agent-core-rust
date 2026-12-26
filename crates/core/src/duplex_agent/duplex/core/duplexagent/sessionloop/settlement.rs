use super::super::session_api::{FinishScope, Report, ReportKind};

#[derive(Clone, Copy, Debug, Eq, PartialEq, serde::Serialize)]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub(super) enum Action {
    Status,
    Progress,
    Final,
    Reply,
    Silent,
    FailedAttempt,
    FinishCall,
    FinishGroup,
    Invalid,
}
impl Action {
    pub(super) fn settles_answer(self) -> bool {
        matches!(
            self,
            Self::Final | Self::Reply | Self::Silent | Self::FinishCall | Self::FinishGroup
        )
    }
}

pub(super) fn classify(r: &Report, da: bool, window_member: bool) -> Action {
    use ReportKind::*;
    match r.kind {
        Control | Started | CancelRequested => Action::Status,
        Working if r.answerable && (!da || r.prepared_text.is_some()) => Action::Progress,
        Working => Action::Status,
        Completed | Cancelled if !r.answerable => Action::Silent,
        Completed | Failed | Cancelled | NeedsInput => Action::Final,
        ReplyAnswer | ReplyQuestion if da && r.prepared_text.is_some() && !r.answerable => {
            Action::Reply
        }
        AttemptFailed => Action::FailedAttempt,
        HandledExternally if r.receipt_id.as_ref().is_some_and(|s| !s.trim().is_empty()) => {
            Action::Silent
        }
        ForceFinish if r.finish_scope == Some(FinishScope::Call) => Action::FinishCall,
        ForceFinish if !window_member && r.finish_scope == Some(FinishScope::Group) => {
            Action::FinishGroup
        }
        _ => Action::Invalid,
    }
}

pub(super) enum Release {
    Wait,
    Following,
    HoldWindow,
    ReadyWindow,
    Group,
}
pub(super) fn release(released: bool, in_window: bool, complete: bool) -> Release {
    match (released, in_window, complete) {
        (true, _, _) => Release::Following,
        (_, true, true) => Release::ReadyWindow,
        (_, true, false) => Release::HoldWindow,
        (_, false, true) => Release::Group,
        _ => Release::Wait,
    }
}
