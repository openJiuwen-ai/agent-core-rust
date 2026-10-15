//! `plugin` — OpenJiuwen 插件运行时（SDK + Manager + Builtin traits，第 1 层）。
//!
//! 宿主侧动态库插件管理器 + 插件 ABI。`plugin_sdk` 是宿主（`plugin_mgr`）与 external
//! 插件之间共享的 **C ABI 契约**（C 头文件镜像见 `plugin_sdk/include/plugin_sdk.h`）。
//!
//! 2026-10-11（C03 门面收窄）：`plugin_mgr` / `plugin_sdk` 降 `pub(crate)`
//! （`builtin` 本就是私有 `mod`），对外只走下方根平铺清单；crate 内深路径
//! `crate::plugin::plugin_sdk::…` 不变。消费方是 workspace 里的四个 `plugins/` crate
//! （`plugins/context/other`、`plugins/context/jiuwen`、`plugins/tool_search/jiuwen`、
//! `plugins/memory/jiuwen`）
//! 与 `examples/plugin_demo.rs`——本仓仅有的 plugin ABI 外部消费者。
//!
//! 外部路径即 `openjiuwen_core::plugin::…`。

pub(crate) mod plugin_mgr;
pub(crate) mod plugin_sdk;

mod builtin;

// —— builtin trait 面 ——
pub use builtin::{BuiltinContextEngine, BuiltinPlugin, BuiltinToolSearch};

// —— plugin_mgr 面（原本就在根）——
// `LoadedPlugin` / `LoadedPluginLibrary` / `PluginError` / `PluginHostServices` /
// `PluginInstall` / `PluginsSection` / `ContextEngineRef` / `ToolSearchRef` 无外部**具名**
// 消费，但出现在 `PluginManager` / `OpenJiuwenConfig` 等的公开方法签名里，须随根可达
// （否则成为不可命名类型 / `private_interfaces`）。
pub use plugin_mgr::{
    ContextEngineRef, ContextResult, LoadedPlugin, LoadedPluginLibrary, MemoryPluginRef,
    OpenJiuwenConfig, PluginConfig, PluginError, PluginHostServices, PluginInstall, PluginManager,
    PluginsSection, ToolSearchRef,
};

// —— plugin_sdk（C ABI 契约）平铺到根：三个 plugins crate + plugin_demo.rs 消费 ——
pub use plugin_sdk::{
    ContextEngineVTable, ContextOutput, MemoryVTable, ModelPolicySnapshot, PluginHandle,
    PluginKind, PluginMeta, PluginStatus, ToolSearchVTable, PLUGIN_ABI_VERSION,
};
