//! Host assembly, recovery and startup of the scheduler loop.
//!
//! Only the trigger loop remains. Executions are performed by the Host UI after
//! it claims due tasks with [`CronService::poll_due`].

use super::CronHandle;
use crate::{
    channel::ChannelOutbox,
    deps::GatewayDeps,
    lifecycle::{pause, Tasks},
    model::Clock,
    store::FileGatewayStore,
    types::Cancellation,
    work::reconcile_work,
    Error, Result,
};
use std::{sync::Arc, time::Duration};

#[derive(Clone, Debug)]
pub struct CronConfig {
    pub tick_interval: Duration,
    pub misfire_grace_secs: i64,
}

impl Default for CronConfig {
    fn default() -> Self {
        Self {
            tick_interval: Duration::from_secs(1),
            misfire_grace_secs: 60,
        }
    }
}

pub struct CronService {
    pub(super) lease: Option<Arc<crate::store::ServiceLease>>,
    pub(super) store: Arc<FileGatewayStore>,
    #[allow(dead_code)]
    pub(super) deps: GatewayDeps,
    pub(super) outbox: ChannelOutbox,
    pub(super) clock: Arc<dyn Clock>,
    pub(super) config: CronConfig,
}

impl CronService {
    pub fn new(
        store: Arc<FileGatewayStore>,
        deps: GatewayDeps,
        outbox: ChannelOutbox,
        clock: Arc<dyn Clock>,
        config: CronConfig,
    ) -> Result<Self> {
        if config.tick_interval.is_zero() || config.misfire_grace_secs < 0 {
            return Err(Error::Invalid("invalid scheduler config".into()));
        }
        Ok(Self {
            lease: None,
            store,
            deps,
            outbox,
            clock,
            config,
        })
    }

    pub fn reconcile(&self) -> Result<usize> {
        if self.lease.is_none() && self.store.service_active("cron")? {
            return Err(Error::Conflict("stop Cron before reconciling".into()));
        }
        reconcile_work(&self.store, &self.outbox, true, self.clock.now())
    }

    /// Outbound queue handle; the Host uses it to flush deliveries.
    pub fn outbox(&self) -> &ChannelOutbox {
        &self.outbox
    }

    pub async fn start(mut self) -> Result<CronHandle> {
        self.lease = Some(Arc::new(self.store.claim_service("cron")?));
        self.reconcile()?;
        let s = Arc::new(self);
        let triggers = Cancellation::default();
        let mut trigger_tasks = Tasks::new();
        let service = s.clone();
        let stop = triggers.clone();
        trigger_tasks.spawn("cron scheduler", async move {
            while !stop.is_cancelled() {
                service.tick(service.clock.now())?;
                if !pause(&stop, service.config.tick_interval).await {
                    break;
                }
            }
            Ok(())
        });
        Ok(CronHandle {
            triggers,
            trigger_tasks,
        })
    }
}
