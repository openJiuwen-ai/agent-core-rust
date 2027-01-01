//! 归档准备在邮箱外完成。只将受检的整段结果交给原轮次，永远不在端口回调中发布。
use super::{
    super::session_api::*, agent_runtime::Unique, boundary, scheduler::Clock, values::Authority,
};
use futures::FutureExt;
use std::{panic::AssertUnwindSafe, sync::Arc};

pub(super) struct ArchiveTask {
    pub(super) key: Arc<ArchiveKey>,
    pub(super) draft: Write,
    pub(super) origin: Arc<View>,
    pub(super) authority: Arc<Authority>,
}

pub(super) type Approval = Result<Vec<Message>, &'static str>;

impl ArchiveTask {
    pub(super) async fn prepare(&self, port: &dyn ArchiveEngine, clock: Clock) -> Approval {
        let live = self.authority.live(clock);
        if !live.active() {
            return Err("TIMEOUT");
        }
        let request = ArchiveRequest {
            key: (*self.key).clone(),
            draft: self.draft.clone(),
            origin: (*self.origin).clone(),
            remaining: boundary::remaining(self.authority.until, clock.now()),
            live,
        };
        let result = AssertUnwindSafe(port.prepare_archive(request))
            .catch_unwind()
            .await
            .map_err(|_| "FAILED")?
            .map_err(|_| "FAILED")?;
        if result.key != *self.key
            || result.segment.len() != self.draft.segment.len()
            || !self
                .draft
                .segment
                .iter()
                .zip(&result.segment)
                .all(|(a, b)| valid_edit(a, b))
        {
            return Err("INVALID");
        }
        Ok(result.segment)
    }
}

fn valid_edit(before: &Message, after: &Message) -> bool {
    if !boundary::same_identity(before, after) {
        return false;
    }
    if before.metadata_json == after.metadata_json {
        return true;
    }
    let (Ok(Unique(original)), Ok(Unique(edited))) = (
        serde_json::from_str(&before.metadata_json),
        serde_json::from_str(&after.metadata_json),
    ) else {
        return false;
    };
    original.is_object()
        && edited.is_object()
        && [
            "messageId",
            "progress",
            "incomplete",
            "version",
            "deliveryId",
        ]
        .iter()
        .all(|k| original.get(k) == edited.get(k))
}
