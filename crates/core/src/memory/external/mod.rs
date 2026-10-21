//! **Pluggable external memory backends** — the port of
//! `openjiuwen/core/memory/external/`.
//!
//! The package defines the [`MemoryProvider`] interface and the backends that
//! implement it. This batch ports two of the six (D8, §1.4.4): the
//! self-provider [`OpenJiuwenMemoryProvider`], which drives this crate's own
//! engine, and [`Mem0MemoryProvider`], which drives the mem0 service over REST.
//! `agentarts` / `lakebase` / `openviking` stay out of scope.
//! `PluginMemoryProvider` (feature `plugin`) loads the dynamic `jiuwen_memory`
//! plugin through `crate::plugin`.
//! [`InMemoryMemoryProvider`] and [`HttpMemoryProvider`] are
//! the in-process and generic HTTP backends used by the same agent rail.
//!
//! # Layout
//!
//! | port | upstream | lines |
//! |---|---|---|
//! | [`provider`] | `provider.py` | 53 |
//! | [`openjiuwen_memory_provider`] | `openjiuwen_memory_provider.py` | 370 |
//! | [`mem0_provider`] | `mem0_provider.py` | 303 |
//! | [`mem0_client`] | *(none — the D8 seam for the `mem0ai` SDK)* | — |
//!
//! `external/__init__.py` re-exports all six providers and a `try`/`except`
//! fallback for the optional `jiuwen_memory` dependency; the port keeps only
//! the re-exports it actually has (below).
//!
//! Nothing here is re-exported by [`crate::memory`]. See the module header of
//! each file for its divergences.

// —— 2026-10-11（C12 门面收窄）：组内子模块降 `pub(crate)`，沿用下方既有的平铺清单。 ——
// 生命周期扩展：宿主能力对象与钩子值类型（方案 §3 C1/C3）。
// 两者只命名 `crate::common` 与 `serde`，不新增模块边（`arch_memory_layers.rs` 白名单不变）。
pub(crate) mod capabilities;
pub(crate) mod lifecycle_types;
pub(crate) mod http_provider;
pub(crate) mod in_memory_provider;
// 随 `plugin` 刀门控（§3.1）：本文件是 `crate::plugin` 的**唯一** crate 内消费方。
// 关掉 plugin（L0/L1）时它整块出图；`plugin` on 而 `memory-external` 关（L2 之外
// 也没有这种组合）时由 §3.2 的 memory 组门控负责，两者是 `and` 关系。
#[cfg(feature = "plugin")]
pub(crate) mod plugin_provider;
pub(crate) mod mem0_client;
pub(crate) mod mem0_provider;
// 双门控（§3.2/§4.5，修订七）：本文件把 long_term 引擎包成 provider，是本组
// **唯一**触碰 `memory-longterm` 的 external 文件 ⇒ 单列 `memory-external-openjiuwen`
// 刀。不真做这道门控的话，L1 的 `memory-external` 会独立地把 long_term 拖进来。
#[cfg(feature = "memory-external-openjiuwen")]
pub(crate) mod openjiuwen_memory_provider;
pub(crate) mod provider;

pub use capabilities::{HostCapabilities, HostDatabase, MemoryModelPolicy};
pub use lifecycle_types::{
    DestroyReport, Injection, InlineImage, InteractionInput, InteractionSource, TurnInput,
};
pub use http_provider::HttpMemoryProvider;
pub use in_memory_provider::InMemoryMemoryProvider;
#[cfg(feature = "plugin")]
pub use plugin_provider::PluginMemoryProvider;
pub use mem0_client::{HttpMem0Client, Mem0Client};
pub use mem0_provider::Mem0MemoryProvider;
#[cfg(feature = "memory-external-openjiuwen")]
pub use openjiuwen_memory_provider::OpenJiuwenMemoryProvider;
pub use provider::{MemoryProvider, ProviderCallContext, SystemPromptBlock};
