//! Distributed runner — mirrors `com.openjiuwen.core.runner.drunner`.
//!
//! The distributed runner exposes local agents over a message-queue bus so
//! that remote processes can invoke them, and consumes remote agents over the
//! same bus from the local side. It is built from four sub-modules that map
//! 1:1 to the java package layout:
//!
//! - [`dmessage_queue`] — the distributed MQ abstraction (`DmqMessage` /
//!   `MessageSerializer` / `MessageQueueFactory` / `FakeMessageQueue` /
//!   `dsubscription`).
//! - [`remoteclient`] — the full remote-client package mirroring Java
//!   `drunner.remoteclient`: shared `RemoteClient` /
//!   `RemoteClientFactory` abstractions, `A2aCapableRemoteAgent` /
//!   `StreamingRemoteAgent`, and the MQ-side `MqRemoteClient` +
//!   `MqRemoteClientProvider`.
//! - [`server_adapter`] — exposes local agents over the MQ bus
//!   (`AgentAdapter` / `MessageTask` / `MqMessageUtils` / `MqServerAdapter`).
//! - `distributed_runner` — the static holder `DistributedRunner` that wires
//!   the above together (Step 2's terminal sub-module).
//!
//! Wire format + dispatch rationale lives on
//! [`dmessage_queue::message`] and [`dmessage_queue::serializer`].

pub mod distributed_runner;
pub mod dmessage_queue;
pub mod remoteclient;
pub mod server_adapter;
