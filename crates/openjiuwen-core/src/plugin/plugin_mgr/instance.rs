use std::path::Path;
use std::sync::{Arc, Mutex};

use libloading::Library;

use super::super::builtin::{BuiltinContextEngine, BuiltinToolSearch};
use super::super::plugin_sdk::{
    ContextEngineVTable, MemoryVTable, ModelPolicySnapshot, PluginHandle, PluginKind, PluginStatus,
    ToolSearchVTable,
};
use super::config::ContextResult;
use super::error::PluginError;
use super::external::{
    call_context_io, call_memory_init, call_memory_output, call_memory_schemas, call_memory_sync,
    call_memory_tool, call_string_io, dispose_external,
};
use std::ffi::CString;
use std::os::raw::c_int;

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
    BuiltinContextEngine {
        engine: Arc<dyn BuiltinContextEngine>,
        session_id: String,
    },
    BuiltinToolSearch {
        search: Arc<dyn BuiltinToolSearch>,
        session_id: String,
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
        match &self.inner {
            LoadedPluginInner::External { session_id, .. } => session_id.as_deref(),
            LoadedPluginInner::BuiltinContextEngine { session_id, .. } => Some(session_id.as_str()),
            LoadedPluginInner::BuiltinToolSearch { session_id, .. } => Some(session_id.as_str()),
        }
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
        } = &mut self.inner
        else {
            return Ok(());
        };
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
            LoadedPluginInner::BuiltinContextEngine { engine, session_id } => {
                Some(ContextEngineRef::Builtin {
                    engine: Arc::clone(engine),
                    session_id: session_id.clone(),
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
            LoadedPluginInner::BuiltinToolSearch { search, session_id } => {
                Some(ToolSearchRef::Builtin {
                    search: Arc::clone(search),
                    session_id: session_id.clone(),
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
        match &self.inner {
            LoadedPluginInner::External {
                kind,
                handle,
                call_lock,
                ..
            } => {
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
            LoadedPluginInner::BuiltinContextEngine { engine, session_id } => {
                let _ = engine.dispose_session(session_id);
            }
            LoadedPluginInner::BuiltinToolSearch { search, session_id } => {
                let _ = search.dispose_session(session_id);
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
    Builtin {
        engine: Arc<dyn BuiltinContextEngine>,
        session_id: String,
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
            Self::Builtin { engine, session_id } => engine
                .compact(session_id, input)
                .map_err(PluginError::Internal),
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
            Self::Builtin { engine, session_id } => engine
                .assemble(session_id, input)
                .map_err(PluginError::Internal),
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
    Builtin {
        search: Arc<dyn BuiltinToolSearch>,
        session_id: String,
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
            Self::Builtin { search, session_id } => search
                .tool_search(session_id, query)
                .map_err(PluginError::Internal),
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
