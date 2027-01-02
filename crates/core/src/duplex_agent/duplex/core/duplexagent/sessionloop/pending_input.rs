use super::{
    deadline_index::Kind,
    received_input::ReceivedInput,
    values::{Config, Time},
};
use std::sync::Arc;

#[derive(Clone, Debug)]
pub(super) enum Subject {
    User(Arc<ReceivedInput>),
    Batch(Arc<[String]>),
}
#[derive(Clone, Debug)]
pub(super) struct PendingInput {
    pub(super) key: String,
    // 用户入箱时固定配置，工具批次沿用来源工具组的配置，重试不换版本。
    pub(super) config: Arc<Config>,
    pub(super) ready_seq: u64,
    pub(super) reply: Option<String>,
    pub(super) deadline: Time,
    pub(super) attempt: u32,
    pub(super) retry_at: Option<Time>,
    pub(super) subject: Subject,
    // 仅被 U 抢占且尚未播报的冻结 T 可在下一次用户提交时重合并。
    pub(super) restored_unspoken: bool,
}
impl PendingInput {
    pub(super) fn user(&self) -> Option<&ReceivedInput> {
        match &self.subject {
            Subject::User(fact) => Some(fact),
            Subject::Batch(_) => None,
        }
    }
    pub(super) fn members(&self) -> &[String] {
        match &self.subject {
            Subject::Batch(members) => members,
            Subject::User(_) => &[],
        }
    }
    pub(super) fn retry_kind(&self) -> Kind {
        if self.user().is_some() {
            Kind::UserRetry
        } else {
            Kind::BatchRetry
        }
    }
    pub(super) fn retry_key(&self) -> String {
        format!("{}/{}", self.key, self.attempt)
    }
}
