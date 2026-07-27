//! spawn - subprocess isolation for agent execution.
//!
//! Rust port of Java `com.openjiuwen.core.runner.spawn`. The parent side
//! (`SpawnProcesses` / `SpawnedProcessHandle` / `MessageProtocol` / configs)
//! spawns a child process, sends it an `INPUT` message describing the agent +
//! inputs, and exchanges JSON-line protocol messages (`Message`) over the
//! child's stdin/stdout.
//!
//! ## Routing (B1)
//!
//! `SpawnProcesses::spawn_process` routes by `agent_kind`:
//! - `CLASS_AGENT` (java FQN) / `TEAM_AGENT` -> launch a **java** child
//!   (`java -cp <classpath> com.openjiuwen.core.runner.spawn.ChildProcess`).
//!   The java entry stays in java: it resolves the agent class via
//!   `Class.forName(FQN)` and runs it on a JVM - rust cannot resolve a java
//!   FQN, so this path is JVM-coupled (like the sysop/workflow thin shells).
//! - `RUST_AGENT` -> launch the **rust** binary `openjiuwen-spawn`, which
//!   constructs the agent via the [`crate::runner::spawn::builder`]
//!   registry (no `Class.forName`). This is the B1 net-new path: it has no
//!   current consumer (no caller sends `agent_kind = rust_agent`) and exists
//!   to give rust-native agents a subprocess-isolation route.
//!
//! The JSON-line wire protocol is identical for both routes, so a
//! `SpawnedProcessHandle` drives either child uniformly.

pub mod builder;
pub mod config;
mod handle;
pub mod message;
pub mod processes;
pub mod protocol;

pub use builder::{SpawnAgentBuilder, SpawnAgentFactory};
pub use config::{ClassAgentSpawnConfig, SpawnAgentConfig, SpawnAgentConfigs, SpawnConfig};
pub use handle::SpawnedProcessHandle;
pub use message::{Message, MessageType, SpawnAgentKind};
pub use processes::SpawnProcesses;
pub use protocol::MessageProtocol;
