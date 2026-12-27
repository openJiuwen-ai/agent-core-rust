//! 单调时钟与可取消的调度等待。邮箱工作由 Tokio 任务独占。
use super::values::Time;
use std::time::Duration;
use tokio::time::Instant;

#[derive(Clone, Copy, Debug)]
pub(super) struct Clock(Instant);

impl Clock {
    pub(super) fn new() -> Self {
        Self(Instant::now())
    }
    pub(super) fn for_diagnostics() -> Self {
        Self(*super::super::session_api::TRACE_ORIGIN)
    }
    pub(super) fn now(self) -> Time {
        self.0.elapsed().as_nanos().min(u64::MAX as u128) as Time
    }
    pub(super) async fn until(self, deadline: Option<Time>) {
        match deadline {
            Some(at) => {
                tokio::time::sleep(Duration::from_nanos(at.saturating_sub(self.now()))).await
            }
            None => std::future::pending().await,
        }
    }
}
