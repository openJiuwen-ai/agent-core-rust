//! Duplex-agent base: narrow controller/host interfaces, config, and shared
//! support utilities. Mirrors Java `com.openjiuwen.core.duplexagent.base`.
//!
//! The two narrow interfaces (`DuplexControllerApi`, `DuplexHostAgent`) are
//! ported here; they keep the concrete root-assembly types behind trait
//! surface (`&dyn DuplexControllerApi`, `&AbilityManager`, `&AgentCard`,
//! `&dyn InFlightPlaceholderFormatter`) so orchestration/capability packages
//! can depend on this module without wiring the full assembly
//! (`DuplexController` / `DuplexReActAgent`) into their call graph.

// —— 2026-10-11（C16 门面收窄）：**组内平铺** ——
//
// 子文件一律 `pub(crate)`，对外只走下方 `pub use` 清单（清单文档 §5 ⑩ 的目标项，
// 实测 jni ∪ jiuwen-va 消费面）。crate 内深路径不变；非目标项的原 `pub use` 就地改
// `pub(crate) use`（crate 内旧路径照旧可用）。
pub(crate) mod duplex_controller_api;
pub(crate) mod duplex_controller_config;
pub(crate) mod duplex_controller_config_support;
pub(crate) mod duplex_controller_parallel_support;
pub(crate) mod duplex_host_agent;
pub(crate) mod remote_tool_stream_tracker;
pub(crate) mod ua_turn_seq_support;

// —— 组内平铺 ——
pub use duplex_controller_api::DuplexControllerApi;
pub use duplex_controller_config::{DuplexControllerConfig, RailRole, WorkerBgHistoryMode};
pub use duplex_host_agent::DuplexHostAgent;

// crate 内沿用（非对外项）
pub(crate) use remote_tool_stream_tracker::RemoteToolStreamTracker;
