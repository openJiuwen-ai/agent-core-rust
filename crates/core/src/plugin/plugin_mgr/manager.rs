//! `PluginManager` — 插件宿主侧的生命周期编排器。
//!
//! 本文件负责把「配置 → 激活 → 实例化」串起来，不直接处理 C ABI 调用细节
//!（见 [`super::external`]）和 session 级 wrapper（见 [`super::instance`]）。
//!
//! # 典型调用顺序
//!
//! ```text
//! 1. PluginManager::from_config_files(&["plugin.json"])   // 或 from_installs
//! 2. load_slots(&openjiuwen_cfg.plugins)                   // 激活 slot
//! 3. create_plugin_instance("context_engine")              // 每个 session 一份
//! 4. LoadedPlugin Drop                                     // 自动销毁
//! ```
//!
//! # 两份配置的分工
//!
//! - `plugin.json` → 写入 `installs`：系统**安装了**哪些插件（含 installPath）
//! - `.openjiuwen.json` → 传入 `load_slots`：每个 slot **当前启用**哪个 alias
//!

use std::collections::HashMap;
use std::path::Path;
use std::sync::{Arc, Mutex};

use libloading::Library;

use super::super::plugin_sdk::PluginKind;
use super::config::{PluginConfig, PluginInstall};
use super::error::PluginError;
use super::external::{plugin_kind_from_u32, probe_library, slot_to_kind, LoadedPluginLibrary};
use super::instance::{LoadedPlugin, LoadedPluginInner};

/// 插件宿主管理器。
///
/// | 字段 | 阶段 | 含义 |
/// |------|------|------|
/// | `installs` | 1 | `plugin.json` 合并后的安装清单 |
/// | `external_libraries` | 2 | 已 dlopen 的 dylib（按 slot 索引，含 alias 与 PluginKind） |
pub struct PluginManager {
    /// `plugin.json` → `plugins.installs`，结构为 `slot → alias → PluginInstall`。
    /// 相对 `installPath` 在 `merge_config_file` 时已解析为绝对路径。
    installs: HashMap<String, HashMap<String, PluginInstall>>,
    /// 阶段 2：slot → 已加载的 dylib。alias 与 [`PluginKind`] 记在 [`LoadedPluginLibrary`] 上。
    external_libraries: HashMap<String, LoadedPluginLibrary>,
}

impl Default for PluginManager {
    fn default() -> Self {
        Self::new()
    }
}

impl PluginManager {
    /// 创建空管理器。通常随后调用 `merge_config_file` 或直接使用 `from_*` 构造。
    pub fn new() -> Self {
        Self {
            installs: HashMap::new(),
            external_libraries: HashMap::new(),
        }
    }

    /// 从多个 `plugin.json` 路径构造，按顺序合并 installs（后写覆盖同 key）。
    pub fn from_config_files(paths: &[impl AsRef<Path>]) -> Result<Self, PluginError> {
        let mut mgr = Self::new();
        for path in paths {
            mgr.merge_config_file(path.as_ref())?;
        }
        Ok(mgr)
    }

    /// 直接使用已解析的 installs 构造（例如 demo 从 `PluginConfig::from_file` 取出）。
    ///
    /// 不会自动 dlopen；须再调用 `load_slots` 才会激活 slot。
    pub fn from_installs(installs: HashMap<String, HashMap<String, PluginInstall>>) -> Self {
        Self {
            installs,
            ..Self::new()
        }
    }

    /// 合并单个 `plugin.json` 到 `installs`。
    ///
    /// - 同 category + alias 后写覆盖
    /// - 相对 `installPath` 基于配置文件所在目录转为绝对路径
    pub fn merge_config_file(&mut self, path: &Path) -> Result<(), PluginError> {
        let base_dir = path.parent().unwrap_or_else(|| Path::new("."));
        let cfg = PluginConfig::from_file(path)?;
        for (category, entries) in cfg.plugins.installs {
            let per_cat = self.installs.entry(category).or_default();
            for (alias, mut install) in entries {
                if let Some(path) = install.install_path.as_ref() {
                    if !path.is_absolute() {
                        install.install_path = Some(base_dir.join(path));
                    }
                }
                per_cat.insert(alias, install);
            }
        }
        Ok(())
    }

    /// 只读访问合并后的安装清单。
    pub fn installs(&self) -> &HashMap<String, HashMap<String, PluginInstall>> {
        &self.installs
    }

    /// 阶段 2：按 `.openjiuwen.json` 的 `plugins` map 激活各 slot。
    ///
    /// 示例配置：
    /// ```json
    /// { "plugins": { "context_engine": "jiuwen", "tool_search": "jiuwen" } }
    /// ```
    ///
    /// dlopen → `plugin_entry` 探测 ABI/kind → 缓存 `LoadedPluginLibrary`。
    /// `plugin.json` 里 `"builtin": true` 的安装项会失败。
    ///
    /// 返回 `(slot, error)` 列表；调用方应决定是否因部分失败而中止启动。
    /// 单个 slot 失败不影响其他 slot 的激活尝试。
    ///
    pub fn load_slots(&mut self, slots: &HashMap<String, String>) -> Vec<(String, PluginError)> {
        let mut failures = Vec::new();
        for (slot, alias) in slots {
            if let Err(err) = self.activate_slot(slot, alias) {
                failures.push((slot.clone(), err));
            }
        }
        failures
    }

