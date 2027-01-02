//! 在发布前一次性检查调用标识、消息身份和消费版本，失败时不改变会话。
use super::{
    super::session_api::*, round_state::RoundState, session_state::SessionState, values::*,
};
use std::collections::HashSet;

pub(super) struct CommitDraft {
    pub(super) answer: Answer,
    pub(super) consumed: HashSet<DeliveryKey>,
    pub(super) increment: u32,
    pub(super) write: Write,
}

pub(super) enum Conflict {
    Unsafe,
    Plan(String),
    Prefix,
}

pub(super) fn safe_content(answer: &Answer, frozen: bool) -> bool {
    !answer.text.trim().is_empty() || frozen && answer.silent
}
impl CommitDraft {
    // 校验重建后的草稿和提案仍一一对应，更新正文与待持久化分片。
    pub(super) fn approve(&mut self, segment: Vec<Message>) -> bool {
        if self.write.segment.len() != segment.len()
            || !self
                .write
                .segment
                .iter()
                .zip(&segment)
                .all(|(a, b)| super::boundary::same_identity(a, b))
        {
            return false;
        }
        for row in &segment {
            self.write
                .parts
                .insert(format!("history/{}", row.id), row.content.clone());
        }
        self.write.segment = segment;
        true
    }

    pub(super) fn build(
        state: &SessionState,
        r: &RoundState,
        mut answer: Answer,
        interrupted: bool,
    ) -> Result<Self, Conflict> {
        let safety = r.safe_answer.is_some();
        let fixed = r.fixed || r.fallback_reason.is_some();
        if safety && !safe_content(&answer, true) {
            return Err(Conflict::Unsafe);
        }
        if (safety || fixed) && !answer.calls.is_empty() {
            return Err(Conflict::Plan("prepared plan".into()));
        }
        if !answer.text.starts_with(&r.output.prefix) {
            return Err(Conflict::Prefix);
        }
        let frozen = r
            .frozen
            .as_ref()
            .ok_or_else(|| Conflict::Plan("missing freeze".into()))?;
        let mut seen = HashSet::new();
        answer.calls.retain(|p| !p.name.trim().is_empty());
        for p in &answer.calls {
            if p.call_id.trim().is_empty()
                || !seen.insert(&p.call_id)
                || state.calls.contains_key(&p.call_id)
                || state.retired.contains_key(&p.call_id)
            {
                return Err(Conflict::Plan(format!("conflicting call {}", p.call_id)));
            }
        }
        let mut consumed = HashSet::new();
        for d in &r.claimed {
            let pending = state
                .calls
                .get(&d.key.call_id)
                .and_then(|c| c.pending.as_ref());
            if pending.map(|p| &p.key) != Some(&d.key)
                || state.consumed.contains(&d.key)
                || !consumed.insert(d.key.clone())
            {
                return Err(Conflict::Plan("stale or consumed delivery".into()));
            }
        }
        let revision = frozen
            .view
            .revision
            .checked_add(1)
            .ok_or_else(|| Conflict::Plan("revision overflow".into()))?;
        let mut id = format!("{}/a", r.commit);
        if r.user() && id == r.view.origin_id {
            id.push_str("/1")
        }
        let mut segment = frozen.items.clone();
        segment.push(Message {
            role: "A".into(),
            calls: answer.calls.clone(),
            incomplete: interrupted,
            ..Message::user(id, &answer.text)
        });
        let mut parts = Attributes::new();
        for m in &segment {
            if parts
                .insert(format!("history/{}", m.id), m.content.clone())
                .is_some()
            {
                return Err(Conflict::Plan("duplicate segment message".into()));
            }
        }
        for (k, v) in &frozen.view.environment {
            if k.starts_with("persist.environment.") || k.starts_with("persist.reference.") {
                parts.insert(k["persist.".len()..].into(), v.clone());
            }
        }
        let increment =
            u32::from(interrupted || !(safety || fixed || r.matched && answer.calls.is_empty()));
        Ok(Self {
            increment,
            answer,
            consumed,
            write: Write {
                scope: frozen.view.scope.clone(),
                commit_id: r.commit.clone(),
                expected_revision: frozen.view.revision,
                revision,
                segment,
                parts,
            },
        })
    }
}
