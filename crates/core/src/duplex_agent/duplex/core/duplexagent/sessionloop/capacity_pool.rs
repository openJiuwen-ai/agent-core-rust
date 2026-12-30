//! 智能体级 FIFO。取消只撤回尚未启动的许可，已启动的调用必须提供物理停止回执。
use super::{
    super::session_api::Handle, loop_event::LoopEvent, session_mailbox::SessionMailbox, values::*,
};
use indexmap::IndexMap;
use std::{
    collections::HashMap,
    sync::{Arc, Mutex, MutexGuard},
};

use tokio::sync::Notify;

type Cancel = Arc<dyn Fn(String) + Send + Sync>;
struct Lease {
    target: Target,
    taken: bool,
    warned: bool,
    until: Time,
    cancellation: Option<String>,
    cancel: Option<Cancel>,
}

#[derive(Clone)]
enum Target {
    Session(SessionMailbox),
    Ready(Arc<Notify>),
}

// 未提交的模型调用只等待许可，不需要另开会话。丢弃等待中的 future 也会退队。
pub(super) struct Reservation(Option<CapacityPool>, Permit);
impl Reservation {
    // 收到最终帧后由模型句柄的物理停止回执归还额度，不额外发取消信号。
    pub(super) fn complete(mut self) {
        self.0 = None;
    }
}
impl Drop for Reservation {
    fn drop(&mut self) {
        if let Some(pool) = &self.0 {
            pool.cancel(self.1, "evaluation ended".into());
        }
    }
}

