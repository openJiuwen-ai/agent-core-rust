//! U 使用到达顺序，T 使用放行顺序。重试保留原来的位置。
use super::{
    pending_input::{PendingInput, Subject},
    received_input::ReceivedInput,
    values::{Config, Time},
};
use indexmap::IndexMap;
use std::sync::Arc;

#[derive(Default)]
pub(super) struct PendingInputs {
    users: IndexMap<String, PendingInput>,
    batches: IndexMap<String, PendingInput>,
    serial: u64,
}
impl PendingInputs {
    pub(super) fn add_user(&mut self, arrival: ReceivedInput, config: Arc<Config>) -> String {
        let key = format!("user-{}", arrival.seq);
        let input = PendingInput {
            key: key.clone(),
            config,
            ready_seq: 0,
            reply: arrival.event.reply_to.clone(),
            deadline: arrival.deadline,
            attempt: 0,
            retry_at: None,
            restored_unspoken: false,
            subject: Subject::User(arrival.into()),
        };
        self.users.insert(key.clone(), input);
        key
    }
    pub(super) fn add_batch(
        &mut self,
        members: Vec<String>,
        reply: Option<String>,
        config: &Arc<Config>,
    ) -> Option<&mut PendingInput> {
        if members.is_empty() {
            return None;
        }
        self.serial += 1;
        let key = format!("batch-{}", self.serial);
        self.batches.insert(
            key.clone(),
            PendingInput {
                key,
                config: config.clone(),
                ready_seq: self.serial,
                reply,
                deadline: Time::MAX,
                attempt: 0,
                retry_at: None,
                restored_unspoken: false,
                subject: Subject::Batch(members.into()),
            },
        );
        self.batches.last_mut().map(|(_, entry)| entry)
    }
    pub(super) fn select_next(&self) -> Option<&PendingInput> {
        // 后来的非抢占输入不能越过正在退避的重试。普通输入仍按原策略优先。
        let mut retry = None;
        for user in self.users.values() {
            if user.attempt == 0 {
                if retry.is_none() || user.user().is_some_and(|u| u.event.may_preempt()) {
                    return Some(user);
                }
                break;
            }
            retry.get_or_insert(user);
        }
        retry.filter(|u| u.retry_at.is_none()).or_else(|| {
            self.batches
                .values()
                .next()
                .filter(|b| b.retry_at.is_none())
        })
    }
    pub(super) fn waiting_user(&self, except: &str) -> bool {
        self.users
            .values()
            .any(|u| u.key != except && u.attempt == 0)
    }
    // 工具合并仍要看全部待处理的用户输入，只有抢占决策才过滤不能打断的输入。
    pub(super) fn has_challenger(&self, except: &str) -> bool {
        self.users.values().any(|u| {
            u.key != except && u.attempt == 0 && u.user().is_some_and(|v| v.event.may_preempt())
        })
    }
    pub(super) fn waiting_retry(&self, except: &str) -> Option<&PendingInput> {
        self.users
            .values()
            .find(|u| u.key != except && u.attempt > 0)
    }
    pub(super) fn user(&self, id: &str) -> Option<&PendingInput> {
        self.users
            .values()
            .find(|u| u.user().is_some_and(|v| v.event.input_id == id))
    }
    pub(super) fn get(&self, key: &str) -> Option<&PendingInput> {
        self.users.get(key).or_else(|| self.batches.get(key))
    }
    pub(super) fn get_mut(&mut self, key: &str) -> Option<&mut PendingInput> {
        self.users
            .get_mut(key)
            .or_else(|| self.batches.get_mut(key))
    }
    pub(super) fn remove(&mut self, key: &str) {
        self.users.shift_remove(key);
        self.batches.shift_remove(key);
    }
    pub(super) fn clear_restored(&mut self) {
        for batch in self.batches.values_mut() {
            batch.restored_unspoken = false;
        }
    }
    pub(super) fn batches(&self) -> impl Iterator<Item = &PendingInput> {
        self.batches.values()
    }
    pub(super) fn references(&self, id: &str) -> bool {
        self.batches().any(|b| b.members().iter().any(|x| x == id))
    }
    pub(super) fn by_reply<'a>(
        &'a self,
        target: &'a str,
    ) -> impl Iterator<Item = &'a PendingInput> {
        self.users
            .values()
            .chain(self.batches())
            .filter(move |u| u.reply.as_deref() == Some(target))
    }
    pub(super) fn is_empty(&self) -> bool {
        self.users.is_empty() && self.batches.is_empty()
    }
}
