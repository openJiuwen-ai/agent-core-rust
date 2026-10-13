//! A2A (Agent2Agent) protocol client + server — Rust implementation.
//!
//! Mirrors Python `openjiuwen.extensions.a2a` and the Java
//! `com.openjiuwen.extensions.a2a` package, but sinks the protocol layer into
//! Rust on top of the official a2aproject LF SDK:
//! - `a2a-client-lf` (`a2a_client_lf`, **随 `a2a_client` 刀 optional，P7b**) — wire
//!   client: JSON-RPC over HTTP, SSE streaming. 关刀态下本模块只剩协议面
//!   （`client` 的 trait / 配置 / 事件 / spec_mapper / merge / discovery）+ `common`。
//! - `a2a-server-lf` (`a2a_server_lf`, **随 `a2a_server` 刀 optional，P7a**) — wire
//!   server: axum JSON-RPC + REST + agent-card routes.
//!
//! （上面两处写 plain code span 而非 intra-doc link：该刀关掉时裸链接会在
//! `cargo doc`（默认档不含对应刀）下报 unresolved link。）
//!
//! Wire compatibility: the LF SDK uses A2A v1 spec method names
//! (`message/send`, `message/stream`, `tasks/get`, `tasks/cancel`). The
//! nav/pc A2A servers (Python `openjiuwen.A2AServer`) set
//! `enable_v0_3_compat=True`, so they accept BOTH the v1 spec names AND the
//! legacy Google names (`SendMessage` / `SendStreamingMessage`) the Python +
//! Java SDKs currently send. So a Rust LF client interops with nav/pc as-is.
//!
//! ## Modules
//! - [`client`]: `LfA2aClient`（**随 `a2a_client` 刀 optional，P7b**）wraps
//!   `a2a_client_lf::A2AClient` — sends a streaming message and surfaces events as
//!   [`A2aEvent`]（裸链接同前：关刀态下 `LfA2aClient` 不存在）。
//! - [`transformer`]: dict ↔ A2A message conversion, aligned with Python
//!   `A2ATransformer` (`to_a2a_request`, `collect_final_text` with the
//!   `*_chunk` artifact-id filtering convention nav/pc rely on).
//! - `server`（**整块随 `a2a_server` 刀，P7a**）：axum-backed A2A server (for
//!   future agents that expose themselves as A2A endpoints, like jiuwen_nav/pc).
//! - `stream_mapper`（`pub(crate)` 别名，随 `a2a_server` 刀）：pure
//!   controller/react chunk → `server::StreamResponse` mapping used by host A2A
//!   executors (JNI `RustA2aExecutor`).
//!
//! ## Host bindings (same pattern as `tools::mcp`)
//! - PyO3: `openjiuwen-py/src/a2a.rs` (`PyA2aClient` pyclass).
//! - JNI: `openjiuwen-jni/src/jni_a2a.rs` (`JniA2aClient` Java wrapper + handle registry).
//!
//! JSON is the boundary format at both edges (config JSON in, event/result
//! JSON out), matching the MCP bridge.

// —— 2026-10-11（C11 门面收窄）：`a2a::common` 下沉 `pub(crate)`（Q6a：不作对外
//    命名空间）。其被外部间接消费的项已在 C09/C10 逐项落到 `a2a::client` /
//    `a2a::server`；归类不明的一族（`a2a_transformer`，双面共用）留在根。 ——
pub(crate) mod common;
pub mod client;
// —— 2026-10-14（P7a）：`server` **整块**随 `a2a_server` 刀出图——`axum` /
//    `a2a-server-lf` / `a2a-pb` 三个依赖在 crate 内的使用点全在本目录内，故同刀
//    optional 化；L0/L1 皆无（`l0`/`l1` 不含本刀，见 `Cargo.toml` 段末）。core 内
//    对 `crate::a2a::server::…` 的命名**全部在本目录内**；外部消费方（py / napi /
//    jni / examples）一律钉 `full`。下方根别名一簇同刀门控。 ——
#[cfg(feature = "a2a_server")]
pub mod server;

