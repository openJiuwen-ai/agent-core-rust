use super::{super::session_api::Attributes, values::Config};
use std::sync::Arc;

/// 第一批工具保持计划顺序。后续结果沿用输入到达时的路由。
#[derive(Clone, Debug)]
pub(super) struct ToolGroup {
    pub(super) id: String,
    pub(super) config: Arc<Config>,
    pub(super) turn: u64,
    pub(super) source: String,
    pub(super) reply: Option<String>,
    pub(super) members: Vec<String>,
    pub(super) input_attributes: Attributes,
    pub(super) from_matcher: bool,
    pub(super) in_window: bool,
    pub(super) released: bool,
    pub(super) restored_deadline: super::values::Time,
    pub(super) answer_closed: bool,
}

impl ToolGroup {
    pub(super) fn in_window_for(&self, version: u64) -> bool {
        self.in_window && self.config.version == version
    }
}
