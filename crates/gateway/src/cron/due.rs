//! Due-task hand-off to the Host UI.
//!
//! `tick` turns a fired job into a `Dispatched` occurrence; `poll_due` hands
//! those occurrences out; `complete_due` / `fail_due` record the Host's result
//! and queue the reply for delivery to the originating conversation.

use super::CronService;
use crate::{
    model::*,
    work::finish_work,
    Error, Result,
};
use serde::Serialize;

/// One due occurrence handed to the Host UI.
///
/// `conversation_id` is the platform chat the reply must go back to — it is the
/// value the Host passes as the conversation key to `invokeAgent`, and it is
/// what makes the result land in the right WeChat/Feishu conversation.
#[derive(Clone, Debug, Serialize)]
pub struct DueTask {
    pub job_id: String,
    pub job_revision: u64,
    pub instance_id: String,
    pub tenant_id: String,
    pub conversation_id: String,
    pub owner: String,
    pub prompt: String,
    pub planned_at: i64,
}

impl CronService {
    /// Hand out occurrences that `tick` marked `Dispatched`.
    ///
    /// Does not advance `next_fire` (that is `tick`'s job) and does not execute
    /// anything. Repeated calls return the same items until they are completed.
    pub fn poll_due(&self, _now: i64) -> Result<Vec<DueTask>> {
        if !self.store.read(|s| {
            s.work
                .values()
                .any(|w| w.status == WorkStatus::Dispatched)
        })? {
            return Ok(Vec::new());
        }
        self.store.update(|s| {
            let mut out: Vec<DueTask> = s
                .work
                .values()
                .filter(|w| w.status == WorkStatus::Dispatched)
                .filter_map(|w| match &w.source {
                    WorkSource::Cron {
                        job_id,
                        revision,
                        planned_at,
                    } => Some(DueTask {
                        job_id: job_id.clone(),
                        job_revision: *revision,
                        instance_id: w.binding.target.instance_id.clone(),
                        tenant_id: w.binding.target.tenant_id.clone(),
                        conversation_id: w.binding.target.conversation_id.clone(),
                        owner: w.binding.owner.clone(),
                        prompt: w.prompt.clone(),
                        planned_at: *planned_at,
                    }),
                    _ => None,
                })
                .collect();
            out.sort_by(|a, b| {
                (a.planned_at, &a.job_id).cmp(&(b.planned_at, &b.job_id))
            });
            Ok(out)
        })
    }

    /// Record the Host's result for one occurrence and queue its delivery.
    pub fn complete_due(&self, job_id: &str, planned_at: i64, result: &str) -> Result<()> {
        let work_id = self.dispatched_work_id(job_id, planned_at)?;
        finish_work(
            &self.store,
            &self.outbox,
            &work_id,
            WorkStatus::Completed,
            Some(result.to_owned()),
            None,
            self.clock.now(),
        )
    }

    /// Record a Host-side failure for one occurrence.
    pub fn fail_due(&self, job_id: &str, planned_at: i64, error: &str) -> Result<()> {
        let work_id = self.dispatched_work_id(job_id, planned_at)?;
        finish_work(
            &self.store,
            &self.outbox,
            &work_id,
            WorkStatus::Failed,
            None,
            Some(error.to_owned()),
            self.clock.now(),
        )
    }

    /// Resolve `(job_id, planned_at)` to the dispatched work item.
    ///
    /// Rejects already-completed occurrences with `Conflict` so a retried
    /// callback cannot double-deliver.
    fn dispatched_work_id(&self, job_id: &str, planned_at: i64) -> Result<String> {
        let state = self.store.snapshot()?;
        let found = state.work.values().find(|w| {
            matches!(&w.source, WorkSource::Cron { job_id: j, planned_at: p, .. }
                if j == job_id && *p == planned_at)
        });
        let Some(w) = found else {
            return Err(Error::NotFound(format!("{job_id}@{planned_at}")));
        };
        if w.status != WorkStatus::Dispatched {
            return Err(Error::Conflict(format!(
                "{job_id}@{planned_at} is not awaiting a result"
            )));
        }
        Ok(w.id.clone())
    }

    /// Look up a job by id, for diagnostics.
    pub fn job(&self, job_id: &str) -> Result<Option<Job>> {
        Ok(self.store.snapshot()?.jobs.get(job_id).cloned())
    }
}
