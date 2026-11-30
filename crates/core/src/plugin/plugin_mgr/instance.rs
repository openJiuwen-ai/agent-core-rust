use std::path::Path;
use std::sync::{Arc, Mutex};

use libloading::Library;

use super::super::plugin_sdk::{
    ContextEngineVTable, MemoryHostServices, MemoryVTable, ModelPolicySnapshot, PluginHandle,
    PluginKind, PluginStatus, ToolSearchVTable,
};
use super::config::ContextResult;
use super::error::PluginError;
use super::external::{
    call_context_io, call_memory_init, call_memory_output, call_memory_schemas, call_memory_sync,
    call_memory_tool, call_string_io, dispose_external,
};
use std::ffi::{CStr, CString};
use std::os::raw::{c_char, c_int, c_void};

pub(crate) enum LoadedPluginInner {
    External {
        name: String,
        kind: PluginKind,
        handle: *mut PluginHandle,
        #[allow(dead_code)]
        library: Arc<Library>,
        call_lock: Arc<Mutex<()>>,
        session_id: Option<String>,
    },
}

/// Session-scoped plugin wrapper.
pub struct LoadedPlugin {
    pub(crate) inner: LoadedPluginInner,
}

unsafe impl Send for LoadedPlugin {}
unsafe impl Sync for LoadedPlugin {}

impl LoadedPlugin {
    pub fn session_id(&self) -> Option<&str> {
        let LoadedPluginInner::External { session_id, .. } = &self.inner;
        session_id.as_deref()
    }

    pub fn init_external(
        &mut self,
        session_id: &str,
        model_policy: &ModelPolicySnapshot,
        user_data_root: &Path,
    ) -> Result<(), PluginError> {
        let LoadedPluginInner::External {
            name,
            kind,
            handle,
            call_lock,
            session_id: stored,
            ..
        } = &mut self.inner;
        if *kind != PluginKind::ContextEngine {
            *stored = Some(session_id.to_string());
            return Ok(());
        }
        let policy_json = serde_json::to_string(model_policy)
            .map_err(|e| PluginError::Internal(e.to_string()))?;
        let _guard = call_lock
            .lock()
            .map_err(|e| PluginError::Internal(e.to_string()))?;
        let handle_ref = unsafe { &**handle };
        let vtable = handle_ref.vtable as *const ContextEngineVTable;
        if vtable.is_null() {
            return Err(PluginError::Internal("null context vtable".into()));
        }
        let init_fn = unsafe { (*vtable).init };
        let Some(init_fn) = init_fn else {
            *stored = Some(session_id.to_string());
            return Ok(());
        };
        let session_c = CString::new(session_id)?;
        let policy_c = CString::new(policy_json)?;
        let root_c = CString::new(user_data_root.to_string_lossy().as_ref())?;
        let status = init_fn(
            handle_ref.instance,
            session_c.as_ptr(),
            policy_c.as_ptr(),
            root_c.as_ptr(),
        );
        if status != PluginStatus::Ok as c_int {
            return Err(PluginError::PluginCall {
                name: name.clone(),
                op: "init",
                status,
            });
        }
        *stored = Some(session_id.to_string());
        Ok(())
    }

    pub fn as_context_engine(&self) -> Option<ContextEngineRef<'_>> {
        match &self.inner {
            LoadedPluginInner::External {
                name,
                kind,
                handle,
                call_lock,
                ..
            } if *kind == PluginKind::ContextEngine => {
                let handle_ref = unsafe { &**handle };
                let vtable = handle_ref.vtable as *const ContextEngineVTable;
                if vtable.is_null() {
                    return None;
                }
                Some(ContextEngineRef::External {
                    name: name.as_str(),
                    handle: handle_ref,
                    vtable: unsafe { &*vtable },
                    call_lock,
                })
            }
            _ => None,
        }
    }

    pub fn as_tool_search(&self) -> Option<ToolSearchRef<'_>> {
        match &self.inner {
            LoadedPluginInner::External {
                name,
                kind,
                handle,
                call_lock,
                ..
            } if *kind == PluginKind::ToolSearch => {
                let handle_ref = unsafe { &**handle };
                let vtable = handle_ref.vtable as *const ToolSearchVTable;
                if vtable.is_null() {
                    return None;
                }
                Some(ToolSearchRef::External {
                    name: name.as_str(),
                    handle: handle_ref,
                    vtable: unsafe { &*vtable },
                    call_lock,
                })
            }
            _ => None,
        }
    }

    pub fn as_memory(&self) -> Option<MemoryPluginRef<'_>> {
        match &self.inner {
            LoadedPluginInner::External {
                name,
                kind,
                handle,
                call_lock,
                ..
            } if *kind == PluginKind::Memory => {
                let handle_ref = unsafe { &**handle };
                let vtable = handle_ref.vtable as *const MemoryVTable;
                if vtable.is_null() {
                    return None;
                }
                Some(MemoryPluginRef::External {
                    name: name.as_str(),
                    handle: handle_ref,
                    vtable: unsafe { &*vtable },
                    call_lock,
                })
            }
            _ => None,
        }
    }
}

