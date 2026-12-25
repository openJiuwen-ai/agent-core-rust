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

pub(super) struct SessionState {
    pub(super) snapshot: Snapshot,
    pub(super) config: Arc<Config>,
    pub(super) identity: Arc<Identity>,
    pub(super) inputs: PendingInputs,
    pub(super) groups: IndexMap<String, ToolGroup>,
    pub(super) calls: IndexMap<String, CallState>,
    pub(super) retired: HashMap<String, CallReceipt>,
    pub(super) commits: HashMap<String, (usize, bool)>,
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
    pub(super) window: Option<MergeWindow>,
    pub(super) window_cycle: u64,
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
            window: None,
            window_cycle: 0,
            epoch: 0,
            permit: 0,
            segment: 0,
            iterations: 0,
            limit_reported: false,
            output: OutputBuffer::default(),
        }
    }
    pub(super) fn owns_turn(view: &View, id: &str) -> bool {
        view.environment
            .get("inputId")
            .is_some_and(|value| value == id)
    }

    pub(super) fn turn_pending(&self, id: &str) -> bool {
        if self.inputs.user(id).is_some()
            || self
                .active
                .as_ref()
                .is_some_and(|r| Self::owns_turn(&r.view, id))
            || self
                .writes
                .values()
                .any(|w| w.input_id.as_deref() == Some(id))
            || self
                .output
                .queues
                .values()
                .flatten()
                .any(|f| Self::owns_turn(&f.view, id))
        {
            return true;
        }
        self.groups.values().any(|g| {
            g.input_attributes
                .get("inputId")
                .is_some_and(|value| value == id)
                && g.members.iter().any(|key| {
                    let c = &self.calls[key];
                    !c.answer_closed
                        && (!c.terminal()
                            || c.pending.is_some()
                            || c.following.is_some()
                            || self.inputs.references(key))
                })
        })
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