impl Lease {
    fn valid(&self, now: Time) -> bool {
        self.cancellation.is_none() && now < self.until
    }
}
struct State {
    limit: usize,
    active: HashMap<Permit, Lease>,
    waiting: IndexMap<Permit, Lease>,
}
#[derive(Clone)]
pub(super) struct CapacityPool(Arc<Mutex<State>>);
impl CapacityPool {
    pub(super) fn new(limit: usize) -> Self {
        Self(Arc::new(Mutex::new(State {
            limit,
            active: HashMap::new(),
            waiting: IndexMap::new(),
        })))
    }
    fn lock(&self) -> MutexGuard<'_, State> {
        self.0.lock().unwrap_or_else(|e| e.into_inner())
    }
    pub(super) fn resize(&self, limit: usize) {
        self.lock().limit = limit;
        self.grant();
    }
    pub(super) fn request(&self, id: Permit, mailbox: SessionMailbox) {
        self.enqueue(id, Target::Session(mailbox));
    }

    pub(super) fn reserve_model(
        &self,
        id: Permit,
    ) -> impl std::future::Future<Output = Reservation> + Send + 'static {
        let guard = Reservation(Some(self.clone()), id);
        let ready = Arc::new(Notify::new());
        // 邮箱分派时立即进入同一 FIFO，不能由异步任务获得执行时间的先后决定顺序。
        self.enqueue(id, Target::Ready(ready.clone()));
        async move {
            ready.notified().await;
            guard
        }
    }

    fn enqueue(&self, id: Permit, target: Target) {
        let mut pool = self.lock();
        if pool.active.contains_key(&id) || pool.waiting.contains_key(&id) {
            return;
        }
        let full = pool.active.len() >= pool.limit;
        let limit = pool.limit;
        pool.waiting.insert(
            id,
            Lease {
                target: target.clone(),
                taken: false,
                warned: false,
                until: Time::MAX,
                cancellation: None,
                cancel: None,
            },
        );
        drop(pool);
        if full && id.resource == Resource::Model {
            if let Target::Session(mailbox) = target {
                mailbox.post(LoopEvent::Queued(id, limit));
            }
        }
        self.grant();
    }
    fn grant(&self) {
        loop {
            let mut pool = self.lock();
            if pool.active.len() >= pool.limit {
                return;
            }
            let Some((id, lease)) = pool.waiting.shift_remove_index(0) else {
                return;
            };
            let target = lease.target.clone();
            pool.active.insert(id, lease);
            drop(pool);
            match target {
                Target::Ready(ready) => ready.notify_one(),
                Target::Session(mailbox) => {
                    if !mailbox.post(LoopEvent::Capacity(id)) {
                        self.lock().active.remove(&id);
                    }
                }
            }
        }
    }
    pub(super) fn fence(&self, id: Permit, until: Time) {
        if let Some(lease) = self.lock().active.get_mut(&id) {
            lease.until = until;
        }
    }
    pub(super) fn valid(&self, id: Permit, now: Time) -> bool {
        self.lock().active.get(&id).is_some_and(|l| l.valid(now))
    }
    pub(super) fn take(&self, id: Permit, now: Time) -> bool {
        let mut pool = self.lock();
        let Some(lease) = pool
            .active
            .get_mut(&id)
            .filter(|l| l.valid(now) && !l.taken)
        else {
            return false;
        };
        lease.taken = true;
        true
    }
    pub(super) fn bind(&self, id: Permit, handle: Handle) {
        let reason = {
            let mut pool = self.lock();
            let Some(lease) = pool.active.get_mut(&id) else {
                return;
            };
            lease.cancel = Some(handle.cancel.clone());
            lease.cancellation.clone()
        };
        if let Some(reason) = reason {
            self.request_stop(id, handle.cancel, reason);
        }
        let pool = self.clone();
        tokio::spawn(async move {
            let stopped = handle.stopped.await;
            if matches!(
                stopped.status.as_str(),
                "STOPPED" | "APPLIED" | "NOT_STARTED"
            ) {
                pool.stopped(id);
            } else {
                pool.unconfirmed(id);
            }
        });
    }
    pub(super) fn cancel(&self, id: Permit, reason: String) -> bool {
        let mut pool = self.lock();
        if pool.waiting.shift_remove(&id).is_some() {
            return true;
        }
        let Some(l) = pool
            .active
            .get_mut(&id)
            .filter(|l| l.cancellation.is_none())
        else {
            return false;
        };
        let unsent = !l.taken;
        l.cancellation = Some(reason.clone());
        let cancel = l.cancel.take();
        if unsent {
            pool.active.remove(&id);
        }
        drop(pool);
        if let Some(cancel) = cancel {
            self.request_stop(id, cancel, reason);
        } else if !unsent {
            self.unconfirmed(id);
        }
        self.grant();
        unsent
    }
    fn request_stop(&self, id: Permit, cancel: Cancel, reason: String) {
        let pool = self.clone();
        tokio::spawn(async move {
            cancel(reason);
            tokio::task::yield_now().await;
            pool.unconfirmed(id);
        });
    }
    pub(super) fn unconfirmed(&self, id: Permit) {
        if let Some(l) = self
            .lock()
            .active
            .get_mut(&id)
            .filter(|l| l.taken && !l.warned)
        {
            l.warned = true;
            log::warn!("物理停止尚未确认，保留并发额度 {id:?}");
        }
    }
    pub(super) fn stopped(&self, id: Permit) {
        let lease = self.lock().active.remove(&id);
        if let Some(l) = lease {
            if let Target::Session(mailbox) = l.target {
                mailbox.post(LoopEvent::Stopped(id));
            }
            self.grant();
        }
    }
    pub(super) fn release(&self, generation: u64) {
        let ids: Vec<_> = {
            let mut pool = self.lock();
            pool.waiting.retain(|p, _| p.generation != generation);
            pool.active
                .keys()
                .filter(|p| p.generation == generation)
                .copied()
                .collect()
        };
        for id in ids {
            self.cancel(id, "release".into());
        }
    }
}

#[cfg(test)]
mod tests {
    use super::super::scheduler::Clock;
    use super::*;

    #[tokio::test]
    async fn preflight_and_session_share_one_fifo_including_cancelled_waiters() {
        let pool = CapacityPool::new(1);
        let (mailbox, mut events) = SessionMailbox::new(Clock::new());
        let permit = Permit {
            generation: 1,
            resource: Resource::Model,
            number: 1,
        };
        let first = pool
            .reserve_model(Permit {
                number: 2,
                ..permit
            })
            .await;
        let mut cancelled = Box::pin(pool.reserve_model(Permit {
            number: 3,
            ..permit
        }));
        assert!(futures::poll!(&mut cancelled).is_pending());
        pool.request(permit, mailbox);
        assert!(matches!(
            events.try_recv().unwrap().event,
            LoopEvent::Queued(_, 1)
        ));
        drop(cancelled);
        assert!(events.try_recv().is_err());
        drop(first);
        assert!(
            matches!(events.try_recv().unwrap().event, LoopEvent::Capacity(id) if id == permit)
        );
        assert!(pool.take(permit, 0));
        let mut next = Box::pin(pool.reserve_model(Permit {
            number: 4,
            ..permit
        }));
        assert!(futures::poll!(&mut next).is_pending());
        pool.stopped(permit);
        drop(next.await);
        assert!(pool.lock().active.is_empty());
        assert!(pool.lock().waiting.is_empty());
    }
}
