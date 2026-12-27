use super::{effect::ReplyTask, received_input::ReceivedInput, values::Time};
use indexmap::IndexMap;
use std::collections::HashMap;

pub(super) struct DelegationState {
    pub(super) input: String,
    pub(super) target: String,
    pub(super) deadline: Time,
    pub(super) receipt: String,
    pub(super) facts: Vec<String>,
    pub(super) pending_output: HashMap<String, String>,
    pub(super) delivered: IndexMap<String, String>,
    pub(super) required_revision: u64,
    pub(super) reply_facts: Vec<String>,
    pub(super) reply_intents: Vec<String>,
    pub(super) stage_sent: bool,
    pub(super) needs_input: bool,
    pub(super) committed: bool,
    pub(super) silent: bool,
    pub(super) terminal: Option<ReplyTask>,
    pub(super) status: String,
    pub(super) attempts: u32,
}
impl DelegationState {
    pub(super) fn new(user: &ReceivedInput, target: String, receipt: String) -> Self {
        Self {
            input: user.event.input_id.clone(),
            target,
            deadline: user.deadline,
            receipt,
            facts: Vec::new(),
            pending_output: HashMap::new(),
            delivered: IndexMap::new(),
            required_revision: 0,
            reply_facts: Vec::new(),
            reply_intents: Vec::new(),
            stage_sent: false,
            needs_input: false,
            committed: false,
            silent: false,
            terminal: None,
            status: String::new(),
            attempts: 0,
        }
    }
    pub(super) fn sealed(&self) -> bool {
        self.terminal.is_some()
    }
}
