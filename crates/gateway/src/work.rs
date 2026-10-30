//! Shared work-state bookkeeping and recovery helpers.
//! These functions do not start runtimes or own background execution.
use crate::{
    channel::ChannelOutbox,
    core_run::{snapshot_result, CoreDeps},
    model::*,
    store::FileGatewayStore,
    Error, Result,
};

pub(crate) fn claim_work(store: &FileGatewayStore, cron: bool) -> Result<Option<WorkItem>> {
    if !store.read(|s| next_work(s, cron).is_some())? {
        return Ok(None);
    }
    store.update(|s| {
        // Recheck in the mutation transaction: another caller may have claimed it.
        let id = next_work(s, cron);
        Ok(id.map(|id| {
            let w = s.work.get_mut(&id).expect("selected");
            w.status = WorkStatus::Running;
            w.clone()
        }))
    })
}
fn next_work(s: &State, cron: bool) -> Option<String> {
    s.work
        .values()
        .filter(|w| {
            w.status == WorkStatus::Pending && matches!(w.source, WorkSource::Cron { .. }) == cron
        })
        .filter(|w| {
            !s.work.values().any(|other| {
                other.identity.session_id == w.identity.session_id
                    && matches!(other.status, WorkStatus::Running | WorkStatus::NeedsReview)
            })
        })
        .min_by_key(|w| (w.sequence, w.id.clone()))
        .map(|w| w.id.clone())
}
pub(crate) fn finish_work(
    store: &FileGatewayStore,
    outbox: &ChannelOutbox,
    w: &WorkItem,
    outcome: Result<openjiuwen_core::agents::runtime::ExecutionSnapshot>,
    now: i64,
) -> Result<()> {
    let (status, result, error) = match outcome {
        Ok(s) => snapshot_result(&s),
        Err(e) => (WorkStatus::NeedsReview, None, Some(e.to_string())),
    };
    let updated = store.update(|s| {
        let current = s
            .work
            .get_mut(&w.id)
            .ok_or_else(|| Error::NotFound(w.id.clone()))?;
        current.status = status;
        current.result = result;
        current.error = error;
        Ok(current.clone())
    })?;
    outbox.enqueue_work(&updated, now)
}
pub(crate) fn reconcile_work(
    store: &FileGatewayStore,
    core: &CoreDeps,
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
        if matches!(w.status, WorkStatus::Running | WorkStatus::NeedsReview) {
            let snapshot = core.store.load_run(&w.identity)?;
            if let Some(s) = snapshot {
                if s.identity != w.identity || s.workspace != core.workspace {
                    return Err(Error::Conflict("Core snapshot binding mismatch".into()));
                }
                finish_work(store, outbox, w, Ok(s), now)?;
            } else {
                store.update(|s| {
                    let item = s.work.get_mut(&w.id).expect("persisted work");
                    item.status = WorkStatus::NeedsReview;
                    item.error = Some(
                        "interrupted execution has no Core snapshot; do not rerun automatically"
                            .into(),
                    );
                    Ok(())
                })?;
            }
            n += 1;
        } else {
            outbox.enqueue_work(w, now)?;
        }
    }
    Ok(n)
}
