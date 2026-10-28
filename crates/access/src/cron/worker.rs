//! Execute one scheduled occurrence with a fresh Core run, then enqueue its result.
use super::CronService;
use crate::{
    work::{claim_work, finish_work},
    Error, Result,
};
use openjiuwen_core::agents::runtime::AgentRuntime;

impl CronService {
    pub async fn run_one(&self) -> Result<bool> {
        if self.lease.is_none() && self.store.service_active("cron")? {
            return Err(Error::Conflict("Cron service owns execution".into()));
        }
        let Some(w) = claim_work(&self.store, true)? else {
            return Ok(false);
        };
        let outcome = async {
            let _permit = if let Some(s) = &self.core.capacity {
                Some(
                    s.acquire()
                        .await
                        .map_err(|_| Error::Service("capacity closed".into()))?,
                )
            } else {
                None
            };
            let runtime = self.core.build_runtime(&w, &[])?;
            Ok(runtime
                .start(w.identity.clone(), serde_json::json!({"query":w.prompt}))
                .await?)
        }
        .await;
        finish_work(&self.store, &self.outbox, &w, outcome, self.clock.now())?;
        Ok(true)
    }
}
