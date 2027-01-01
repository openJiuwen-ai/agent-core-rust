use super::{
    super::session_api::*, output_buffer::Segment, pending_input::PendingInput, values::*,
};
use std::{
    collections::{HashMap, HashSet},
    sync::Arc,
};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Phase {
    Preparing,
    WaitModel,
    Running,
    Finalizing,
    Archiving,
    Ended,
}

pub(super) struct Proposal {
    pub(super) key: Arc<ArchiveKey>,
    pub(super) original: Answer,
    pub(super) interrupted: bool,
    pub(super) notify_interruption: bool,
}

pub(super) struct RoundState {
    pub(super) proposal: Option<Proposal>,
    pub(super) commit: String,
    pub(super) input: PendingInput,
    pub(super) catalog: Arc<Catalog>,
    pub(super) view: Arc<View>,
    pub(super) phase: Phase,
    pub(super) frozen: Option<Arc<Frozen>>,
    pub(super) claimed: Vec<Delivery>,
    pub(super) permit: Option<Permit>,
    pub(super) prepared: bool,
    pub(super) effective_attributes: Attributes,
    pub(super) granted: bool,
    pub(super) stage_deadline: Time,
    pub(super) authority: Arc<Authority>,
    pub(super) fixed: bool,
    pub(super) tool_delta: bool,
    pub(super) progress_only: bool,
    pub(super) interrupted_by: String,
    pub(super) matched: bool,
    pub(super) winner: String,
    pub(super) fallback_reason: Option<String>,
    pub(super) racing: bool,
    pub(super) model_winner: bool,
    pub(super) pre_index: usize,
    pub(super) protect_until: Option<Time>,
    pub(super) output: Segment,
    pub(super) frames: Vec<Frame>,
    pub(super) pending: HashSet<String>,
    pub(super) candidates: HashMap<String, Answer>,
    pub(super) model_error: Option<(String, bool)>,
    pub(super) model_answer: Option<Answer>,
    pub(super) safe_answer: Option<Answer>,
}
impl RoundState {
    pub(super) fn new(
        view: View,
        input: PendingInput,
        catalog: Arc<Catalog>,
        commit: String,
        stage_deadline: Time,
    ) -> Self {
        Self {
            proposal: None,
            commit,
            input,
            catalog,
            view: view.into(),
            phase: Phase::Preparing,
            frozen: None,
            claimed: vec![],
            permit: None,
            prepared: false,
            effective_attributes: Attributes::new(),
            granted: false,
            stage_deadline,
            authority: Authority::new(stage_deadline),
            fixed: false,
            tool_delta: false,
            progress_only: false,
            interrupted_by: String::new(),
            matched: false,
            winner: String::new(),
            fallback_reason: None,
            racing: false,
            model_winner: false,
            pre_index: 0,
            protect_until: None,
            output: Segment::default(),
            frames: Vec::new(),
            pending: HashSet::new(),
            candidates: HashMap::new(),
            model_error: None,
            model_answer: None,
            safe_answer: None,
        }
    }
    pub(super) fn user(&self) -> bool {
        self.input.user().is_some()
    }
    pub(super) fn begin(&mut self) -> Arc<Authority> {
        self.authority.revoked.cancel();
        self.authority = Authority::new(self.stage_deadline);
        self.authority.clone()
    }
    pub(super) fn frozen(&self) -> Arc<Frozen> {
        self.frozen.clone().expect("生成与提交前必须冻结输入")
    }
    pub(super) fn winner(&self) -> String {
        if self.matched {
            format!("MATCHER/{}", self.winner)
        } else if self.safe_answer.is_some() {
            "SAFE".into()
        } else if self.fixed {
            "PREPARED".into()
        } else {
            "LLM".into()
        }
    }
}
