//! 远程 agent 访问栈 — 客户端面对外（`remoteclient`），总线传输私有（`dmq`）。
//!
//! 原 `runner/drunner` 客户端侧（定名史：drunner → remote → remote_agent_access，
//! 见方案 §13）：把远端 agent 包装成本地可编程对象（A2A 协议路径 + MQ 总线路径）。
//! 依赖 a2a 协议与 common，供 runner/server_adapter 和语言绑定使用。
//!（文件头注释保留各类的 Java 出身说明）。

// —— 2026-10-14（P7b）：本模块**按面拆门控**（§8-12 定案）。
//    `remoteclient` 是一包两面的 Java 镜像（`com.openjiuwen.core.runner.drunner.remoteclient`）：
//      · **A2A 半边**（`mod.rs` 的 `A2aRemoteClient` 一族 + `a2a_capable_remote_agent` /
//        `streaming_remote_agent` / `remote_agent_registry` 三文件）——SDK 落点，
//        随 a2a_remote 启用。
//      · **MQ 半边**（`mq_remote_client.rs`）——零 `crate::a2a`、只用 `dmq`，随 **`runner`**；
//      · 两者之间的**共享抽象**（`ProtocolEnum` / `RemoteClientConfig` / `RemoteClient` /
//        `RemoteClientProvider` / `RemoteClientFactory` / `RemoteStreamFrame` /
//        `RemoteInvokeResult` / `RemoteAgent` 一族）两半都依赖 ⇒ 模块级 `any(...)`。
//    L0（有 `runner`、无 `a2a_remote`）⇒ MQ 半边在、A2A 半边出图；`a2a_remote` 关而
//    `runner` 开是常规态，故 `any(...)` 而非单门控。 ——
#[cfg(any(feature = "runner", feature = "a2a_remote"))]
pub mod remoteclient;

// 总线传输（原 dmessage_queue + distributed_runner → bus）：两端共享的 MQ 总线，
// 栈外零消费者，仅 runner/server_adapter（服务端桥）经 pub(crate) 取类型。
// **随 `runner` 刀（P7b，§8-12「MQ 半边与 `dmq` 同侧」）**：它的生产消费方只有
// `runner/server_adapter/*`（3 文件）+ 本模块内随 `runner` 的 `mq_remote_client`；
// 零 `crate::a2a`、零 crate 外依赖 ⇒ 关刀即整块出图（L0 有 `runner`，故四档无损）。
#[cfg(feature = "runner")]
pub(crate) mod dmq;

// 按协议区分共享客户端抽象和 A2A 类型。
// —— P7b 起按面拆成两条 `pub use`：共享抽象随 `any(runner, a2a_remote)`、
// A2A 半边随 `a2a_remote`（对外路径不变，仅可见性随刀）。
#[cfg(feature = "a2a_remote")]
pub use remoteclient::{
    get_remote_agent, register_remote_agent, unregister_remote_agent, A2aCapableRemoteAgent,
    A2aRemoteClient, A2aTransportProvider, ResolvedTransport, StreamingRemoteAgent,
};
#[cfg(any(feature = "runner", feature = "a2a_remote"))]
pub use remoteclient::{
    RemoteClient, RemoteClientConfig, RemoteClientFactory, RemoteClientProvider, RemoteStreamFrame,
};

// A2A 设备发现、能力生命周期与卡片适配。宿主可监听远端的更新和移除。
#[cfg(feature = "a2a_remote")]
pub use remoteclient::{
    attach_remote_a2a_agent, attached_agent_id_by_device, attached_remote_agent_ids,
    attached_remote_card, detach_remote_a2a_agent, remote_card_to_agent_card, remote_tool_name,
    set_remote_ability_lifecycle_hook, RemoteA2aAttachConfig, RemoteAbilityLifecycle,
};
