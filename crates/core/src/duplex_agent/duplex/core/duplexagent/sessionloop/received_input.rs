//! 用户到达时的事实不会因后续调度或重试而改变。
use super::{super::session_api::Input, values::Time};

#[derive(Clone, Debug)]
pub(super) struct ReceivedInput {
    pub(super) event: Input,
    pub(super) seq: u64,
    pub(super) deadline: Time,
    pub(super) answering_tools: bool,
    pub(super) awaiting_tool_answer: bool,
}
