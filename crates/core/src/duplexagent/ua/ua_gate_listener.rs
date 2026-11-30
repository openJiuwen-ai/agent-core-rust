//! Bridges U+A commits to [`SessionUaGate::mark_first_a`] when UA atomicity is
//! enabled. Mirrors Java `UaGateListener`.
//!
//! Java holds a base `ControllerConfig` and checks
//! `DuplexControllerConfigSupport.isSessionUaAtomicityEnabled(config)` via
//! `instanceof DuplexControllerConfig`. Rust takes the already-resolved
//! `Option<Arc<DuplexControllerConfig>>` directly (the downcast collapses to
//! `Some`/`None`).

use std::sync::Arc;

use crate::duplexagent::base::duplex_controller_config::DuplexControllerConfig;
use crate::duplexagent::base::duplex_controller_config_support::is_session_ua_atomicity_enabled;

use super::session_ua_gate::SessionUaGate;
use super::ua_commit_listener::UaCommitListener;

pub struct UaGateListener {
    gate: Arc<SessionUaGate>,
    duplex_config: Option<Arc<DuplexControllerConfig>>,
}

impl UaGateListener {
    pub fn new(
        gate: Arc<SessionUaGate>,
        duplex_config: Option<Arc<DuplexControllerConfig>>,
    ) -> Self {
        Self {
            gate,
            duplex_config,
        }
    }
}

impl UaCommitListener for UaGateListener {
    fn on_ua_pair_committed(&self, session_id: &str, ua_turn_seq: i32) {
        if is_session_ua_atomicity_enabled(self.duplex_config.as_deref()) {
            self.gate.mark_first_a(session_id, ua_turn_seq);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::controller::config::ControllerConfig;

    fn duplex_with_atomicity(enabled: bool) -> Arc<DuplexControllerConfig> {
        let mut cfg = DuplexControllerConfig::new(ControllerConfig::default_config());
        cfg.set_enable_session_ua_atomicity(enabled);
        Arc::new(cfg)
    }

    #[test]
    fn marks_gate_when_atomicity_enabled() {
        let gate = Arc::new(SessionUaGate::new());
        gate.register_turn("s1");
        let listener = UaGateListener::new(Arc::clone(&gate), Some(duplex_with_atomicity(true)));
        listener.on_ua_pair_committed("s1", 0);
        let blob = gate.export_state("s1");
        assert_eq!(blob["last_completed"], 0);
    }

    #[test]
    fn skips_gate_when_atomicity_disabled() {
        let gate = Arc::new(SessionUaGate::new());
        gate.register_turn("s1");
        let listener = UaGateListener::new(Arc::clone(&gate), Some(duplex_with_atomicity(false)));
        listener.on_ua_pair_committed("s1", 0);
        let blob = gate.export_state("s1");
        assert_eq!(blob["last_completed"], -1);
    }

    #[test]
    fn skips_gate_when_not_duplex() {
        let gate = Arc::new(SessionUaGate::new());
        gate.register_turn("s1");
        let listener = UaGateListener::new(Arc::clone(&gate), None);
        listener.on_ua_pair_committed("s1", 0);
        let blob = gate.export_state("s1");
        assert_eq!(blob["last_completed"], -1);
    }
}
