//! Host assembly, recovery and startup of scheduler and execution tasks.
use super::CronHandle;
use crate::{
    channel::ChannelOutbox,
    core_run::CoreDeps,
    lifecycle::{pause, Tasks},
    model::Clock,
    store::FileGatewayStore,
    work::reconcile_work,
    Error, Result,
};
use openjiuwen_core::agents::runtime::Cancellation;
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
    pub(super) core: CoreDeps,
    pub(super) outbox: ChannelOutbox,
    pub(super) clock: Arc<dyn Clock>,
    pub(super) config: CronConfig,
}
impl CronService {
    pub fn new(
        store: Arc<FileGatewayStore>,
        core: CoreDeps,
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
            core,
            outbox,
            clock,
            config,
        })
    }
    pub fn reconcile(&self) -> Result<usize> {
        if self.lease.is_none() && self.store.service_active("cron")? {
            return Err(Error::Conflict("stop Cron before reconciling".into()));
        }
        reconcile_work(
            &self.store,
            &self.core,
            &self.outbox,
            true,
            self.clock.now(),
        )
    }
    pub async fn start(mut self) -> Result<CronHandle> {
        self.lease = Some(Arc::new(self.store.claim_service("cron")?));
        self.reconcile()?;
        let s = Arc::new(self);
        let triggers = Cancellation::default();
        let runs = Cancellation::default();
        let mut trigger_tasks = Tasks::new();
        let mut run_tasks = Tasks::new();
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
        let stop = runs.clone();
        run_tasks.spawn("cron worker", async move {
            while !stop.is_cancelled() {
                if !s.run_one().await? && !pause(&stop, Duration::from_millis(100)).await {
                    break;
                }
            }
            Ok(())
        });
        Ok(CronHandle {
            triggers,
            runs,
            trigger_tasks,
            run_tasks,
        })
    }
}