impl Drop for LoadedPlugin {
    fn drop(&mut self) {
        let LoadedPluginInner::External {
            kind,
            handle,
            call_lock,
            ..
        } = &self.inner;
        if handle.is_null() {
            return;
        }
        if let Ok(_guard) = call_lock.lock() {
            unsafe {
                let handle_ptr = *handle;
                dispose_external(*kind, handle_ptr);
                let destroy = (*handle_ptr).destroy;
                destroy(handle_ptr);
            }
        }
    }
}

pub enum ContextEngineRef<'a> {
    External {
        name: &'a str,
        handle: &'a PluginHandle,
        vtable: &'a ContextEngineVTable,
        call_lock: &'a Mutex<()>,
    },
}

impl ContextEngineRef<'_> {
    pub fn compact(&self, input: &str) -> Result<ContextResult, PluginError> {
        match self {
            Self::External {
                name,
                handle,
                vtable,
                call_lock,
            } => {
                let _guard = call_lock
                    .lock()
                    .map_err(|e| PluginError::Internal(e.to_string()))?;
                call_context_io(name, handle, "compact", vtable.compact, input)
            }
        }
    }

    pub fn assemble(&self, input: &str) -> Result<ContextResult, PluginError> {
        match self {
            Self::External {
                name,
                handle,
                vtable,
                call_lock,
            } => {
                let _guard = call_lock
                    .lock()
                    .map_err(|e| PluginError::Internal(e.to_string()))?;
                call_context_io(name, handle, "assemble", vtable.assemble, input)
            }
        }
    }
}

pub enum ToolSearchRef<'a> {
    External {
        name: &'a str,
        handle: &'a PluginHandle,
        vtable: &'a ToolSearchVTable,
        call_lock: &'a Mutex<()>,
    },
}

impl ToolSearchRef<'_> {
    pub fn tool_search(&self, query: &str) -> Result<String, PluginError> {
        match self {
            Self::External {
                name,
                handle,
                vtable,
                call_lock,
            } => {
                let _guard = call_lock
                    .lock()
                    .map_err(|e| PluginError::Internal(e.to_string()))?;
                call_string_io(name, handle, "tool_search", vtable.tool_search, query)
            }
        }
    }
}

pub enum MemoryPluginRef<'a> {
    External {
        name: &'a str,
        handle: &'a PluginHandle,
        vtable: &'a MemoryVTable,
        call_lock: &'a Mutex<()>,
    },
}

