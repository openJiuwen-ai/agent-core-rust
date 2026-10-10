//! 远程 agent 访问栈 — 客户端面对外（`remoteclient`），总线传输私有（`dmq`）。
//!
//! 原 `runner/drunner` 客户端侧（定名史：drunner → remote → remote_agent_access，
//! 见方案 §13）：把远端 agent 包装成本地可编程对象（A2A 协议路径 + MQ 总线路径）。
//! 依赖单向：向下消费 `extension/a2a`（协议层）与 `common`；被 `duplexagent`
//! （远程委托工具）、`runner/server_adapter`（把本地 agent 挂上总线）与
//! FFI（jni）消费，**不回头**。Java origin：`com.openjiuwen.core.runner.drunner.*`
//!（文件头注释保留各类的 Java 出身说明）。

// —— 2026-10-14（P7b）：本模块**按面拆门控**（§8-12 定案）。
//    `remoteclient` 是一包两面的 Java 镜像（`com.openjiuwen.core.runner.drunner.remoteclient`）：
//      · **A2A 半边**（`mod.rs` 的 `A2aRemoteClient` 一族 + `a2a_capable_remote_agent` /
//        `streaming_remote_agent` / `remote_agent_registry` 三文件）——SDK 落点，
//        随 **`duplex_agent`**（`LfA2aClient` 的三个消费方之一；另两个是 `a2a_server`
//        与 `runner` 无关的 FFI）；
//      · **MQ 半边**（`mq_remote_client.rs`）——零 `crate::a2a`、只用 `dmq`，随 **`runner`**；
//      · 两者之间的**共享抽象**（`ProtocolEnum` / `RemoteClientConfig` / `RemoteClient` /
//        `RemoteClientProvider` / `RemoteClientFactory` / `RemoteStreamFrame` /
//        `RemoteInvokeResult` / `RemoteAgent` 一族）两半都依赖 ⇒ 模块级 `any(...)`。
//    L0（有 `runner`、无 `duplex_agent`）⇒ MQ 半边在、A2A 半边出图；L1（有 `a2a_client`
//    但无 `duplex_agent`）⇒ 同上（**修订四的 `a2a_client` 面在 L1 无源码消费方**，见
//    `Cargo.toml` 的 `a2a_client` 段）；`duplex_agent` 关而 `runner` 开是常规态，
//    故 `any(...)` 而非单门控。 ——
#[cfg(any(feature = "runner", feature = "duplex_agent"))]
pub mod remoteclient;

// 总线传输（原 dmessage_queue + distributed_runner → bus）：两端共享的 MQ 总线，
// 栈外零消费者，仅 runner/server_adapter（服务端桥）经 pub(crate) 取类型。
// **随 `runner` 刀（P7b，§8-12「MQ 半边与 `dmq` 同侧」）**：它的生产消费方只有
// `runner/server_adapter/*`（3 文件）+ 本模块内随 `runner` 的 `mq_remote_client`；
// 零 `crate::a2a`、零 crate 外依赖 ⇒ 关刀即整块出图（L0 有 `runner`，故四档无损）。
#[cfg(feature = "runner")]
pub(crate) mod dmq;

// 平铺门面：duplexagent / jni 消费的 13 项（jni 9 项 + core 内消费的 4 个抽象）
// —— P7b 起按面拆成两条 `pub use`：共享抽象随 `any(runner, duplex_agent)`、
// A2A 半边随 `duplex_agent`（对外路径不变，仅可见性随刀）。
#[cfg(any(feature = "runner", feature = "duplex_agent"))]
pub use remoteclient::{
    RemoteClient, RemoteClientConfig, RemoteClientFactory, RemoteClientProvider, RemoteStreamFrame,
};
#[cfg(feature = "duplex_agent")]
pub use remoteclient::{
    get_remote_agent, register_remote_agent, set_final_output_flush_hook, unregister_remote_agent,
    A2aCapableRemoteAgent,
    A2aRemoteClient,
    A2aTransportProvider, ResolvedTransport, StreamingRemoteAgent,
};

// 方案一线 A/C 增量：远端 A2A attach/detach 入口（线 A，供 capi 薄封装调用）与
// Card 适配、ability 生命周期 hook（线 C；expose/remove 入口在 duplexagent 侧
// —— 单向依赖规则禁止本模块回指 duplexagent）。A2A 半边，随 `duplex_agent`。
#[cfg(feature = "duplex_agent")]
pub use remoteclient::{
    attach_remote_a2a_agent, attached_agent_id_by_device, attached_remote_agent_ids,
    attached_remote_card, detach_remote_a2a_agent, remote_card_to_agent_card, remote_tool_name,
    set_remote_ability_lifecycle_hook, RemoteA2aAttachConfig, RemoteAbilityLifecycle,
};
