//! Host controls for trigger shutdown, execution draining and supervision.
use crate::{lifecycle::Tasks, Result};
use openjiuwen_core::agents::runtime::Cancellation;
use std::time::Duration;
use tokio::time::Instant;

pub struct CronHandle {
    pub(super) triggers: Cancellation,
    pub(super) runs: Cancellation,
    pub(super) trigger_tasks: Tasks,
    pub(super) run_tasks: Tasks,
}
impl CronHandle {
    pub fn stop_triggers(&self) {
        self.triggers.cancel();
    }
    pub fn stop_runs(&self) {
        self.runs.cancel();
    }
    pub async fn wait_terminated(&mut self) -> Result<()> {
        tokio::select! {r=self.trigger_tasks.wait_terminated()=>r,r=self.run_tasks.wait_terminated()=>r}
    }
    pub async fn drain_runs(&mut self, deadline: Instant) -> Result<()> {
        self.stop_triggers();
        self.stop_runs();
        let a = self.trigger_tasks.join(deadline).await;
        let b = self.run_tasks.join(deadline).await;
        a.and(b)
    }
    pub async fn shutdown(&mut self, grace: Duration) -> Result<()> {
        self.drain_runs(Instant::now() + grace).await
    }
}
impl Drop for CronHandle {
    fn drop(&mut self) {
        self.triggers.cancel();
        self.runs.cancel();
    }
}