// —— 以下为 `common` 面上在根的别名：**零外部消费者** ⇒ 一律转 `pub(crate) use`
//    （crate 内旧路径不变：`crate::a2a::map_utils` / `crate::a2a::url_utils` 等）。 ——
pub(crate) use common::a2a_agent_card_adapter;
pub(crate) use common::a2a_agent_card_adapter as agent_card_adapter;
pub(crate) use common::a2a_artifact_status;
pub(crate) use common::a2a_artifact_status as artifact_status;
pub(crate) use common::a2a_constants;
pub(crate) use common::a2a_constants as constants;
pub(crate) use common::a2a_map_utils;
pub(crate) use common::a2a_map_utils as map_utils;
// —— 2026-10-11（C10 门面收窄）：`sdk_agent_card_factory` 归类为 **server**
//    （core 内 `server::a2a_agent_card_builder` 亦用它起卡）⇒ 对外改走
//    `a2a::server::build_json_rpc_card_from_json`（项级），根上转 `pub(crate) use`。 ——
pub(crate) use common::a2a_sdk_agent_card_factory;
pub(crate) use common::a2a_sdk_agent_card_factory as sdk_agent_card_factory;
// 随 `a2a_server` 刀（P7a）：`server` 面别名（该模块整块门控）。
#[cfg(feature = "a2a_server")]
pub(crate) use server::server_message_convert_util;
pub(crate) use common::a2a_task_state;
pub(crate) use common::a2a_transformer;
/// Compatibility facade: gold `A2ATransformer` + historical `transformer::merge_*` re-exports.
///
/// 双面共用（napi 客户端侧 + jni 服务端侧），归类不明 ⇒ 留在根（Q6a 第 3 条）。
/// Merge helpers live in `a2a::client`（2026-10-11 C09 起对外只走 `a2a::client::…`；
/// 下方 `pub(crate) use` 是给 crate 内旧路径留的薄壳，避免制造
/// `a2a_transformer` ↔ `merge` 模块环）。
pub mod transformer {
    pub use crate::a2a::common::a2a_transformer::*;
    pub(crate) use crate::a2a::client::merge::a2a_event_result_merger::{
        client_event_to_map, merge_events, merge_raw_events,
    };
}
pub(crate) use common::a2a_transformer_host_event;
pub(crate) use common::a2a_transformer_host_event as host_event;
pub(crate) use common::a2a_url_utils;
pub(crate) use common::a2a_url_utils as url_utils;
// —— 2026-10-11（C09 门面收窄）：client 面在根上的别名转 `pub(crate) use`——
//    对外改走 `a2a::client::{spec_mapper, client_stream, event_merger, http,
//    agent_card_resolver, discovery, …}`；crate 内旧路径（规则二给
//    `remote_agent_access` 的那份清单）不变。 ——
pub(crate) use client::a2a_client_spec_mapper;
pub(crate) use client::a2a_client_spec_mapper as spec_mapper;
pub(crate) use client::a2a_client_task_support;
pub(crate) use client::a2a_client_task_support as client_stream;
// —— 2026-10-14（P7b）：`a2a_remote_client` 与 `http` 两个子树随 `a2a_client` 刀
//    （SDK 落点，见 `client/mod.rs` 的模块说明）。 ——
#[cfg(feature = "a2a_client")]
pub(crate) use client::a2a_remote_client;
pub(crate) use client::discovery as discovery;
pub(crate) use client::discovery::card::agent_card_resolver;
#[cfg(feature = "a2a_client")]
pub(crate) use client::http as http;
pub(crate) use client::merge::a2a_event_result_merger;
pub(crate) use client::merge::a2a_event_result_merger as event_merger;
// —— 2026-10-11（C10 门面收窄）：server 面在根上的别名转 `pub(crate) use` ——
//    对外改走 `a2a::server::{RustA2aExecutor, RedisA2aTaskStore,
//    json_rpc_transport_wrapper::…, build_json_rpc_card_from_json, …}`（见
//    `a2a/server/mod.rs` 的对外清单）；crate 内旧路径（`crate::a2a::stream_mapper`
//    等）不变。 ——
// —— 2026-10-14（P7a）：`server` 模块整块随 `a2a_server` 刀（见上方 `pub mod server;`），
//    故本簇 alias 一律同刀门控——原先只给「duplex 宿主执行器一簇」加的 9 处 cfg 现
//    扩到全簇（§4.6）。`redis_a2a_task_store` 一项**原按 `store-redis` 门控，改随
//    `a2a_server`**：闭包 `a2a_server = [..., "store-redis"]` 已含后端刀，模块既在则
//    该后端必在，单按 `store-redis` 门控反会在「只开 store-redis」时指向不存在的模块。
//    模块内的原有 cfg（`a2a/server/mod.rs` 6 处 + `tasks/` 2 处）在模块整体门控后恒
//    真，**保留**作各该项「归属何刀」的标记，不再起屏蔽作用。 ——
#[cfg(feature = "a2a_server")]
pub(crate) use server::a2a_agent_card_builder;
#[cfg(feature = "a2a_server")]
pub(crate) use server::a2a_agent_card_builder as agent_card_builder;
#[cfg(feature = "a2a_server")]
pub(crate) use server::a2a_agent_handler;
#[cfg(feature = "a2a_server")]
pub(crate) use server::a2a_request_context;
#[cfg(feature = "a2a_server")]
pub(crate) use server::tasks::a2a_task_store;
#[cfg(feature = "a2a_server")]
pub(crate) use server::tasks::a2a_task_store as task_store;
#[cfg(feature = "a2a_server")]
pub(crate) use server::tasks::redis_a2a_task_store;
#[cfg(feature = "a2a_server")]
pub(crate) use server::registry::agent_registry_service;
#[cfg(feature = "a2a_server")]
pub(crate) use server::transport::json_rpc_transport_wrapper;
#[cfg(feature = "a2a_server")]
pub(crate) use server::openjiuwen_a2a_agent_executor;
#[cfg(feature = "a2a_server")]
pub(crate) use server::openjiuwen_a2a_agent_executor as executor;
#[cfg(feature = "a2a_server")]
pub(crate) use server::runner_a2a_agent_handler;
#[cfg(feature = "a2a_server")]
pub(crate) use server::runner_a2a_agent_handler as duplex_agent_handler;
#[cfg(feature = "a2a_server")]
pub(crate) use server::stream::openjiuwen_a2a_agent_executor_mapper;
#[cfg(feature = "a2a_server")]
pub(crate) use server::stream::openjiuwen_a2a_agent_executor_mapper as stream_mapper;
#[cfg(feature = "a2a_server")]
pub(crate) use server::stream::openjiuwen_a2a_agent_executor_settle;
#[cfg(feature = "a2a_server")]
pub(crate) use server::stream::openjiuwen_a2a_agent_executor_settle as stream_settle;

