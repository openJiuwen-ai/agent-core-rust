//! Validate and persist inbound messages before the platform acknowledges them.
//!
//! Persisting first (then ACKing the platform) is what lets the Host UI claim
//! the work later with `poll_inbound`: a platform retry cannot duplicate it, and
//! a Host crash cannot lose it.

use crate::{
    deps::GatewayDeps, model::*, store::FileGatewayStore, types::RunIdentity, Error, Result,
};
use serde::Serialize;
use std::sync::Arc;

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Accepted {
    New(String),
    Duplicate(String),
}

/// One inbox item handed to the Host UI.
///
/// Carries `conversation_id` (the platform chat id) which the Host uses as the
/// conversation key for `invokeAgent`. There is deliberately no `session_id`:
/// session ownership moved to the UI.
#[derive(Clone, Debug, Serialize)]
pub struct InboundWork {
    pub work_id: String,
    pub instance_id: String,
    pub tenant_id: String,
    pub conversation_id: String,
    pub owner: String,
    pub prompt: String,
    pub created_at: i64,
}

#[derive(Clone)]
pub struct InboundSink {
    pub(super) store: Arc<FileGatewayStore>,
    pub(super) deps: GatewayDeps,
    pub(super) instance_id: String,
    pub(super) clock: Arc<dyn Clock>,
}

impl InboundSink {
    pub fn accept(&self, message: VerifiedMessage) -> Result<Accepted> {
        message.binding.validate()?;
        if message.binding.target.instance_id != self.instance_id
            || message.event_id.trim().is_empty()
            || message.event_id.len() > 512
            || message.text.trim().is_empty()
            || message.text.len() > 32768
        {
            return Err(Error::Invalid("invalid inbound event".into()));
        }
        self.deps.policy.check_binding(&message.binding)?;
        let key = serde_json::to_string(&(
            &self.instance_id,
            &message.binding.target.tenant_id,
            &message.event_id,
        ))?;
        self.store.update(|s| {
            if let Some(w) = s
                .work
                .values()
                .find(|w| matches!(&w.source,WorkSource::Inbox{event_key} if event_key==&key))
            {
                if w.binding != message.binding || w.prompt != message.text {
                    return Err(Error::Conflict(
                        "event ID reused with different payload".into(),
                    ));
                }
                return Ok(Accepted::Duplicate(w.id.clone()));
            }
            let session = s
                .sessions
                .entry(message.binding.session_key())
                .or_insert_with(new_id)
                .clone();
            let id = new_id();
            let work = WorkItem {
                sequence: s.revision + 1,
                id: id.clone(),
                identity: RunIdentity {
                    session_id: session,
                    run_id: id.clone(),
                    agent_id: "channel".into(),
                    parent_run_id: None,
                },
                binding: message.binding,
                source: WorkSource::Inbox { event_key: key },
                prompt: message.text,
                created_at: self.clock.now(),
                status: WorkStatus::Pending,
                result: None,
                error: None,
            };
            s.work.insert(id.clone(), work);
            Ok(Accepted::New(id))
        })
    }
}
