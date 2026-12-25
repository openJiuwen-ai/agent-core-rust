//! 先分配队列再打开宿主流，允许打开过程同步发送事件。
use super::{
    rpc_body::RpcBody,
    rpc_callbacks::{Event, RpcCallbacks, RpcCancel},
    rpc_frames::RpcFrames,
    rpc_transport::{RpcFailure, RpcResult},
};
use crate::duplexagent::session::SendEvidence;
use std::{
    sync::{
        atomic::{AtomicUsize, Ordering},
        Arc,
    },
    time::Duration,
};
use tokio::{
    sync::mpsc,
    time::{timeout_at, Instant},
};
use tokio_util::sync::CancellationToken;

struct CancelOnDrop(Option<RpcCancel>);
impl Drop for CancelOnDrop {
    fn drop(&mut self) {
        if let Some(action) = self.0.take() {
            let _ = std::panic::catch_unwind(std::panic::AssertUnwindSafe(action));
        }
    }
}

pub(super) async fn consume(
    remaining: Duration,
    frames: &mut RpcFrames<'_>,
    framed: bool,
    open: impl FnOnce(RpcCallbacks) -> RpcResult<RpcCancel>,
) -> RpcResult<()> {
    let deadline = Instant::now()
        .checked_add(remaining)
        .ok_or_else(|| RpcFailure::invalid_input("invalid deadline"))?;
    let (sender, mut receiver) = mpsc::channel(4096);
    let pending = Arc::new(AtomicUsize::new(0));
    let overflow = CancellationToken::new();
    let callbacks = RpcCallbacks {
        sender,
        pending: pending.clone(),
        overflow: overflow.clone(),
    };
    let mut guard = CancelOnDrop(Some(open(callbacks)?));
    frames.sent();
    let mut body = RpcBody::default();
    loop {
        if Instant::now() >= deadline {
            return Err(RpcFailure::timeout(SendEvidence::Unknown));
        }
        let next = tokio::select! {
            biased;
            _ = overflow.cancelled() => {
                return Err(RpcFailure::invalid("HTTP stream backlog exceeded"));
            },
            event = timeout_at(deadline, receiver.recv()) => {
                event.map_err(|_| RpcFailure::timeout(SendEvidence::Unknown))?
            }
        };
        match next {
            Some(Event::Error(error)) => {
                guard.0.take();
                return Err(error);
            }
            Some(Event::Complete) => {
                guard.0.take();
                if !framed {
                    body.finish(frames)?;
                }
                return Ok(());
            }
            Some(Event::Bytes(chunk)) => {
                pending.fetch_sub(chunk.len(), Ordering::AcqRel);
                if framed {
                    RpcBody::decode(&chunk, frames)?;
                } else {
                    body.append(&chunk, frames)?;
                }
                if frames.complete() {
                    return Ok(());
                }
            }
            None => {
                return Err(RpcFailure::new(
                    "stream closed without completion",
                    SendEvidence::Unknown,
                    true,
                ))
            }
        }
    }
}
