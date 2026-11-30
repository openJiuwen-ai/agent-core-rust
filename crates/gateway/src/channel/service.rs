//! Host assembly, recovery and startup of ingress and outbound delivery.
//!
//! There is no chat worker any more: inbound work is claimed by the Host UI via
//! [`ChannelService::poll_inbound`] and completed via `complete_inbound`.

use super::{ChannelAdapter, ChannelHandle, ChannelOutbox, ChannelRegistry, InboundSink};
use crate::{
    channel::inbound::InboundWork,
    deps::GatewayDeps,
    lifecycle::Tasks,
    model::{Clock, DeliveryStatus, WorkItem, WorkSource, WorkStatus},
    store::FileGatewayStore,
    types::Cancellation,
    work::{finish_work, reconcile_work},
    Error, Result,
};
use std::{sync::Arc, time::Duration};
use tokio::{sync::oneshot, time::Instant};

pub struct ChannelService {
    pub(super) lease: Option<Arc<crate::store::ServiceLease>>,
    pub(super) store: Arc<FileGatewayStore>,
    pub(super) deps: GatewayDeps,
    pub(super) clock: Arc<dyn Clock>,
    pub(super) registry: ChannelRegistry,
}

impl ChannelService {
    pub fn new(store: Arc<FileGatewayStore>, deps: GatewayDeps, clock: Arc<dyn Clock>) -> Self {
        Self {
            lease: None,
            store,
            deps,
            clock,
            registry: ChannelRegistry::default(),
        }
    }

    pub fn register(
        &mut self,
        id: impl Into<String>,
        adapter: Arc<dyn ChannelAdapter>,
    ) -> Result<()> {
        self.registry.register(id.into(), adapter)
    }

    pub fn capabilities(&self) -> ChannelRegistry {
        self.registry.clone()
    }

    pub fn outbox(&self) -> ChannelOutbox {
        ChannelOutbox {
            store: self.store.clone(),
            registry: self.registry.clone(),
            deps: self.deps.clone(),
        }
    }

    pub fn inbound(&self, instance_id: &str) -> Result<InboundSink> {
        self.registry.get(instance_id)?;
        Ok(InboundSink {
            store: self.store.clone(),
            deps: self.deps.clone(),
            instance_id: instance_id.into(),
            clock: self.clock.clone(),
        })
    }

    /// Claim up to `limit` pending inbound items for one instance.
    ///
    /// The items are moved to [`WorkStatus::Running`] so a second call cannot
    /// hand out the same work again. The caller executes them and reports back
    /// with [`Self::complete_inbound`] or [`Self::fail_inbound`].
    pub fn poll_inbound(&self, instance_id: &str, limit: usize) -> Result<Vec<InboundWork>> {
        if limit == 0 {
            return Ok(Vec::new());
        }
        self.registry.get(instance_id)?;
        if !self.store.read(|s| {
            s.work.values().any(|w| {
                w.status == WorkStatus::Pending
                    && matches!(w.source, WorkSource::Inbox { .. })
                    && w.binding.target.instance_id == instance_id
            })
        })? {
            return Ok(Vec::new());
        }
        self.store.update(|s| {
            let ids: Vec<String> = s
                .work
                .values()
                .filter(|w| {
                    w.status == WorkStatus::Pending
                        && matches!(w.source, WorkSource::Inbox { .. })
                        && w.binding.target.instance_id == instance_id
                })
                .filter(|w| {
                    // Do not start a second run on a conversation that already
                    // has one in flight or awaiting review.
                    !s.work.values().any(|other| {
                        other.identity.session_id == w.identity.session_id
                            && matches!(
                                other.status,
                                WorkStatus::Running | WorkStatus::NeedsReview
                            )
                    })
                })
                .min_by_key(|w| (w.sequence, w.id.clone()))
                .map(|w| w.id.clone())
                .into_iter()
                .take(limit)
                .collect();
            let mut out = Vec::with_capacity(ids.len());
            for id in ids {
                let w = s.work.get_mut(&id).expect("selected");
                w.status = WorkStatus::Running;
                out.push(to_inbound_work(w));
            }
            Ok(out)
        })
    }

    /// Report the Host's answer for one inbound item; the reply is queued for
    /// delivery to the originating conversation.
    pub fn complete_inbound(&self, work_id: &str, result: &str) -> Result<()> {
        let work = self.work_or_err(work_id)?;
        if work.status != WorkStatus::Running {
            return Err(Error::Conflict(format!(
                "inbound work {work_id} is not running"
            )));
        }
        if !matches!(work.source, WorkSource::Inbox { .. }) {
            return Err(Error::Invalid("not an inbound work item".into()));
        }
        finish_work(
            &self.store,
            &self.outbox(),
            work_id,
            WorkStatus::Completed,
            Some(result.to_owned()),
            None,
            self.clock.now(),
        )
    }

    /// Report a Host-side failure for one inbound item.
    pub fn fail_inbound(&self, work_id: &str, error: &str, needs_review: bool) -> Result<()> {
        let work = self.work_or_err(work_id)?;
        if work.status != WorkStatus::Running {
            return Err(Error::Conflict(format!(
                "inbound work {work_id} is not running"
            )));
        }
        if !matches!(work.source, WorkSource::Inbox { .. }) {
            return Err(Error::Invalid("not an inbound work item".into()));
        }
        let status = if needs_review {
            WorkStatus::NeedsReview
        } else {
            WorkStatus::Failed
        };
        finish_work(
            &self.store,
            &self.outbox(),
            work_id,
            status,
            None,
            Some(error.to_owned()),
            self.clock.now(),
        )
    }

    fn work_or_err(&self, work_id: &str) -> Result<WorkItem> {
        self.store
            .snapshot()?
            .work
            .get(work_id)
            .cloned()
            .ok_or_else(|| Error::NotFound(work_id.to_owned()))
    }

    pub fn reconcile(&self) -> Result<usize> {
        if self.lease.is_none() && self.store.service_active("channel")? {
            return Err(Error::Conflict("stop Channel before reconciling".into()));
        }
        let n = reconcile_work(&self.store, &self.outbox(), false, self.clock.now())?;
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
        let outbound = Cancellation::default();
        let mut adapters_tasks = Tasks::new();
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
        let stop = outbound.clone();
        outbound_tasks.spawn("channel outbox", async move {
            while !stop.is_cancelled() {
                if !s.outbox().send_one(s.clock.now()).await? {
                    tokio::select! {
                        _ = stop.cancelled() => break,
                        _ = tokio::time::sleep(Duration::from_millis(100)) => {}
                    }
                }
            }
            Ok(())
        });
        Ok(ChannelHandle {
            ingress,
            outbound,
            adapters_tasks,
            outbound_tasks,
        })
    }
}

fn to_inbound_work(w: &WorkItem) -> InboundWork {
    InboundWork {
        work_id: w.id.clone(),
        instance_id: w.binding.target.instance_id.clone(),
        tenant_id: w.binding.target.tenant_id.clone(),
        conversation_id: w.binding.target.conversation_id.clone(),
        owner: w.binding.owner.clone(),
        prompt: w.prompt.clone(),
        created_at: w.created_at,
    }
}
