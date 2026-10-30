//! Execute one scheduled occurrence with a fresh Core run, then enqueue its result.
use super::CronService;
use crate::{
    core_run::execute_work,
    work::{claim_work, finish_work},
    Error, Result,
};

impl CronService {
    pub async fn run_one(&self) -> Result<bool> {
        if self.lease.is_none() && self.store.service_active("cron")? {
            return Err(Error::Conflict("Cron service owns execution".into()));
        }
        let Some(w) = claim_work(&self.store, true)? else {
            return Ok(false);
        };
        let outcome = execute_work(&self.core, &w, &[]).await;
        finish_work(&self.store, &self.outbox, &w, outcome, self.clock.now())?;
        Ok(true)
    }
}
