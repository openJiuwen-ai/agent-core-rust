//! Host controls for staged shutdown and background task supervision.
use crate::{lifecycle::Tasks, Result};
use openjiuwen_core::agents::runtime::Cancellation;
use std::time::Duration;
use tokio::time::Instant;

pub struct ChannelHandle {
    pub(super) ingress: Cancellation,
    pub(super) runs: Cancellation,
    pub(super) outbound: Cancellation,
    pub(super) adapters_tasks: Tasks,
    pub(super) run_tasks: Tasks,
    pub(super) outbound_tasks: Tasks,
}
impl ChannelHandle {
    pub fn stop_ingress(&self) {
        self.ingress.cancel();
    }
    pub fn stop_runs(&self) {
        self.runs.cancel();
    }
    pub fn stop_outbound(&self) {
        self.outbound.cancel();
    }
    pub async fn wait_terminated(&mut self) -> Result<()> {
        tokio::select! {r=self.adapters_tasks.wait_terminated()=>r,r=self.run_tasks.wait_terminated()=>r,r=self.outbound_tasks.wait_terminated()=>r}
    }
    pub async fn drain_ingress(&mut self, deadline: Instant) -> Result<()> {
        self.stop_ingress();
        self.adapters_tasks.join(deadline).await
    }
    pub async fn drain_runs(&mut self, deadline: Instant) -> Result<()> {
        self.stop_runs();
        self.run_tasks.join(deadline).await
    }
    pub async fn drain_outbound(&mut self, deadline: Instant) -> Result<()> {
        self.stop_outbound();
        self.outbound_tasks.join(deadline).await
    }
    pub async fn shutdown(&mut self, grace: Duration) -> Result<()> {
        let deadline = Instant::now() + grace;
        self.stop_ingress();
        self.stop_runs();
        let a = self.drain_ingress(deadline).await;
        let b = self.drain_runs(deadline).await;
        let c = self.drain_outbound(deadline).await;
        a.and(b).and(c)
    }
}
impl Drop for ChannelHandle {
    fn drop(&mut self) {
        self.ingress.cancel();
        self.runs.cancel();
        self.outbound.cancel();
    }
}
