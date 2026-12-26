use super::{
    rpc_body::MAX_PENDING,
    rpc_transport::{check_status, RpcFailure},
};
use std::sync::{
    atomic::{AtomicUsize, Ordering},
    Arc,
};
use tokio::sync::mpsc;
use tokio_util::sync::CancellationToken;

pub(super) enum Event {
    Bytes(Vec<u8>),
    Error(RpcFailure),
    Complete,
}

/// 宿主 HTTP 推送接口。回调可跨线程，仅保留有界积压。
#[derive(Clone)]
pub struct RpcCallbacks {
    pub(super) sender: mpsc::Sender<Event>,
    pub(super) pending: Arc<AtomicUsize>,
    pub(super) overflow: CancellationToken,
}

impl RpcCallbacks {
    /// 发送一个可能跨越 SSE 事件或 UTF-8 字符的原始分片。
    pub fn data(&self, chunk: impl Into<Vec<u8>>) {
        self.offer(Event::Bytes(chunk.into()));
    }

    /// 报告传输错误，保留发送证据。
    pub fn fail(&self, error: RpcFailure) {
        self.offer(Event::Error(error));
    }

    /// HTTP 状态表示拒绝时优先报告协议证据，成功状态则保留原始错误。
    pub fn failure(&self, status: u16, error: RpcFailure) {
        self.fail(check_status(status).err().unwrap_or(error));
    }

    /// 通知接收方处理最后一个分片。
    pub fn complete(&self) {
        self.offer(Event::Complete);
    }

    fn offer(&self, event: Event) {
        if self.overflow.is_cancelled() || self.sender.is_closed() {
            return;
        }
        let size = match &event {
            Event::Bytes(piece) => piece.len(),
            _ => 0,
        };
        let admitted = self
            .pending
            .fetch_update(Ordering::AcqRel, Ordering::Acquire, |n| {
                n.checked_add(size).filter(|v| *v <= MAX_PENDING)
            });
        if admitted.is_err() || self.sender.try_send(event).is_err() {
            self.overflow.cancel();
        }
    }
}

/// 提前停止接收、预算耗尽或溢出时，释放一次宿主流。
pub type RpcCancel = Box<dyn FnOnce() + Send>;
