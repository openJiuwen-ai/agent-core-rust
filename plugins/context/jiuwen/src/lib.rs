//! Builtin context-engine 插件（rlib，静态链入 demo_host）。
//!
//! # 与 external cdylib 的区别
//!
//! | | external (`other_ctx`) | builtin（本文件） |
//! |---|---|---|
//! | 编译产物 | `.dll` / `.so` | 编入宿主 `.exe` |
//! | 接入方式 | `plugin_entry` + dlopen | `register_builtin_context_engine` |
//! | 接口形式 | C vtable | Rust `trait` |
//! | Java 类比 | 独立 jar + ClassLoader | classpath 内的 `@Component` |
//!
//! # 并发模型
//!
//! - 外层 `RwLock<HashMap<session_id, ...>>` ≈ `ConcurrentHashMap<String, SessionState>`
//! - 内层 `Mutex` ≈ 单个 session 内的 synchronized

use std::collections::HashMap;
use std::path::Path;
use std::sync::{Mutex, RwLock};

use openjiuwen_core::plugin::{
    plugin_sdk::{ModelPolicySnapshot, PluginKind},
    BuiltinContextEngine, BuiltinPlugin, ContextResult,
};

/// runtime-scoped 插件对象（进程内一份，多个 session 共享）。
pub struct JiuwenBuiltinEngine {
    sessions: RwLock<HashMap<String, Mutex<String>>>,
}

impl JiuwenBuiltinEngine {
    pub fn new() -> Self {
        Self {
            sessions: RwLock::new(HashMap::new()),
        }
    }
}

impl Default for JiuwenBuiltinEngine {
    fn default() -> Self {
        Self::new()
    }
}

impl BuiltinPlugin for JiuwenBuiltinEngine {
    fn name(&self) -> &str {
        "jiuwen"
    }

    fn kind(&self) -> PluginKind {
        PluginKind::ContextEngine
    }

    /// 每个 session 首次 create_builtin_instance 时调用。
    fn init(
        &self,
        session_id: &str,
        model_policy: &ModelPolicySnapshot,
        _user_data_root: &Path,
    ) -> Result<(), String> {
        let mut sessions = self
            .sessions
            .write()
            .map_err(|error| format!("jiuwen sessions poisoned: {error}"))?;
        sessions.insert(
            session_id.to_string(),
            Mutex::new(format!("{}:{}", model_policy.provider, model_policy.model_id)),
        );
        Ok(())
    }

    fn dispose_session(&self, session_id: &str) -> Result<(), String> {
        let mut sessions = self
            .sessions
            .write()
            .map_err(|error| format!("jiuwen sessions poisoned: {error}"))?;
        sessions.remove(session_id);
        Ok(())
    }
}

impl BuiltinContextEngine for JiuwenBuiltinEngine {
    fn compact(&self, session_id: &str, input: &str) -> Result<ContextResult, String> {
        let sessions = self
            .sessions
            .read()
            .map_err(|error| format!("jiuwen sessions poisoned: {error}"))?;
        let guard = sessions
            .get(session_id)
            .ok_or_else(|| format!("unknown session {session_id}"))?
            .lock()
            .map_err(|error| format!("session lock poisoned: {error}"))?;
        Ok(ContextResult {
            stable_prefix: format!("[jiuwen/compact v1 model={guard}] "),
            mutable_part: input.to_string(),
            stable_hash: None,
        })
    }

    fn assemble(&self, session_id: &str, input: &str) -> Result<ContextResult, String> {
        let _ = session_id;
        Ok(ContextResult {
            stable_prefix: "[jiuwen/assemble v1] ".to_string(),
            mutable_part: input.to_string(),
            stable_hash: None,
        })
    }
}

/// 供 demo_host 注册用的工厂函数。
///
/// [Java 类比] `() -> new JiuwenContextEnginePlugin(...)`
pub fn create_jiuwen_builtin() -> JiuwenBuiltinEngine {
    JiuwenBuiltinEngine::new()
}
