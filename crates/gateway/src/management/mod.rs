//! Management facade for the Host UI: task CRUD plus read-only state views.
//!
//! Absorbed from jiuwenva-host's `access` module so the HAP can depend on
//! gateway alone. It adds no execution: every mutation is a state write and
//! every read returns a flattened view.

mod views;

use crate::{
    channel::ChannelRegistry,
    cron::JobService,
    deps::GatewayDeps,
    model::{Clock, DeliveryStatus, Job, JobSpec, Schedule, WorkStatus},
    store::FileGatewayStore,
    Error, Result,
};
use std::sync::Arc;
pub use views::{ChannelView, MaintenanceImpact, TaskView};

pub struct TaskService {
    store: Arc<FileGatewayStore>,
    jobs: JobService,
    deps: GatewayDeps,
    clock: Arc<dyn Clock>,
}

impl TaskService {
    pub fn new(
        store: Arc<FileGatewayStore>,
        registry: ChannelRegistry,
        deps: GatewayDeps,
        clock: Arc<dyn Clock>,
    ) -> Self {
        Self {
            jobs: JobService::new(store.clone(), registry, deps.clone(), clock.clone()),
            store,
            deps,
            clock,
        }
    }

    pub fn list(&self, owner: &str) -> Result<Vec<TaskView>> {
        Ok(self
            .jobs
            .list(owner)?
            .iter()
            .map(TaskView::from_job)
            .collect())
    }

    pub fn get(&self, id: &str, owner: &str) -> Result<TaskView> {
        self.jobs.get(id, owner).map(|j| TaskView::from_job(&j))
    }

    pub fn create(&self, spec: JobSpec, binding: crate::model::Binding, key: String)
        -> Result<TaskView> {
        self.jobs
            .create(spec, binding, key)
            .map(|j| TaskView::from_job(&j))
    }

    pub fn update(&self, id: &str, owner: &str, expected: u64, spec: JobSpec) -> Result<TaskView> {
        self.jobs
            .update(id, owner, expected, spec)
            .map(|j| TaskView::from_job(&j))
    }

    pub fn set_enabled(
        &self,
        id: &str,
        owner: &str,
        expected: u64,
        enabled: bool,
    ) -> Result<TaskView> {
        self.jobs
            .set_enabled(id, owner, expected, enabled)
            .map(|j| TaskView::from_job(&j))
    }

    pub fn remove(&self, id: &str, owner: &str, expected: u64) -> Result<()> {
        self.jobs.remove(id, owner, expected)
    }

    /// Next `count` fire times, for a UI preview.
    pub fn preview_schedule(&self, schedule: Schedule, count: usize) -> Result<Vec<i64>> {
        let mut next = self.clock.now();
        let mut out = Vec::new();
        for _ in 0..count {
            next = schedule.next_after(next)?;
            out.push(next);
        }
        Ok(out)
    }

    /// Raw job lookup without an owner check; for diagnostics only.
    pub fn raw_job(&self, id: &str) -> Result<Option<Job>> {
        Ok(self.store.snapshot()?.jobs.get(id).cloned())
    }

    pub fn maintenance_impact(&self) -> Result<MaintenanceImpact> {
        let s = self.store.snapshot()?;
        let mut impact = MaintenanceImpact {
            store_revision: s.revision,
            ..Default::default()
        };
        for w in s.work.values() {
            match w.status {
                WorkStatus::Pending => impact.pending_count += 1,
                WorkStatus::Running => impact.running_count += 1,
                WorkStatus::Dispatched => impact.dispatched_count += 1,
                WorkStatus::NeedsReview => impact.needs_review_count += 1,
                _ => {}
            }
        }
        impact.delivery_count = s
            .deliveries
            .values()
            .filter(|d| d.status == DeliveryStatus::Pending)
            .count();
        impact.needs_review_count += s
            .deliveries
            .values()
            .filter(|d| d.status == DeliveryStatus::NeedsReview)
            .count();
        Ok(impact)
    }

    /// Reject a binding the policy does not authorize.
    pub fn check(&self, binding: &crate::model::Binding) -> Result<()> {
        self.deps.policy.check_binding(binding)
    }
}

/// Fail fast when `owner` is empty; every management call is owner-scoped.
pub fn require_owner(owner: &str) -> Result<()> {
    if owner.trim().is_empty() || owner.len() > 512 {
        return Err(Error::Invalid("invalid owner".into()));
    }
    Ok(())
}
