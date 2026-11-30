//! Host controls for trigger shutdown and supervision.

use crate::{lifecycle::Tasks, types::Cancellation, Result};
use std::time::Duration;
use tokio::time::Instant;

pub struct CronHandle {
    pub(super) triggers: Cancellation,
    pub(super) trigger_tasks: Tasks,
}

impl CronHandle {
    pub fn stop_triggers(&self) {
        self.triggers.cancel();
    }

    pub async fn wait_terminated(&mut self) -> Result<()> {
        self.trigger_tasks.wait_terminated().await
    }

    pub async fn drain_triggers(&mut self, deadline: Instant) -> Result<()> {
        self.stop_triggers();
        self.trigger_tasks.join(deadline).await
    }

    pub async fn shutdown(&mut self, grace: Duration) -> Result<()> {
        self.drain_triggers(Instant::now() + grace).await
    }
}

impl Drop for CronHandle {
    fn drop(&mut self) {
        self.triggers.cancel();
    }
}
