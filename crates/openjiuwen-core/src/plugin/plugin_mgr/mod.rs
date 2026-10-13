//! 插件加载与管理 — 宿主侧核心模块。
//!
//! # 插件生命周期（五个阶段）
//!
//! ```text
//! 阶段 1：读配置（不加载 dylib）
//!   PluginManager::from_config_files([plugin.json, ...])
//!   → 解析并合并 installs，将 installPath 解析为绝对路径
//!
//! 阶段 2：注册 builtin（可选）
//!   register_builtin_context_engine(Arc::new(...))
//!
//! 阶段 3：激活 slot
//!   PluginManager::load_slots(&{ "context_engine" => "jiuwen", ... })
//!   → external: dlopen + plugin_entry 探测
//!   → builtin: 校验注册表
//!
//! 阶段 4：创建实例 + 调用
//!   create_plugin_instance / create_builtin_instance
//!   → compact / assemble / tool_search
//!
//! 阶段 5：销毁
//!   LoadedPlugin Drop → dispose? → destroy → dlclose
//! ```
//!
//! # Java 开发者对照表
//!
//! | Rust（本模块） | Java（openjiuwen_java_plugin） |
//! |---|---|
//! | `PluginManager::from_config_files` | `PluginManager.fromConfigFiles` |
//! | `PluginManager::load_slots` | `PluginManager.loadSlots` |
//! | `create_plugin_instance` | `factory.create(context)` per session |
//! | `LoadedPlugin` Drop | `plugin.close()` + `classLoader.close()` |
//! | `PluginError` | `PluginException` |
//! | `Arc<Library>` 持有 dylib | 持有 `URLClassLoader` 防止 jar 被卸载 |
//!
//! # 模块划分
//!
//! - [`config`]：JSON 配置与 `ContextResult`
//! - [`error`]：`PluginError`
//! - [`external`]：dlopen、ABI 探测、C 调用桥接
//! - [`instance`]：`LoadedPlugin` 与能力引用
//! - [`manager`]：`PluginManager` 生命周期编排

mod config;
mod error;
mod external;
mod instance;
mod manager;

pub use config::{
    ContextResult, OpenJiuwenConfig, PluginConfig, PluginHostServices, PluginInstall,
    PluginsSection,
};
pub use error::PluginError;
pub use external::LoadedPluginLibrary;
pub use instance::{ContextEngineRef, LoadedPlugin, MemoryPluginRef, ToolSearchRef};
pub use manager::PluginManager;
