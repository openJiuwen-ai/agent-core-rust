//! Host assembly, recovery and startup of ingress, chat workers and outbound delivery.
use super::{ChannelAdapter, ChannelHandle, ChannelOutbox, ChannelRegistry, InboundSink};
use crate::{
    core_run::{CoreDeps, RegisteredTool},
    lifecycle::{pause, Tasks},
    model::{Clock, DeliveryStatus},
    store::FileGatewayStore,
    work::reconcile_work,
    Error, Result,
};
use openjiuwen_core::agents::runtime::Cancellation;
use std::{sync::Arc, time::Duration};
use tokio::{sync::oneshot, time::Instant};

pub struct ChannelService {
    pub(super) lease: Option<Arc<crate::store::ServiceLease>>,
    pub(super) store: Arc<FileGatewayStore>,
    pub(super) core: CoreDeps,
    pub(super) clock: Arc<dyn Clock>,
    pub(super) registry: ChannelRegistry,
    pub(super) extra: Vec<RegisteredTool>,
}
impl ChannelService {
    pub fn new(store: Arc<FileGatewayStore>, core: CoreDeps, clock: Arc<dyn Clock>) -> Self {
        Self {
            lease: None,
            store,
            core,
            clock,
            registry: ChannelRegistry::default(),
            extra: vec![],
        }
    }
    pub fn register(
        &mut self,
        id: impl Into<String>,
        adapter: Arc<dyn ChannelAdapter>,
    ) -> Result<()> {
        self.registry.register(id.into(), adapter)
    }
    pub fn register_run_tool(&mut self, tool: RegisteredTool) -> Result<()> {
        if tool.schema.name != tool.tool.name() {
            return Err(Error::Invalid("tool schema name mismatch".into()));
        }
        if self
            .core
            .tools
            .iter()
            .chain(self.extra.iter())
            .any(|t| t.tool.name() == tool.tool.name())
        {
            return Err(Error::Conflict("duplicate tool".into()));
        }
        self.extra.push(tool);
        Ok(())
    }
    pub fn capabilities(&self) -> ChannelRegistry {
        self.registry.clone()
    }
    pub fn outbox(&self) -> ChannelOutbox {
        ChannelOutbox {
            store: self.store.clone(),
            registry: self.registry.clone(),
            core: self.core.clone(),
        }
    }
    pub fn inbound(&self, instance_id: &str) -> Result<InboundSink> {
        self.registry.get(instance_id)?;
        Ok(InboundSink {
            store: self.store.clone(),
            core: self.core.clone(),
            instance_id: instance_id.into(),
            clock: self.clock.clone(),
        })
    }
    pub fn reconcile(&self) -> Result<usize> {
        if self.lease.is_none() && self.store.service_active("channel")? {
            return Err(Error::Conflict("stop Channel before reconciling".into()));
        }
        let n = reconcile_work(
            &self.store,
            &self.core,
            &self.outbox(),
            false,
            self.clock.now(),
        )?;
        self.store.update(|s| {
            for d in s
                .deliveries
                .values_mut()
                .filter(|d| d.status == DeliveryStatus::Sending)
            {
                d.status = DeliveryStatus::NeedsReview;
                d.error = Some("send interrupted; verify platform receipt before retry".into());
            }
            Ok(())
        })?;
        Ok(n)
    }
    pub async fn start(mut self) -> Result<ChannelHandle> {
        self.lease = Some(Arc::new(self.store.claim_service("channel")?));
        self.reconcile()?;
        let service = Arc::new(self);
        let ingress = Cancellation::default();
        let runs = Cancellation::default();
        let outbound = Cancellation::default();
        let mut adapters_tasks = Tasks::new();
        let mut run_tasks = Tasks::new();
        let mut outbound_tasks = Tasks::new();
        let adapters = service.registry.adapters()?;
        for (id, a) in adapters {
            let startup_timeout = a.startup_timeout();
            let (tx, rx) = oneshot::channel();
            let sink = service.inbound(&id)?;
            let stop = ingress.clone();
            adapters_tasks.spawn("channel adapter", async move {
                a.run(sink, stop.clone(), tx).await?;
                if !stop.is_cancelled() {
                    return Err(Error::Service("adapter exited unexpectedly".into()));
                }
                Ok(())
            });
            if !matches!(tokio::time::timeout(startup_timeout, rx).await, Ok(Ok(()))) {
                ingress.cancel();
                let _ = adapters_tasks
                    .join(Instant::now() + Duration::from_secs(2))
                    .await;
                return Err(Error::Service(format!("adapter {id} did not become ready")));
            }
        }
        let s = service.clone();
        let stop = runs.clone();
        run_tasks.spawn("channel worker", async move {
            while !stop.is_cancelled() {
                if !s.run_one().await? && !pause(&stop, Duration::from_millis(100)).await {
                    break;
                }
            }
            Ok(())
        });
        let s = service.clone();
        let stop = outbound.clone();
        outbound_tasks.spawn("channel outbox", async move {
            while !stop.is_cancelled() {
                if !s.outbox().send_one(s.clock.now()).await?
                    && !pause(&stop, Duration::from_millis(100)).await
                {
                    break;
                }
            }
            Ok(())
        });
        Ok(ChannelHandle {
            ingress,
            runs,
            outbound,
            adapters_tasks,
            run_tasks,
            outbound_tasks,
        })
    }
}
