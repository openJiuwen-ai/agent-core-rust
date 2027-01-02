//! 事件在进入邮箱前已绑定会话代、尝试与交付身份。
use super::{super::session_api::*, effect::Projection, values::*};
use indexmap::IndexMap;
use std::sync::Arc;

pub(super) struct Envelope {
    pub(super) seq: u64,
    pub(super) at: Time,
    pub(super) event: LoopEvent,
}
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(super) enum Stage {
    Prepare,
    Model,
    Finalize,
    Fallback,
}

#[derive(Clone, Copy, Eq, PartialEq)]
pub(super) enum ProjectionStage {
    Projecting,
    Confirming,
}

pub(super) struct Projected {
    pub(super) stage: ProjectionStage,
    pub(super) task: Arc<Projection>,
    pub(super) result: Option<Report>,
    pub(super) actions: IndexMap<String, String>,
}

pub(super) enum LoopEvent {
    Tick,
    Advance,
    Drain,
    Release(String),
    ReplyAck {
        target: String,
        receipt: String,
        status: String,
        ticket: u32,
    },
    Evaluate(
        Input,
        Time,
        tokio::sync::oneshot::Sender<PortResult<Answer>>,
    ),
    #[cfg(test)]
    History(tokio::sync::oneshot::Sender<Arc<[Message]>>),
    #[cfg(test)]
    Reconfigured(Arc<Config>),
    Input(Input),
    Cancel(Option<u64>, Target, String),
    Refreshed(Arc<Catalog>),
    Prepared(u64, u64, Attributes, Attributes),
    Queued(Permit, usize),
    Capacity(Permit),
    Withdrawn(Permit),
    Stopped(Permit),
    Candidate(u64, String, PortResult<Match>),
    Frame(u64, Frame),
    Failed(u64, Stage, PortError),
    Finished(u64, Answer),
    Reported(Arc<Invocation>, Report, ReportDigest),
    Projected(Projected),
    Archived(Arc<ArchiveKey>, super::archive_context_engine::Approval),
    Persisted(String, u64, bool),
    Sent(String, u64, u64, String),
}
