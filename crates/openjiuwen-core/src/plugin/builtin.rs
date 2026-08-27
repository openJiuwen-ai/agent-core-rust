//! Builtin（静态编入宿主）插件的 Rust trait 定义。
//!
//! External 插件走 C ABI + vtable；Builtin 插件直接实现这些 trait，
//! 类似 Java 里**不需要**单独 ClassLoader、直接 new 实现类并注册到 `PluginManager`。
//!
//! # 生命周期模型
//!
//! ```text
//! runtime-scoped:  Arc<dyn BuiltinContextEngine>  注册一次，进程内共享
//!                  ≈ Spring 单例 Bean / PluginFactory 只创建一份实现
//!
//! session-scoped:  init(session_id) / compact(session_id, ...)
//!                  dispose_session(session_id)
//!                  ≈ @SessionScope 或按 sessionId 索引的 Map
//! ```

use std::path::Path;

use super::plugin_mgr::ContextResult;
use super::plugin_sdk::{ModelPolicySnapshot, PluginKind};

/// 所有 builtin 插件的公共生命周期接口。
///
/// [Java 类比] `Plugin` 基类 / `AutoCloseable` 的 session 变体。
pub trait BuiltinPlugin: Send + Sync {
    /// 必须与 `plugin.json` 里 `installs.<category>.<alias>` 的 alias 一致。
    fn name(&self) -> &str;
    fn kind(&self) -> PluginKind;
    /// 注入宿主能力（DB、HTTP 等）。demo 里为空实现。
    fn bind_host_services(
        &self,
        _services: &super::plugin_mgr::PluginHostServices,
    ) -> Result<(), String> {
        Ok(())
    }
    /// 每个 session 创建 wrapper 时调用一次。
    fn init(
        &self,
        session_id: &str,
        model_policy: &ModelPolicySnapshot,
        user_data_root: &Path,
    ) -> Result<(), String>;
    /// wrapper drop 时调用，释放该 session 的状态。
    fn dispose_session(&self, session_id: &str) -> Result<(), String> {
        let _ = session_id;
        Ok(())
    }
}

/// Context Engine 能力接口。
///
/// [Java 类比] `interface ContextEnginePlugin extends Plugin`
pub trait BuiltinContextEngine: BuiltinPlugin {
    fn compact(&self, session_id: &str, input: &str) -> Result<ContextResult, String>;
    fn assemble(&self, session_id: &str, input: &str) -> Result<ContextResult, String>;
}

/// Tool Search 能力接口。
///
/// [Java 类比] `interface ToolSearchPlugin extends Plugin`
pub trait BuiltinToolSearch: BuiltinPlugin {
    fn tool_search(&self, session_id: &str, query: &str) -> Result<String, String>;
}
