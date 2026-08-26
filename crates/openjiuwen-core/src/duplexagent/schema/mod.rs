//! Duplex-agent schema: pure-data records, enums, key constants, and the
//! process-wide registries / context holders the delegation & react layers
//! build on. Mirrors `com.openjiuwen.core.duplexagent.schema`.

pub mod async_delegation_bridge;
pub mod background_completion;
pub mod background_delegation_completion_payload;
pub mod deferred_a2a_handoff_settle;
pub mod gated;
pub mod gated_tool_barge_cancel;
pub mod keys;
pub mod message_stamper;
pub mod pending_remote_view;
pub mod progress_query_formatter_source;
pub mod react_round_context;
pub mod remote_delegation_progress;
pub mod synthetic_ta_content;

pub use gated::GatedToolCallKeys;
pub use synthetic_ta_content::{
    InFlightPlaceholderContent, InFlightPlaceholderFormatter, InFlightSyntheticTaFormatter,
    SyntheticTaContent,
};
