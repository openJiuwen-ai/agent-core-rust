//! Execute one accepted chat message with the existing Core runtime.
use super::ChannelService;
use crate::{
    core_run::execute_work,
    work::{claim_work, finish_work},
    Error, Result,
};

impl ChannelService {
    pub async fn run_one(&self) -> Result<bool> {
        if self.lease.is_none() && self.store.service_active("channel")? {
            return Err(Error::Conflict("Channel service owns execution".into()));
        }
        let Some(work) = claim_work(&self.store, false)? else {
            return Ok(false);
        };
        let outcome = execute_work(&self.core, &work, &self.extra).await;
        finish_work(
            &self.store,
            &self.outbox(),
            &work,
            outcome,
            self.clock.now(),
        )?;
        Ok(true)
    }
}
