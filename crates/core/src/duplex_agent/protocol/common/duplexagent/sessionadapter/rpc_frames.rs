use super::rpc_transport::RpcResult;
use serde_json::Value;

/// 记录请求送出和响应到达。处理器返回 true 时停止读取，避免终态后继续等对端断开。
pub struct RpcFrames<'a> {
    on_sent: &'a mut (dyn FnMut() + Send),
    on_frame: &'a mut (dyn FnMut(Value) -> RpcResult<bool> + Send),
    sent: bool,
    complete: bool,
    received: usize,
}
impl<'a> RpcFrames<'a> {
    /// 绑定本次交换的发送通知和响应处理器。
    pub fn new(
        on_sent: &'a mut (dyn FnMut() + Send),
        on_frame: &'a mut (dyn FnMut(Value) -> RpcResult<bool> + Send),
    ) -> Self {
        Self {
            on_sent,
            on_frame,
            sent: false,
            complete: false,
            received: 0,
        }
    }

    /// 解码宿主提供的完整 JSON-RPC 响应或 SSE 数据并交给当前帧处理器。
    ///
    /// # Errors
    /// 响应格式无效、内容超限或帧处理器拒绝数据时返回协议错误。
    pub fn decode(&mut self, body: &[u8]) -> RpcResult<()> {
        super::rpc_body::RpcBody::decode(body, self)
    }

    /// 在请求可能已经发送时调用一次。
    pub fn sent(&mut self) {
        if !self.sent {
            self.sent = true;
            (self.on_sent)();
        }
    }

    /// 接受已解开 JSON-RPC 信封的一帧。终态之后的帧直接忽略。
    ///
    /// # Errors
    /// 转发下游对帧内容的校验错误。
    pub fn accept(&mut self, frame: Value) -> RpcResult<bool> {
        if !self.complete {
            self.received += 1;
            self.complete = (self.on_frame)(frame)?;
        }
        Ok(self.complete)
    }

    /// 下游已经获得所需终态。
    pub fn complete(&self) -> bool {
        self.complete
    }

    pub(crate) fn received(&self) -> usize {
        self.received
    }
}
