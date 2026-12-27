use super::effect::SendFrame;
use indexmap::IndexMap;
use std::collections::{HashMap, HashSet, VecDeque};

#[derive(Default)]
pub(super) struct Segment {
    pub(super) prefix: String,
    pub(super) cursor: u64,
}

/// 保存连续确认的 UTF-8 字节边界，只有完整确认的片段才能进入回复。
#[derive(Default)]
pub(super) struct Acknowledgement {
    pub(super) epoch: u64,
    pub(super) confirmed_bytes: usize,
    pub(super) first_unconfirmed: Option<(String, u64)>,
}
#[derive(Default)]
pub(super) struct OutputBuffer {
    pub(super) acknowledgements: HashMap<String, Acknowledgement>,
    pub(super) queues: IndexMap<String, VecDeque<SendFrame>>,
    pub(super) sending: HashSet<String>,
}
impl OutputBuffer {
    pub(super) fn enqueue(&mut self, frame: SendFrame) {
        self.queues
            .entry(frame.view.output_target.clone())
            .or_default()
            .push_back(frame);
    }
    pub(super) fn runnable(&self) -> bool {
        self.queues.keys().any(|k| !self.sending.contains(k))
    }
}
