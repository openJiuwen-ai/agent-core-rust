//! 把已加载的 memory 动态插件适配成 [`MemoryProvider`]。
//!
//! 动态库的加载在 `plugin`，本适配器留在 `memory`，由记忆层调用插件层。
//! C ABI 调用是同步的，外层 Tokio timeout 无法打断插件里的阻塞。

use std::collections::HashMap;
use std::path::Path;
use std::sync::Arc;

use async_trait::async_trait;
use serde_json::{Map, Value};
use tokio::sync::Mutex;

use crate::common::exception::{build_error, BaseError, StatusCode};
use crate::plugin::{LoadedPlugin, OpenJiuwenConfig, PluginManager};

use super::provider::{MemoryProvider, ProviderCallContext, SystemPromptBlock};

/// 持有插件句柄和动态库生命周期，并缓存注册时就能读取的工具定义。
pub struct PluginMemoryProvider {
    plugin: Arc<Mutex<LoadedPlugin>>,
    name: String,
    tools: Vec<Value>,
}

impl PluginMemoryProvider {
    /// 在注册 rail 之前读取插件 schema，避免首次调用时注册错误的默认工具。
    pub async fn new(
        plugin: Arc<Mutex<LoadedPlugin>>,
        name: impl Into<String>,
    ) -> Result<Self, BaseError> {
        let tools = {
            let loaded = plugin.lock().await;
            let memory = loaded.as_memory().ok_or_else(|| {
                build_error(
                    StatusCode::MemoryInitError,
                    "loaded plugin is not a memory plugin",
                )
            })?;
            let raw = memory
                .tool_schemas()
                .map_err(|error| build_error(StatusCode::MemoryInitError, error.to_string()))?;
            serde_json::from_str(&raw).map_err(|error| {
                build_error(
                    StatusCode::MemoryInitError,
                    format!("invalid memory tool schemas: {error}"),
                )
            })?
        };
        Ok(Self {
            plugin,
            name: name.into(),
            tools,
        })
    }

    /// 从目录中的 `plugin.json` 与 `.openjiuwen.json` 加载 `plugins.memory` 槽。
    pub async fn from_openjiuwen_dir(root: impl AsRef<Path>) -> Result<Self, BaseError> {
        let root = root.as_ref();
        let host = OpenJiuwenConfig::from_file(root.join(".openjiuwen.json"))
            .map_err(|error| build_error(StatusCode::MemoryInitError, error.to_string()))?;
        let alias = host.plugins.get("memory").cloned().ok_or_else(|| {
            build_error(
                StatusCode::MemoryInitError,
                "`.openjiuwen.json` has no plugins.memory slot",
            )
        })?;
        let mut manager = PluginManager::from_config_files(&[root.join("plugin.json")])
            .map_err(|error| build_error(StatusCode::MemoryInitError, error.to_string()))?;
        let failures = manager.load_slots(&HashMap::from([("memory".to_string(), alias.clone())]));
        if !failures.is_empty() {
            return Err(build_error(
                StatusCode::MemoryInitError,
                format!("memory plugin load failed: {failures:?}"),
            ));
        }
        let instance = manager
            .create_plugin_instance("memory")
            .map_err(|error| build_error(StatusCode::MemoryInitError, error.to_string()))?;
        Self::new(Arc::new(Mutex::new(instance)), alias).await
    }
}

#[async_trait]
impl MemoryProvider for PluginMemoryProvider {
    fn name(&self) -> &str {
        &self.name
    }

    fn is_available(&self) -> bool {
        true
    }

    async fn initialize(&self, ctx: &ProviderCallContext) -> Result<(), BaseError> {
        let plugin = self.plugin.lock().await;
        let memory = plugin.as_memory().ok_or_else(|| {
            build_error(
                StatusCode::MemoryInitError,
                "loaded plugin is not a memory plugin",
            )
        })?;
        memory
            .initialize(
                ctx.user_id.as_deref().unwrap_or(""),
                ctx.scope_id.as_deref().unwrap_or(""),
                ctx.session_id.as_deref().unwrap_or(""),
            )
            .map_err(|error| build_error(StatusCode::MemoryInitError, error.to_string()))
    }

    fn get_tool_schemas(&self) -> Vec<Value> {
        self.tools.clone()
    }

    async fn handle_tool_call(
        &self,
        tool_name: &str,
        args: &Map<String, Value>,
    ) -> Result<String, BaseError> {
        let plugin = self.plugin.lock().await;
        let memory = plugin.as_memory().ok_or_else(|| {
            build_error(
                StatusCode::MemoryGetMemoryExecutionError,
                "loaded plugin is not a memory plugin",
            )
        })?;
        memory
            .handle_tool_call(tool_name, &Value::Object(args.clone()))
            .map_err(|error| {
                build_error(StatusCode::MemoryGetMemoryExecutionError, error.to_string())
            })
    }

    async fn prefetch(&self, query: &str, _ctx: &ProviderCallContext) -> Result<String, BaseError> {
        let plugin = self.plugin.lock().await;
        let memory = plugin.as_memory().ok_or_else(|| {
            build_error(
                StatusCode::MemoryGetMemoryExecutionError,
                "loaded plugin is not a memory plugin",
            )
        })?;
        memory.prefetch(query).map_err(|error| {
            build_error(StatusCode::MemoryGetMemoryExecutionError, error.to_string())
        })
    }

    async fn sync_turn(
        &self,
        user_msg: &str,
        assistant_msg: &str,
        _ctx: &ProviderCallContext,
    ) -> Result<(), BaseError> {
        let plugin = self.plugin.lock().await;
        let memory = plugin.as_memory().ok_or_else(|| {
            build_error(
                StatusCode::MemoryAddMemoryExecutionError,
                "loaded plugin is not a memory plugin",
            )
        })?;
        memory.sync_turn(user_msg, assistant_msg).map_err(|error| {
            build_error(StatusCode::MemoryAddMemoryExecutionError, error.to_string())
        })
    }

    fn system_prompt_block(&self) -> SystemPromptBlock {
        SystemPromptBlock::Text(
            "# External Memory\nUse the registered memory tools for durable facts and preferences."
                .into(),
        )
    }
}
