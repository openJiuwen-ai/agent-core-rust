//! Duplex-agent stream: fine-grained agent lifecycle events emitted during
//! streaming execution. Mirrors Java `com.openjiuwen.core.duplexagent.stream`.

pub mod agent_stream_event;
pub mod agent_stream_event_emitter;
pub mod agent_stream_event_session_support;
pub mod agent_stream_event_type;
pub mod remote_tool_column_bridge;

pub use agent_stream_event::AgentStreamEvent;
pub use agent_stream_event_emitter::AgentStreamEventEmitter;
pub use agent_stream_event_type::AgentStreamEventType;
