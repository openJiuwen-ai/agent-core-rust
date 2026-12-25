//! 发布与存储解耦。按代绑定宿主端口，存储回调没有写历史的能力。
use super::{super::session_api::*, boundary};
use std::sync::{
    atomic::{AtomicU64, Ordering},
    Arc,
};

pub(super) struct ContextEngine {
    pub(super) port: Arc<dyn Context>,
    revision: AtomicU64,
    initial: Attributes,
}
impl ContextEngine {
    pub(super) fn new(port: Arc<dyn Context>, revision: u64, initial: Attributes) -> Self {
        Self {
            port,
            revision: AtomicU64::new(revision),
            initial,
        }
    }
    pub(super) async fn window(
        &self,
        mut input: RoundInput,
        purpose: WindowUse,
    ) -> PortResult<RoundInput> {
        if input.view.revision != self.revision.load(Ordering::Acquire) {
            return Err(PortError::invalid("stale window"));
        }
        let mut rows = self.port.get_context_window(&input, purpose).await?;
        let n = rows
            .len()
            .checked_sub(input.input.len())
            .ok_or_else(|| PortError::invalid("missing frozen input"))?;
        let known = &input.view.history;
        let offset = known
            .len()
            .checked_sub(n)
            .ok_or_else(|| PortError::invalid("foreign history row"))?;
        if offset > 0 && n > 0 && rows[0].role != "U" {
            return Err(PortError::invalid("partial history block"));
        }
        if !known[offset..]
            .iter()
            .chain(&input.input)
            .zip(&rows)
            .all(|(a, b)| boundary::same_identity(a, b))
        {
            return Err(PortError::invalid("changed frozen identity"));
        }
        input.input = rows.split_off(n);
        input.view.history = rows.into();
        Ok(input)
    }
    pub(super) fn add_messages(
        &self,
        before: &Snapshot,
        accepted: &mut Write,
        origin: &View,
    ) -> Snapshot {
        debug_assert_eq!(accepted.expected_revision, before.revision);
        debug_assert_eq!(accepted.revision, before.revision + 1);
        let edits = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
            self.port.process(accepted, origin)
        }));
        let mut snapshot = before.append_checked(accepted, edits.ok().and_then(Result::ok));
        snapshot.environment.extend(self.initial.clone());
        self.revision.store(snapshot.revision, Ordering::Release);
        snapshot
    }
}

impl Snapshot {
    /// 将连续的写入应用到独立上下文快照。供宿主直接使用异步上下文端口时复用会话的归档校验。
    ///
    /// 无效的投影保留原始内容。有效投影会同步写回 `accepted`，供调用方持久化。
    ///
    /// # Errors
    /// 写入未紧接当前修订时返回错误，不修改写入或原快照。
    pub fn append(&self, accepted: &mut Write, edits: Vec<Message>) -> PortResult<Self> {
        if self.revision != accepted.expected_revision
            || self.revision.checked_add(1) != Some(accepted.revision)
        {
            return Err(PortError::invalid("non-contiguous append"));
        }
        Ok(self.append_checked(accepted, Some(edits)))
    }

    fn append_checked(&self, accepted: &mut Write, edits: Option<Vec<Message>>) -> Self {
        match edits {
            Some(items)
                if items.len() == accepted.segment.len()
                    && items.iter().zip(&accepted.segment).all(|(a, b)| {
                        boundary::same_identity(a, b) && (a.role == "T" || a.content == b.content)
                    }) =>
            {
                for m in &items {
                    accepted
                        .parts
                        .insert(format!("history/{}", m.id), m.content.clone());
                }
                accepted.segment = items;
            }
            _ => log::warn!("忽略无效的历史编辑"),
        }
        let mut snapshot = self.clone();
        snapshot.revision = accepted.revision;
        snapshot.history = self
            .history
            .iter()
            .chain(&accepted.segment)
            .cloned()
            .collect::<Vec<_>>()
            .into();
        for (k, v) in &accepted.parts {
            if let Some(key) = k.strip_prefix("environment.") {
                snapshot.environment.insert(key.into(), v.clone());
            }
            if let Some(key) = k.strip_prefix("reference.") {
                snapshot.references.insert(key.into(), v.clone());
            }
        }
        snapshot
    }
}
