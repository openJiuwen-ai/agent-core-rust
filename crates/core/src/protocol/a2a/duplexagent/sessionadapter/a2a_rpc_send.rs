use super::*;

/// 已校验的委派内容。deadline 是本进程单调时钟上的截止时刻，最大预算为两分钟。
#[derive(Clone, Debug)]
pub struct A2aRpcSend {
    pub context_id: String,
    pub message_id: String,
    pub link: String,
    pub metadata: Value,
    pub query: String,
    /// 接收方应先恢复的最低已确认历史版本。
    pub minimum: u64,
    pub deadline: Instant,
    pub stream: bool,
}
