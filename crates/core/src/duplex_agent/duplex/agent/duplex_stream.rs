//! 单次调用的回包读端。持续会话通过 SessionOutput 按段交付。
use super::*;

/// 端侧智能体的文本增量或最终控制器分片。
#[derive(Debug, Clone, PartialEq)]
pub enum StreamFrame {
    /// 控制器终态。每个回合至多返回一次。
    Chunk(ControllerOutputChunk),
    /// 模型输出的文本增量。
    Raw(OutputSchema),
}

/// 持有单个输入的输出读端。提前释放只取消该次输入。
pub struct DuplexStream {
    owner: Weak<InputPorts>,
    rx: mpsc::Receiver<StreamFrame>,
    done: bool,
}

impl DuplexStream {
    pub(super) fn new(owner: Weak<InputPorts>, rx: mpsc::Receiver<StreamFrame>) -> Self {
        Self {
            owner,
            rx,
            done: false,
        }
    }

    /// 顺序读取文本增量及最终分片。终态后返回空，底层异常关闭时返回错误。
    /// # Errors
    /// 若发送端在交付终态之前关闭，返回控制器错误。
    pub async fn next_frame(&mut self) -> Result<Option<StreamFrame>, BaseError> {
        if self.done {
            return Ok(None);
        }
        let frame = self
            .rx
            .recv()
            .await
            .ok_or_else(|| controller_error("turn ended without completion"))?;
        self.done = matches!(frame, StreamFrame::Chunk(_));
        Ok(Some(frame))
    }
}

impl Drop for DuplexStream {
    fn drop(&mut self) {
        if !self.done {
            if let Some(owner) = self.owner.upgrade() {
                owner.cancel("stream dropped");
            }
        }
    }
}