    /// 激活单个 slot：查 installs → 推断期望类型 → dlopen。
    fn activate_slot(&mut self, slot: &str, alias: &str) -> Result<(), PluginError> {
        let install = self.lookup_install(slot, alias)?.clone();
        if install.builtin {
            return Err(PluginError::UnsupportedBuiltin {
                slot: slot.to_string(),
                name: alias.to_string(),
            });
        }
        let expected = slot_to_kind(slot).ok_or_else(|| PluginError::UnknownCategory {
            slot: slot.to_string(),
        })?;

        self.activate_external_slot(slot, alias, &install, expected)
    }

    /// dlopen + 探测后立即 destroy 探测 handle，仅保留 `Arc<Library>`。
    ///
    /// 真正的 `PluginHandle` 在 [`Self::create_plugin_instance`] 时通过
    /// `plugin_entry()` 再次创建（每个 session 一份 instance）。
    fn activate_external_slot(
        &mut self,
        slot: &str,
        alias: &str,
        install: &PluginInstall,
        expected: PluginKind,
    ) -> Result<(), PluginError> {
        let path = install.install_path.clone().ok_or_else(|| {
            PluginError::Internal(format!("external install `{alias}` missing installPath"))
        })?;
        // SAFETY: dlopen 是 FFI；路径来自配置，由部署方保证合法。
        let library = Arc::new(unsafe {
            Library::new(&path).map_err(|source| PluginError::LoadLibrary {
                path: path.clone(),
                source,
            })?
        });
        // probe：校验 ABI 版本与 PluginKind，探测完毕即 destroy，不泄漏 handle。
        let (kind, _) = probe_library(alias, &library)?;
        if kind != expected {
            return Err(PluginError::WrongType {
                slot: slot.to_string(),
                name: alias.to_string(),
                expected,
                actual: kind,
            });
        }
        self.external_libraries.insert(
            slot.to_string(),
            LoadedPluginLibrary {
                slot: slot.to_string(),
                alias: alias.to_string(),
                kind,
                version: install.version.clone(),
                library,
                // 同一 slot 的 C ABI 调用串行化，避免多线程并发踩同一 dylib 内全局状态。
                call_lock: Arc::new(Mutex::new(())),
            },
        );
        Ok(())
    }

    /// 查询某 slot 是否已加载 external dylib（builtin slot 返回 `None`）。
    pub fn external_library(&self, slot: &str) -> Option<&LoadedPluginLibrary> {
        self.external_libraries.get(slot)
    }

    /// 阶段 3：为已激活的 slot 创建 session 级插件实例。
    ///
    /// - 调用 `plugin_entry()` 得到新的 `PluginHandle`
    /// - 返回的 `LoadedPlugin` 在 Drop 时会 `dispose? → destroy`
    /// - Context Engine 还须调用 [`LoadedPlugin::init_external`] 完成 ABI v3 的 session init
    ///
    /// 若 slot 尚未加载 dylib，返回 [`PluginError::ExternalSlot`]。
    ///
    /// [Java 类比] `PluginFactory.create(PluginContext)` — 每个 session 调一次。
    pub fn create_plugin_instance(&self, slot: &str) -> Result<LoadedPlugin, PluginError> {
        let library =
            self.external_libraries
                .get(slot)
                .ok_or_else(|| PluginError::ExternalSlot {
                    slot: slot.to_string(),
                })?;
        let handle = library.create_handle()?;
        let meta = unsafe { &(*handle).meta };
        let kind = plugin_kind_from_u32(meta.kind).ok_or_else(|| PluginError::UnknownKind {
            name: library.alias.clone(),
            kind: meta.kind,
        })?;
        Ok(LoadedPlugin {
            inner: LoadedPluginInner::External {
                name: library.alias.clone(),
                kind,
                handle,
                // 克隆 Arc 延长 dylib 生命周期，直至 LoadedPlugin Drop。
                library: Arc::clone(&library.library),
                call_lock: Arc::clone(&library.call_lock),
                session_id: None,
            },
        })
    }

    fn lookup_install(&self, slot: &str, alias: &str) -> Result<&PluginInstall, PluginError> {
        lookup_install(&self.installs, slot, alias)
    }
}

/// 在 installs 树中查找 `(slot, alias)` 对应的安装记录。
fn lookup_install<'a>(
    installs: &'a HashMap<String, HashMap<String, PluginInstall>>,
    slot: &str,
    alias: &str,
) -> Result<&'a PluginInstall, PluginError> {
    installs
        .get(slot)
        .and_then(|entries| entries.get(alias))
        .ok_or_else(|| PluginError::UnknownInstall {
            slot: slot.to_string(),
            name: alias.to_string(),
        })
}
