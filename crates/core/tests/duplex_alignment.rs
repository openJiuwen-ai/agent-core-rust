//! 从外部 crate 验证双工会话端口和协议。
#![cfg(feature = "duplex_core")]

#[path = "duplex_alignment/duplex/mod.rs"]
mod duplex;
#[path = "duplex_alignment/foundation/mod.rs"]
mod foundation;
#[path = "duplex_alignment/protocol/mod.rs"]
mod protocol;

#[cfg(feature = "models-openai")]
#[path = "duplex_alignment/controller_bridge.rs"]
mod controller_bridge;
