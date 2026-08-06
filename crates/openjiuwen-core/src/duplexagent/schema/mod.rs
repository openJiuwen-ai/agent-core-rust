//! Duplex-agent schema: pure-data records, enums, key constants, and the
//! process-wide registries / context holders the delegation & react layers
//! build on. Mirrors `com.openjiuwen.core.duplexagent.schema`.

pub mod keys;
pub mod synthetic_ta_content;
pub mod pending_remote_view;
pub mod async_delegation_bridge;
pub mod gated;
pub mod deferred_a2a_handoff_settle;
pub mod background_delegation_completion_payload;
pub mod background_completion;
pub mod remote_delegation_progress;
pub mod message_stamper;
pub mod react_round_context;

pub use synthetic_ta_content::{
    InFlightPlaceholderContent, InFlightPlaceholderFormatter, InFlightSyntheticTaFormatter,
    SyntheticTaContent,
};
pub use gated::GatedToolCallKeys;
