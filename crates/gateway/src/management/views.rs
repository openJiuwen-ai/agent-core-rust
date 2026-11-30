//! UI-facing view types.
//!
//! These flatten gateway's nested state into shapes a UI can render directly.
//! `conversation_id` is deliberately promoted to the top level: it is the value
//! the Host must pass as the conversation key when it runs the task.

use crate::model::{Job, JobSpec};
use serde::Serialize;

#[derive(Clone, Debug, Serialize)]
pub struct TaskView {
    pub id: String,
    pub revision: u64,
    pub enabled: bool,
    pub finished: bool,
    pub spec: JobSpec,
    /// Channel instance this task posts to (`wechat`, `feishu`, ...).
    pub instance_id: String,
    /// Platform conversation id — the reply target.
    pub conversation_id: String,
    pub owner: String,
    pub next_fire: Option<i64>,
}

impl TaskView {
    pub fn from_job(job: &Job) -> Self {
        Self {
            id: job.id.clone(),
            revision: job.revision,
            enabled: job.enabled,
            finished: job.finished,
            spec: job.spec.clone(),
            instance_id: job.binding.target.instance_id.clone(),
            conversation_id: job.binding.target.conversation_id.clone(),
            owner: job.binding.owner.clone(),
            next_fire: (job.enabled && !job.finished).then_some(job.next_fire),
        }
    }
}

#[derive(Clone, Debug, Serialize)]
pub struct ChannelView {
    pub instance_id: String,
    /// Whether the service is currently running this instance.
    pub active: bool,
    pub proactive_text: bool,
    pub idempotent_send: bool,
}

#[derive(Clone, Debug, Default, Serialize)]
pub struct MaintenanceImpact {
    pub store_revision: u64,
    pub pending_count: usize,
    pub running_count: usize,
    pub dispatched_count: usize,
    pub delivery_count: usize,
    pub needs_review_count: usize,
}
