use super::{
    super::session_api::{Call, Report},
    effect::{Effect, ExecutionTask, Projection},
    loop_event::ProjectionStage,
    values::*,
};
use std::{collections::HashMap, sync::Arc};

pub(super) struct CallState {
    pub(super) group: String,
    pub(super) plan: Call,
    pub(super) catalog: u64,
    pub(super) strategy: Option<Strategy>,
    pub(super) deadline: Time,
    pub(super) attempt: u32,
    pub(super) phase: CallPhase,
    pub(super) permit: Option<Permit>,
    pub(super) granted: bool,
    pub(super) sent: bool,
    pub(super) stopped: bool,
    pub(super) answer_closed: bool,
    pub(super) working: bool,
    pub(super) execution: Option<ExecutionTask>,
    pub(super) projecting: Option<Arc<Projection>>,
    pub(super) stage: Option<ProjectionStage>,
    pub(super) final_fact: bool,
    pub(super) progress_replied: bool,
    pub(super) retry_due: bool,
    pub(super) retry_cause: Option<Report>,
    pub(super) uncertain: bool,
    pub(super) blockers: Vec<String>,
    pub(super) pending: Option<Delivery>,
    pub(super) following: Option<Delivery>,
    pub(super) reports: HashMap<DeliveryKey, ReportDigest>,
}

impl CallState {
    pub(super) fn new(group: String, plan: Call, catalog: &Catalog, deadline: Time) -> Self {
        Self {
            group,
            strategy: catalog.by_name.get(&plan.name).cloned(),
            plan,
            catalog: catalog.revision,
            deadline,
            attempt: 1,
            phase: CallPhase::Registered,
            permit: None,
            granted: false,
            sent: false,
            stopped: false,
            answer_closed: false,
            working: false,
            execution: None,
            projecting: None,
            stage: None,
            final_fact: false,
            progress_replied: false,
            retry_due: false,
            retry_cause: None,
            uncertain: false,
            blockers: Vec::new(),
            pending: None,
            following: None,
            reports: HashMap::new(),
        }
    }
    pub(super) fn revoke_projection(&mut self, effects: &mut Vec<Effect>) {
        if let Some(task) = self.projecting.take() {
            self.stage = None;
            task.authority.revoked.cancel();
            effects.push(Effect::RevokeProjection(task));
        }
    }
    pub(super) fn terminal(&self) -> bool {
        self.phase == CallPhase::Terminal
    }
    pub(super) fn satisfied(&self) -> bool {
        self.terminal() || self.answer_closed || self.pending.is_some()
    }
    pub(super) fn blocks_dispatch(&self) -> bool {
        !self.terminal() && !self.final_fact
    }
    pub(super) fn reset_attempt(&mut self, effects: &mut Vec<Effect>) {
        self.revoke_projection(effects);
        self.attempt += 1;
        self.granted = false;
        self.stopped = false;
        self.sent = false;
        self.retry_due = false;
        self.retry_cause = None;
        // 新尝试未发送，不能推翻前一次执行结果未知的事实。
    }
    pub(super) fn key(&self, id: &str, version: i64) -> DeliveryKey {
        DeliveryKey {
            group: self.group.clone(),
            call_id: self.plan.call_id.clone(),
            attempt: self.attempt,
            delivery_id: id.into(),
            version,
        }
    }
}
