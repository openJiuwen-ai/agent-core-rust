//! Duplex-agent base: narrow controller/host interfaces, config, and shared
//! support utilities. Mirrors Java `com.openjiuwen.core.duplexagent.base`.
//!
//! The two narrow interfaces (`DuplexControllerApi`, `DuplexHostAgent`) are
//! ported here; they reference root-assembly types only through trait surface
//! (`&dyn DuplexControllerApi`, `&AbilityManager`, `&AgentCard`,
//! `&dyn InFlightPlaceholderFormatter`) so the module compiles without the
//! concrete `DuplexController`/`DuplexReActAgent` (sunk in later phases).

pub mod duplex_controller_api;
pub mod duplex_controller_config;
pub mod duplex_controller_config_support;
pub mod duplex_controller_parallel_support;
pub mod duplex_host_agent;
pub mod remote_tool_stream_tracker;
pub mod ua_turn_seq_support;

pub use duplex_controller_api::DuplexControllerApi;
pub use duplex_controller_config::{DuplexControllerConfig, RailRole, WorkerBgHistoryMode};
pub use duplex_host_agent::DuplexHostAgent;
pub use remote_tool_stream_tracker::RemoteToolStreamTracker;
