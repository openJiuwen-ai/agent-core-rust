//! Duplex-agent UA (user-agent turn atomicity) support. Mirrors Java
//! `com.openjiuwen.core.duplexagent.ua`.

pub mod no_op_ua_commit_listener;
pub mod session_shared_context_buffer;
pub mod session_ua_gate;
pub mod ua_commit_helper;
pub mod ua_commit_listener;
pub mod ua_gate_listener;

pub use no_op_ua_commit_listener::NoOpUaCommitListener;
pub use session_ua_gate::SessionUaGate;
pub use ua_commit_helper::{
    commit_background_completion_ta_pair, commit_background_completion_ua_pair, commit_ta_pair,
    commit_ua_pair, commit_ua_pair_text, is_checkpoint_persist_enabled,
    set_checkpoint_persist_enabled,
};
pub use ua_commit_listener::UaCommitListener;
pub use ua_gate_listener::UaGateListener;