// —— 2026-10-11（C09 门面收窄）：client 面的五个根定义
//    （`A2aEvent` / `A2aClient` / `A2aClientConfig` / `A2aEventStream` / `build_client`）
//    已迁至 `a2a/client/mod.rs`，对外走 `a2a::client::…`；此处只留 crate 内旧路径的
//    薄壳（`crate::a2a::A2aClient` 等不变）。 ——
// —— 2026-10-14（P7b）：`build_client`（SDK 落点，返回 `LfA2aClient`）**不再在根留
//    薄壳**——crate 内零 `crate::a2a::build_client` 命名（`--features full` 实测），
//    只有对外路径 `a2a::client::build_client`（随 `a2a_client` 刀门控）。四个**类型**
//    （trait + 配置 + 事件 + 流）零 SDK 依赖、恒在。 ——
pub(crate) use client::{A2aClient, A2aClientConfig, A2aEvent, A2aEventStream};

// —— 2026-10-11（C11 门面收窄）：`common::a2a_constants` 的四个常量在根上转
//    `pub(crate) use`。其中 `DEFAULT_TIMEOUT` / `NO_TIMEOUT` **有外部消费者**
//    （`openjiuwen-py/src/a2a.rs`），归类 client ⇒ C09 已在 `a2a/client/mod.rs`
//    项级转出，对外路径为 `a2a::client::{DEFAULT_TIMEOUT, NO_TIMEOUT}`；
//    `DEFAULT_INPUT_MODES` / `DEFAULT_OUTPUT_MODES` 零外部消费者（仅 crate 内
//    `server/lf_axum_server.rs` 用）⇒ 不给对外名。 ——
/// Default call timeout in seconds (mirrors Python `A2ASSECallTool` 180s default).
pub(crate) use constants::DEFAULT_TIMEOUT;
/// No-timeout sentinel (mirrors Python `NO_TIMEOUT` / MCP `NO_TIMEOUT`).
pub(crate) use constants::NO_TIMEOUT;
/// Default agent-card input modes.
pub(crate) use constants::DEFAULT_INPUT_MODES;
/// Default agent-card output modes.
pub(crate) use constants::DEFAULT_OUTPUT_MODES;
