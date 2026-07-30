//! Duplex-agent base: narrow controller/host interfaces, config, and shared
//! support utilities. Mirrors Java `com.openjiuwen.core.duplexagent.base`.
//!
//! The two narrow interfaces (`DuplexControllerApi`, `DuplexHostAgent`) are
//! deferred: they return/accept root-assembly types (`DuplexController`,
//! `AbilityManager`, `AgentCard`) and `McpAsyncTaskProgressPayload` that are
//! sunk in later phases. The five non-forward-dependent types are ported here.

pub mod duplex_controller_config;
pub mod duplex_controller_config_support;
pub mod duplex_controller_parallel_support;
pub mod remote_tool_stream_tracker;
pub mod ua_turn_seq_support;

pub use duplex_controller_config::DuplexControllerConfig;
pub use remote_tool_stream_tracker::RemoteToolStreamTracker;
