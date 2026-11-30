//! 内置 rail 实现（与契约层分家，2026-11-01 C04c）。
//!
//! 两份实现各自随所依赖的 memory 刀出图：`MemoryRail` 需要 `memory-external`
//! 的 provider 面，`ReActAgentMemoryRail` 需要 `memory-longterm` 的长期记忆面。

#[cfg(feature = "memory-external")]
mod memory_rail;
#[cfg(feature = "memory-longterm")]
mod react_agent_memory_rail;

#[cfg(feature = "memory-external")]
pub use memory_rail::MemoryRail;
#[cfg(feature = "memory-longterm")]
pub use react_agent_memory_rail::ReActAgentMemoryRail;
