//! 每个主体只有一个有效时限，同一时刻按领域优先级和插入顺序处理。
use super::values::Time;
use std::collections::{BTreeSet, HashMap};

#[derive(Clone, Copy, Debug, Eq, Hash, PartialEq, Ord, PartialOrd)]
pub(super) enum Kind {
    Delegation,
    Input,
    Call,
    Protect,
    Round,
    Candidate,
    Race,
    B2,
    Window,
    Retry,
    UserRetry,
    BatchRetry,
    Write,
    Reply,
    Idle,
    Drain,
    Output,
}

#[derive(Clone, Debug, Eq, PartialEq, Ord, PartialOrd)]
pub(super) struct Entry {
    pub(super) at: Time,
    pub(super) kind: Kind,
    version: u64,
    pub(super) id: String,
}

#[derive(Default)]
pub(super) struct DeadlineIndex {
    by_key: HashMap<(Kind, String), Entry>,
    ordered: BTreeSet<Entry>,
    version: u64,
}
impl DeadlineIndex {
    pub(super) fn set(&mut self, kind: Kind, id: &str, at: Time) {
        let key = (kind, id.to_owned());
        if self.by_key.get(&key).is_some_and(|e| e.at == at) {
            return;
        }
        self.version += 1;
        let entry = Entry {
            at,
            kind,
            version: self.version,
            id: id.to_owned(),
        };
        if let Some(prior) = self.by_key.insert(key, entry.clone()) {
            self.ordered.remove(&prior);
        }
        self.ordered.insert(entry);
    }
    pub(super) fn remove(&mut self, kind: Kind, id: &str) {
        if let Some(entry) = self.by_key.remove(&(kind, id.into())) {
            self.ordered.remove(&entry);
        }
    }
    pub(super) fn due(&mut self, now: Time) -> Option<Entry> {
        if self.next()? > now {
            return None;
        }
        let entry = self.ordered.pop_first()?;
        self.by_key.remove(&(entry.kind, entry.id.clone()));
        Some(entry)
    }
    pub(super) fn next(&self) -> Option<Time> {
        self.ordered.first().map(|e| e.at)
    }
}
