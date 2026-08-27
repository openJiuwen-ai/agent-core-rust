//! `plugin` — OpenJiuwen 插件运行时（SDK + Manager + Builtin traits）。

pub mod plugin_mgr;
pub mod plugin_sdk;

mod builtin;

pub use builtin::{BuiltinContextEngine, BuiltinPlugin, BuiltinToolSearch};
pub use plugin_mgr::{
    ContextEngineRef, ContextResult, LoadedPlugin, LoadedPluginLibrary, OpenJiuwenConfig,
    PluginConfig, PluginError, PluginHostServices, PluginInstall, PluginManager, PluginsSection,
    ToolSearchRef,
};
