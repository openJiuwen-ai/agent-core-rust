//! Calendar due checks and atomic occurrence creation; no Agent invocation.
use super::CronService;
use crate::{model::*, types::RunIdentity, Result};

impl CronService {
    /// Single-owner transaction: occurrence identity + claim + next calendar time.
    /// Missed slots skip, same-job overlap skips. No burst catch-up after restart.
    pub fn tick(&self, now: i64) -> Result<Vec<String>> {
        if !self.store.read(|s| {
            s.jobs
                .values()
                .any(|j| j.enabled && !j.finished && j.next_fire <= now)
        })? {
            return Ok(Vec::new());
        }
        self.store.update(|s| {
            let due: Vec<_> = s
                .jobs
                .values()
                .filter(|j| j.enabled && !j.finished && j.next_fire <= now)
                .cloned()
                .collect();
            let mut ids = vec![];
            for job in due {
                let planned = job.next_fire;
                let overlaps = s.work.values().any(|w| {
                    matches!(&w.source, WorkSource::Cron { job_id, .. } if job_id == &job.id)
                        && matches!(
                            w.status,
                            WorkStatus::Dispatched
                                | WorkStatus::Running
                                | WorkStatus::NeedsReview
                        )
                });
                let duplicate = s.work.values().any(|w| {
                    matches!(&w.source, WorkSource::Cron { job_id, revision, planned_at }
                        if job_id == &job.id && *revision == job.revision && *planned_at == planned)
                });
                let next = job.spec.schedule.advance(planned, now)?;
                let stored = s.jobs.get_mut(&job.id).expect("due job");
                if let Some(next) = next {
                    stored.next_fire = next;
                } else {
                    stored.enabled = false;
                    stored.finished = true;
                }
                if duplicate {
                    continue;
                }
                let skip = overlaps || now.saturating_sub(planned) > self.config.misfire_grace_secs;
                let id = new_id();
                let work = WorkItem {
                    sequence: s.revision + 1,
                    id: id.clone(),
                    // No session is allocated: the Host UI decides the
                    // conversation key when it executes the due task.
                    identity: RunIdentity {
                        session_id: String::new(),
                        run_id: id.clone(),
                        agent_id: "cron".into(),
                        parent_run_id: None,
                    },
                    binding: job.binding,
                    source: WorkSource::Cron {
                        job_id: job.id,
                        revision: job.revision,
                        planned_at: planned,
                    },
                    prompt: job.spec.prompt,
                    created_at: now,
                    status: if skip {
                        WorkStatus::Skipped
                    } else {
                        WorkStatus::Dispatched
                    },
                    result: None,
                    error: if skip {
                        Some(if overlaps { "overlap" } else { "misfire" }.into())
                    } else {
                        None
                    },
                };
                s.work.insert(id.clone(), work);
                ids.push(id);
            }
            Ok(ids)
        })
    }
}
