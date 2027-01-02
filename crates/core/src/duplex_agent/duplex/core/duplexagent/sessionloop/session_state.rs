//! 每代实例持有唯一可写状态。端口仅取得独立的快照。
use super::{
    super::session_api::*, call_state::CallState, deadline_index::DeadlineIndex,
    delegation_state::DelegationState, merge_window::MergeWindow, output_buffer::OutputBuffer,
    pending_inputs::PendingInputs, round_state::RoundState, tool_group::ToolGroup, values::*,
};
use indexmap::IndexMap;
use std::{
    collections::{BTreeMap, HashMap, HashSet},
    sync::Arc,
};

pub(super) struct Window {
    pub(super) timing: MergeWindow,
    pub(super) config: Arc<Config>,
}

pub(super) struct SessionState {
    pub(super) snapshot: Snapshot,
    pub(super) config: Arc<Config>,
    pub(super) identity: Arc<Identity>,
    pub(super) inputs: PendingInputs,
    pub(super) groups: IndexMap<String, ToolGroup>,
    pub(super) calls: IndexMap<String, CallState>,
    pub(super) retired: HashMap<String, CallReceipt>,
    pub(super) commits: HashMap<String, CommitReceipt>,
    pub(super) last_answer_blank: bool,
    pub(super) consumed: HashSet<DeliveryKey>,
    pub(super) writes: HashMap<String, PendingWrite>,
    pub(super) confirmed: BTreeMap<u64, u64>,
    pub(super) retired_targets: HashSet<String>,
    pub(super) delegations: IndexMap<String, DelegationState>,
    pub(super) persisted: u64,
    pub(super) draining: bool,
    pub(super) idle_since: Option<Time>,
    pub(super) catalog: Arc<Catalog>,
    pub(super) active: Option<RoundState>,
    pub(super) closed: bool,
    pub(super) deadlines: DeadlineIndex,
    pub(super) windows: IndexMap<u64, Window>,
    pub(super) window_cycle: u64,
    // 只保留已提交且仍需等待工具、输出或写入确认的输入。
    pub(super) completions: IndexMap<String, Receipt>,
    pub(super) epoch: u64,
    pub(super) permit: u64,
    pub(super) segment: u64,
    pub(super) iterations: u32,
    pub(super) limit_reported: bool,
    pub(super) output: OutputBuffer,
}
impl SessionState {
    pub(super) fn new(
        snapshot: Snapshot,
        config: Arc<Config>,
        identity: Arc<Identity>,
        catalog: Arc<Catalog>,
    ) -> Self {
        Self {
            last_answer_blank: snapshot
                .history
                .last()
                .is_none_or(|m| m.content.trim().is_empty()),
            persisted: snapshot.revision,
            snapshot,
            config,
            identity,
            catalog,
            inputs: PendingInputs::default(),
            groups: IndexMap::new(),
            calls: IndexMap::new(),
            retired: HashMap::new(),
            commits: HashMap::new(),
            consumed: HashSet::new(),
            writes: HashMap::new(),
            confirmed: BTreeMap::new(),
            retired_targets: HashSet::new(),
            delegations: IndexMap::new(),
            draining: false,
            idle_since: None,
            active: None,
            closed: false,
            deadlines: DeadlineIndex::default(),
            windows: IndexMap::new(),
            window_cycle: 0,
            completions: IndexMap::new(),
            epoch: 0,
            permit: 0,
            segment: 0,
            iterations: 0,
            limit_reported: false,
            output: OutputBuffer::default(),
        }
    }
    // 一次遍历找出仍有后续工作的输入，避免每个等待者都扫描一遍工具和输出。
    pub(super) fn pending_inputs(&self) -> HashSet<&String> {
        let mut pending = HashSet::new();
        if let Some(r) = &self.active {
            pending.extend(r.view.environment.get("inputId"));
        }
        pending.extend(self.writes.values().filter_map(|w| w.input_id.as_ref()));
        for frame in self.output.queues.values().flatten() {
            pending.extend(frame.view.environment.get("inputId"));
        }
        for call in self.calls.values() {
            if !call.answer_closed
                && (!call.terminal() || call.pending.is_some() || call.following.is_some())
            {
                pending.extend(self.groups[&call.group].input_attributes.get("inputId"));
            }
        }
        pending
    }

    pub(super) fn reserve(&mut self, resource: Resource) -> Permit {
        self.permit += 1;
        Permit {
            generation: self.identity.generation,
            resource,
            number: self.permit,
        }
    }
    /// 仅推进连续确认的区间，乱序确认不能越过缺失版本。
    pub(super) fn confirm_revision(&mut self, revision: u64) {
        let mut first = revision;
        if let Some((&key, &last)) = self.confirmed.range(..revision).next_back() {
            if last.checked_add(1) == Some(revision) {
                first = key;
                self.confirmed.remove(&key);
            }
        }
        let last = revision
            .checked_add(1)
            .and_then(|n| self.confirmed.remove(&n))
            .unwrap_or(revision);
        if self.persisted.checked_add(1) == Some(first) {
            self.persisted = last;
        } else {
            self.confirmed.insert(first, last);
        }
    }
}