impl MemoryPluginRef<'_> {
    /// ABI v4 是否提供了 `configure`。
    pub fn supports_configure(&self) -> bool {
        let Self::External { vtable, .. } = self;
        vtable.configure.is_some()
    }

    /// ABI v4 装配。插件没实现（NULL）时返回 `Ok(false)`。
    ///
    /// `services` 必须活到插件 `destroy` 之后——由调用方（`PluginMemoryProvider`）保证。
    pub fn configure(
        &self,
        config_json: &str,
        services: *const MemoryHostServices,
    ) -> Result<bool, PluginError> {
        let Self::External { name, handle, vtable, call_lock } = self;
        let Some(f) = vtable.configure else {
            return Ok(false);
        };
        let _guard = call_lock
            .lock()
            .map_err(|e| PluginError::Internal(e.to_string()))?;
        let input = CString::new(config_json)?;
        let status = f(handle.instance, input.as_ptr(), services);
        if status == PluginStatus::Ok as c_int {
            Ok(true)
        } else {
            Err(PluginError::PluginCall { name: name.to_string(), op: "configure", status })
        }
    }

    /// ABI v4 逐轮。插件没实现时返回 `Ok(None)`。
    pub fn on_turn_end(&self, input_json: &str) -> Result<Option<String>, PluginError> {
        let Self::External { name, handle, vtable, call_lock } = self;
        let Some(f) = vtable.on_turn_end else {
            return Ok(None);
        };
        let _guard = call_lock
            .lock()
            .map_err(|e| PluginError::Internal(e.to_string()))?;
        call_optional_output(name, handle, "on_turn_end", f, input_json).map(Some)
    }

    /// ABI v4 刷盘。插件没实现时返回 `Ok(None)`。
    pub fn flush(&self) -> Result<Option<String>, PluginError> {
        let Self::External { name, handle, vtable, call_lock } = self;
        let Some(f) = vtable.flush else {
            return Ok(None);
        };
        let _guard = call_lock
            .lock()
            .map_err(|e| PluginError::Internal(e.to_string()))?;
        call_optional_output(name, handle, "flush", f, "{}").map(Some)
    }

    pub fn initialize(
        &self,
        user_id: &str,
        scope_id: &str,
        session_id: &str,
    ) -> Result<(), PluginError> {
        let Self::External {
            name,
            handle,
            vtable,
            call_lock,
        } = self;
        let Some(init) = vtable.initialize else {
            return Ok(());
        };
        let _guard = call_lock
            .lock()
            .map_err(|e| PluginError::Internal(e.to_string()))?;
        call_memory_init(name, handle, init, user_id, scope_id, session_id)
    }

    pub fn prefetch(&self, query: &str) -> Result<String, PluginError> {
        let Self::External {
            name,
            handle,
            vtable,
            call_lock,
        } = self;
        let _guard = call_lock
            .lock()
            .map_err(|e| PluginError::Internal(e.to_string()))?;
        call_memory_output(name, handle, "prefetch", vtable.prefetch, query)
    }

    pub fn sync_turn(&self, user_msg: &str, assistant_msg: &str) -> Result<(), PluginError> {
        let Self::External {
            name,
            handle,
            vtable,
            call_lock,
        } = self;
        let _guard = call_lock
            .lock()
            .map_err(|e| PluginError::Internal(e.to_string()))?;
        call_memory_sync(
            name,
            handle,
            "sync_turn",
            vtable.sync_turn,
            user_msg,
            assistant_msg,
        )
    }

    pub fn handle_tool_call(
        &self,
        tool_name: &str,
        args: &serde_json::Value,
    ) -> Result<String, PluginError> {
        let Self::External {
            name,
            handle,
            vtable,
            call_lock,
        } = self;
        let _guard = call_lock
            .lock()
            .map_err(|e| PluginError::Internal(e.to_string()))?;
        call_memory_tool(
            name,
            handle,
            "handle_tool_call",
            vtable.handle_tool_call,
            tool_name,
            &serde_json::to_string(args).map_err(|e| PluginError::Internal(e.to_string()))?,
        )
    }

    pub fn tool_schemas(&self) -> Result<String, PluginError> {
        let Self::External {
            name,
            handle,
            vtable,
            call_lock,
        } = self;
        let _guard = call_lock
            .lock()
            .map_err(|e| PluginError::Internal(e.to_string()))?;
        call_memory_schemas(name, handle, "tool_schemas", vtable.tool_schemas)
    }
}

/// 与 `call_string_io` 相同，但允许插件不写 `out`（返回空串）。
fn call_optional_output(
    name: &str,
    handle: &PluginHandle,
    op: &'static str,
    f: extern "C" fn(*mut c_void, *const c_char, *mut *mut c_char) -> c_int,
    input: &str,
) -> Result<String, PluginError> {
    let c_input = CString::new(input)?;
    let mut out: *mut c_char = std::ptr::null_mut();
    let status = f(handle.instance, c_input.as_ptr(), &mut out as *mut _);
    let text = if out.is_null() {
        Ok(String::new())
    } else {
        let value = unsafe { CStr::from_ptr(out) }
            .to_str()
            .map(str::to_owned)
            .map_err(|_| PluginError::NonUtf8 { name: name.to_string(), op });
        (handle.free_string)(out);
        value
    };
    if status != PluginStatus::Ok as c_int {
        return Err(PluginError::PluginCall { name: name.to_string(), op, status });
    }
    text
}
