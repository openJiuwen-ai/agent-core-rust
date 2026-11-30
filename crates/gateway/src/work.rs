//! Shared work-state bookkeeping.
//!
//! These helpers only move work records between states. They never execute
//! anything: the Host UI claims work via `poll_inbound` / `poll_due` and writes
//! results back with the matching `complete_*` / `fail_*` call.

use crate::{channel::ChannelOutbox, model::*, store::FileGatewayStore, Error, Result};

/// Record the Host's result for a work item and enqueue its delivery.
///
/// The delivery is only enqueued for `Completed`.
pub(crate) fn finish_work(
    store: &FileGatewayStore,
    outbox: &ChannelOutbox,
    work_id: &str,
    status: WorkStatus,
    result: Option<String>,
    error: Option<String>,
    now: i64,
) -> Result<()> {
    let updated = store.update(|s| {
        let current = s
            .work
            .get_mut(work_id)
            .ok_or_else(|| Error::NotFound(work_id.to_string()))?;
        current.status = status;
        current.result = result;
        current.error = error;
        Ok(current.clone())
    })?;
    outbox.enqueue_work(&updated, now)
}

/// Reclassify work left over from a previous run.
///
/// Gateway cannot ask Core for an execution snapshot any more, so anything that
/// was `Running` is conservatively moved to `NeedsReview` rather than re-run.
pub(crate) fn reconcile_work(
    store: &FileGatewayStore,
    outbox: &ChannelOutbox,
    cron: bool,
    now: i64,
) -> Result<usize> {
    let mut n = 0;
    for w in store
        .snapshot()?
        .work
        .values()
        .filter(|w| matches!(w.source, WorkSource::Cron { .. }) == cron)
    {
        match w.status {
            WorkStatus::Running => {
                store.update(|s| {
                    let item = s.work.get_mut(&w.id).expect("persisted work");
                    item.status = WorkStatus::NeedsReview;
                    item.error = Some(
                        "interrupted run has no Host result; do not rerun automatically".into(),
                    );
                    Ok(())
                })?;
                n += 1;
            }
            WorkStatus::Pending | WorkStatus::Dispatched => {
                // Still claimable / still awaiting a Host result.
            }
            _ => {
                outbox.enqueue_work(w, now)?;
            }
        }
    }
    Ok(n)
}
