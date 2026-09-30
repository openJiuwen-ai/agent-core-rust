//! 远程 agent 访问栈 — 客户端面对外（`remoteclient`），总线传输私有（`dmq`）。
//!
//! 原 `runner/drunner` 客户端侧（定名史：drunner → remote → remote_agent_access，
//! 见方案 §13）：把远端 agent 包装成本地可编程对象（A2A 协议路径 + MQ 总线路径）。
//! 依赖单向：向下消费 `extension/a2a`（协议层）与 `common`；被 `duplexagent`
//! （远程委托工具）、`runner/server_adapter`（把本地 agent 挂上总线）与
//! FFI（jni）消费，**不回头**。Java origin：`com.openjiuwen.core.runner.drunner.*`
//!（文件头注释保留各类的 Java 出身说明）。

pub mod remoteclient;

// 总线传输（原 dmessage_queue + distributed_runner → bus）：两端共享的 MQ 总线，
// 栈外零消费者，仅 runner/server_adapter（服务端桥）经 pub(crate) 取类型。
pub(crate) mod dmq;

// 平铺门面：duplexagent / jni 消费的 13 项（jni 9 项 + core 内消费的 4 个抽象）。
pub use remoteclient::{
    get_remote_agent, register_remote_agent, set_final_output_flush_hook, unregister_remote_agent,
    A2aCapableRemoteAgent,
    A2aRemoteClient,
    A2aTransportProvider, RemoteClient, RemoteClientConfig, RemoteClientFactory,
    RemoteClientProvider, RemoteStreamFrame, ResolvedTransport, StreamingRemoteAgent,
};
