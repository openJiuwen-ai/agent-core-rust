//! 按写入先后淘汰的短期任务快照，仅对同一处理器、任务和亲和键可见。
use super::*;
use indexmap::IndexMap;

const MAX_CHARS: usize = 4 * 1024 * 1024;

struct Snapshot {
    link: String,
    body: Value,
    size: usize,
    terminal: bool,
    at: Instant,
}

pub(super) struct TaskSnapshots {
    entries: IndexMap<String, Snapshot>,
    size: usize,
    capacity: usize,
    lifetime: Duration,
}
impl Default for TaskSnapshots {
    fn default() -> Self {
        Self::new(512, Duration::from_secs(120))
    }
}
impl TaskSnapshots {
    fn new(capacity: usize, lifetime: Duration) -> Self {
        Self {
            entries: IndexMap::new(),
            size: 0,
            capacity,
            lifetime,
        }
    }
    pub(super) fn clear(&mut self) {
        self.entries.clear();
        self.size = 0;
    }
    fn discard_first(&mut self) {
        if let Some((_, entry)) = self.entries.shift_remove_index(0) {
            self.size -= entry.size;
        }
    }
    fn expire(&mut self, now: Instant) {
        while self
            .entries
            .first()
            .is_some_and(|(_, s)| now.duration_since(s.at) >= self.lifetime)
        {
            self.discard_first();
        }
    }
    pub(super) fn put(&mut self, id: &str, link: &str, body: &Value, terminal: bool) {
        let now = Instant::now();
        self.expire(now);
        if let Some(current) = self.entries.get(id) {
            if current.terminal
                || current.link != link
                || body["status"]["state"] == "TASK_STATE_SUBMITTED"
            {
                return;
            }
            self.size -= current.size;
            self.entries.shift_remove(id);
        }
        let size = body.to_string().encode_utf16().count();
        if size > MAX_CHARS {
            return;
        }
        self.entries.insert(
            id.to_owned(),
            Snapshot {
                link: link.into(),
                body: body.clone(),
                size,
                terminal,
                at: now,
            },
        );
        self.size += size;
        while self.entries.len() > self.capacity || self.size > MAX_CHARS {
            self.discard_first();
        }
    }
    pub(super) fn read(&mut self, id: &str, link: &str) -> Option<Value> {
        self.expire(Instant::now());
        self.entries
            .get(id)
            .filter(|s| s.link == link)
            .map(|s| s.body.clone())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn terminal_never_regresses_or_extends_the_original_ttl() {
        let mut snapshots = TaskSnapshots::new(2, Duration::from_secs(10));
        snapshots.put("a", "one", &json!(1), true);
        let at = snapshots.entries["a"].at;
        snapshots.put("a", "one", &json!(2), false);
        snapshots.put("a", "two", &json!(3), true);
        assert_eq!(snapshots.read("a", "one"), Some(json!(1)));
        assert_eq!(snapshots.read("a", "two"), None);
        snapshots.expire(at + Duration::from_secs(10));
        assert_eq!(snapshots.read("a", "one"), None);
    }
    #[test]
    fn late_submission_capacity_and_oversized_replacement() {
        let mut snapshots = TaskSnapshots::new(2, Duration::from_secs(10));
        snapshots.put("a", "one", &json!({"progress":1}), false);
        snapshots.put(
            "a",
            "one",
            &json!({"status":{"state":"TASK_STATE_SUBMITTED"}}),
            false,
        );
        assert_eq!(snapshots.read("a", "one"), Some(json!({"progress":1})));
        snapshots.put("b", "one", &json!(2), false);
        snapshots.put("c", "one", &json!(3), true);
        assert!(snapshots.read("a", "one").is_none());
        snapshots.put("b", "one", &json!("x".repeat(MAX_CHARS + 1)), true);
        assert!(snapshots.read("b", "one").is_none());
    }
}
