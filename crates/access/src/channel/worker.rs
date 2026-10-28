//! Execute one accepted chat message with the existing Core runtime.
use super::ChannelService;
use crate::{
    work::{claim_work, finish_work},
    Error, Result,
};
use openjiuwen_core::agents::runtime::AgentRuntime;

impl ChannelService {
    pub async fn run_one(&self) -> Result<bool> {
        if self.lease.is_none() && self.store.service_active("channel")? {
            return Err(Error::Conflict("Channel service owns execution".into()));
        }
        let Some(work) = claim_work(&self.store, false)? else {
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
            let runtime = self.core.build_runtime(&work, &self.extra)?;
            Ok(runtime
                .start(
                    work.identity.clone(),
                    serde_json::json!({"query":work.prompt}),
                )
                .await?)
        }
        .await;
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
