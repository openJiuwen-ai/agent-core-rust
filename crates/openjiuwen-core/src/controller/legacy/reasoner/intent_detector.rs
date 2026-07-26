//! Legacy intent detector contract. Mirrors Java
//! `com.openjiuwen.core.controller.legacy.reasoner.IntentDetector`.
//!
//! Java's `detect` returns `IntentDetectionController.Intent` (nullable). Rust
//! returns `Option<Intent>` to model the null case (`AgentReasoner::detect`
//! returns `None` when no detector is wired).

use std::sync::Arc;

use async_trait::async_trait;

use crate::controller::legacy::config::ReasonerConfig;
use crate::controller::legacy::event::Event;
use crate::controller::legacy::intent_detection_controller::Intent;
use crate::session::agent_session::AgentSessionApi;

/// Legacy intent detector contract. Mirrors Java `IntentDetector`.
#[async_trait]
pub trait IntentDetector: Send + Sync {
    /// Detect the intent for an event. Mirrors Java `detect(Event, Session,
    /// ReasonerConfig)`.
    async fn detect(
        &self,
        event: &Event,
        session: Arc<AgentSessionApi>,
        config: &ReasonerConfig,
    ) -> Option<Intent>;
}
