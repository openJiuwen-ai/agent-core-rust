//! 进程级全局工具注册表端口 —— single_agent / duplexagent / foundation
//! 读工具的统一入口（Java origin：`Runner.resourceMgr().getTool*` 的静态
//! 访问习惯）。
//!
//! 依赖单向化：这些模块不再回指 `runner`，而是经本端口读同一份
//! `ResourceMgr`。`Runner::global()` 首次初始化时单实例两槽安装（见
//! [`init`]）——本端口的 `Arc` 与 `Runner::global()` 返回的 `Arc` 指向
//! 同一 `RwLock` 分配，写经任一槽对另一槽立即可见。仅暴露读路径两个
//! 方法：生产调用点收敛后只需 `get_tool` / `get_tool_with_tag` /
//! `get_mcp_tool`（写路径仍走 `runner::ResourceMgr`）。

use std::sync::{Arc, OnceLock};

use tokio::sync::RwLock;

use crate::common::TagMatchStrategy;
use crate::runner::resource::ResourceMgr;
use crate::tools::Tool;

/// Read-only tool-query port (mirrors Java `Runner.resourceMgr().getTool*`).
pub trait GlobalToolRegistry: Send + Sync {
    /// Get a tool by id (mirrors Java `getTool(id)`).
    fn get_tool(&self, name: &str) -> Option<Arc<dyn Tool>>;

    /// Get a tool by name + tag query (mirrors Java `getTool(id, tag, strategy)`).
    fn get_tool_with_tag(
        &self,
        name: &str,
        query_tags: &[String],
        strategy: TagMatchStrategy,
    ) -> Option<Arc<dyn Tool>>;

    /// Get a single MCP tool by name + server id (mirrors Java
    /// `ToolMgr.getMcpTool`). Composes the id via `generate_mcp_tool_id`
    /// against the server's registered name, so it stays on the port rather
    /// than being inlined by callers.
    fn get_mcp_tool(&self, tool_name: &str, server_id: &str) -> Option<Arc<dyn Tool>>;
}

static GLOBAL: OnceLock<Arc<RwLock<dyn GlobalToolRegistry>>> = OnceLock::new();

/// The process-global tool registry (mirrors `Runner.resourceMgr()` access).
///
/// Panics if not initialized yet - call `Runner::global()` (or start a
/// runner) first. Function name mirrors `Runner::global()`.
pub fn global() -> Arc<RwLock<dyn GlobalToolRegistry>> {
    match GLOBAL.get() {
        Some(g) => g.clone(),
        None => panic!(
            "global_tool_registry::global(): not initialized yet - call \
             Runner::global()/Runner::start() first (Java: Runner.resourceMgr())"
        ),
    }
}

/// Install the single shared instance (called from `Runner::global()`'s
/// get_or_init; idempotent - repeated calls are ignored).
pub(crate) fn init(mgr: Arc<RwLock<ResourceMgr>>) {
    let _ = GLOBAL.set(mgr);
}
