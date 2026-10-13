use std::ffi::{CStr, CString};
use std::os::raw::{c_char, c_int, c_void};
use std::sync::{Arc, Mutex};

use libloading::{Library, Symbol};

use super::super::plugin_sdk::{
    ContextEngineVTable, ContextOutput, MemoryVTable, PluginEntryFn, PluginHandle, PluginKind,
    PluginStatus, PLUGIN_ABI_VERSION, PLUGIN_ENTRY_SYMBOL,
};
use super::config::ContextResult;
use super::error::PluginError;

/// Loaded external library for one slot (no live instance yet).
#[derive(Clone)]
pub struct LoadedPluginLibrary {
    pub(crate) slot: String,
    pub(crate) alias: String,
    pub(crate) kind: PluginKind,
    pub(crate) version: String,
    pub(crate) library: Arc<Library>,
    pub(crate) call_lock: Arc<Mutex<()>>,
}

impl LoadedPluginLibrary {
    pub fn slot(&self) -> &str {
        &self.slot
    }

    pub fn alias(&self) -> &str {
        &self.alias
    }

    pub fn kind(&self) -> PluginKind {
        self.kind
    }

    pub(crate) fn create_handle(&self) -> Result<*mut PluginHandle, PluginError> {
        let _guard = self
            .call_lock
            .lock()
            .map_err(|e| PluginError::Internal(e.to_string()))?;
        let handle_ptr = unsafe {
            let entry: Symbol<PluginEntryFn> =
                self.library.get(PLUGIN_ENTRY_SYMBOL).map_err(|source| {
                    PluginError::MissingEntry {
                        name: self.alias.clone(),
                        source,
                    }
                })?;
            entry()
        };
        if handle_ptr.is_null() {
            return Err(PluginError::NullHandle {
                name: self.alias.clone(),
            });
        }
        Ok(handle_ptr)
    }
}

pub(crate) fn slot_to_kind(slot: &str) -> Option<PluginKind> {
    match slot {
        "context_engine" => Some(PluginKind::ContextEngine),
        "tool_search" => Some(PluginKind::ToolSearch),
        "memory" => Some(PluginKind::Memory),
        _ => None,
    }
}

pub(crate) fn plugin_kind_from_u32(raw: u32) -> Option<PluginKind> {
    match raw {
        x if x == PluginKind::ContextEngine as u32 => Some(PluginKind::ContextEngine),
        x if x == PluginKind::ToolSearch as u32 => Some(PluginKind::ToolSearch),
        x if x == PluginKind::Memory as u32 => Some(PluginKind::Memory),
        _ => None,
    }
}

pub(crate) fn probe_library(
    alias: &str,
    library: &Library,
) -> Result<(PluginKind, String), PluginError> {
    let handle_ptr = unsafe {
        let entry: Symbol<PluginEntryFn> =
            library
                .get(PLUGIN_ENTRY_SYMBOL)
                .map_err(|source| PluginError::MissingEntry {
                    name: alias.to_string(),
                    source,
                })?;
        entry()
    };
    if handle_ptr.is_null() {
        return Err(PluginError::NullHandle {
            name: alias.to_string(),
        });
    }
    let meta = unsafe { &(*handle_ptr).meta };
    if meta.abi_version != PLUGIN_ABI_VERSION {
        unsafe { ((*handle_ptr).destroy)(handle_ptr) };
        return Err(PluginError::AbiMismatch {
            name: alias.to_string(),
            got: meta.abi_version,
            expected: PLUGIN_ABI_VERSION,
        });
    }
    let kind = plugin_kind_from_u32(meta.kind).ok_or_else(|| {
        unsafe { ((*handle_ptr).destroy)(handle_ptr) };
        PluginError::UnknownKind {
            name: alias.to_string(),
            kind: meta.kind,
        }
    })?;
    unsafe { ((*handle_ptr).destroy)(handle_ptr) };
    Ok((kind, alias.to_string()))
}

pub(crate) unsafe fn dispose_external(kind: PluginKind, handle: *mut PluginHandle) {
    let handle_ref = &*handle;
    match kind {
        PluginKind::ContextEngine => {
            let vtable = handle_ref.vtable as *const ContextEngineVTable;
            if !vtable.is_null() {
                if let Some(dispose) = (*vtable).dispose {
                    dispose(handle_ref.instance);
                }
            }
        }
        PluginKind::ToolSearch => {}
        PluginKind::Memory => {
            let vtable = handle_ref.vtable as *const MemoryVTable;
            if !vtable.is_null() {
                if let Some(dispose) = (*vtable).dispose {
                    dispose(handle_ref.instance);
                }
            }
        }
    }
}

pub(crate) fn call_context_io(
    name: &str,
    handle: &PluginHandle,
    op: &'static str,
    f: extern "C" fn(*mut c_void, *const c_char, *mut ContextOutput) -> c_int,
    input: &str,
) -> Result<ContextResult, PluginError> {
    let c_input = CString::new(input)?;
    let mut out = ContextOutput::default();
    let status = f(handle.instance, c_input.as_ptr(), &mut out as *mut _);

    let take = |p: *mut c_char| -> Result<Option<String>, PluginError> {
        if p.is_null() {
            return Ok(None);
        }
        let s = unsafe { CStr::from_ptr(p) }
            .to_str()
            .map(|value| value.to_owned())
            .map_err(|_| PluginError::NonUtf8 {
                name: name.to_string(),
                op,
            });
        (handle.free_string)(p);
        s.map(Some)
    };

    let stable_prefix = take(out.stable_prefix);
    let mutable_part = take(out.mutable_part);
    let stable_hash = take(out.stable_hash);

    if status != PluginStatus::Ok as c_int {
        return Err(PluginError::PluginCall {
            name: name.to_string(),
            op,
            status,
        });
    }

    Ok(ContextResult {
        stable_prefix: stable_prefix?.ok_or_else(|| PluginError::NullOutput {
            name: name.to_string(),
            op,
        })?,
        mutable_part: mutable_part?.unwrap_or_default(),
        stable_hash: stable_hash?,
    })
}

pub(crate) fn call_string_io(
    name: &str,
    handle: &PluginHandle,
    op: &'static str,
    f: extern "C" fn(*mut c_void, *const c_char, *mut *mut c_char) -> c_int,
    input: &str,
) -> Result<String, PluginError> {
    let c_input = CString::new(input)?;
    let mut out: *mut c_char = std::ptr::null_mut();
    let status = f(handle.instance, c_input.as_ptr(), &mut out as *mut _);
    if status != PluginStatus::Ok as c_int {
        if !out.is_null() {
            (handle.free_string)(out);
        }
        return Err(PluginError::PluginCall {
            name: name.to_string(),
            op,
            status,
        });
    }
    if out.is_null() {
        return Err(PluginError::NullOutput {
            name: name.to_string(),
            op,
        });
    }
    let result = unsafe { CStr::from_ptr(out) }
        .to_str()
        .map(|value| value.to_owned())
        .map_err(|_| PluginError::NonUtf8 {
            name: name.to_string(),
            op,
        });
    (handle.free_string)(out);
    result
}

pub(crate) fn call_memory_output(
    name: &str,
    handle: &PluginHandle,
    op: &'static str,
    f: extern "C" fn(*mut c_void, *const c_char, *mut *mut c_char) -> c_int,
    input: &str,
) -> Result<String, PluginError> {
    call_string_io(name, handle, op, f, input)
}

pub(crate) fn call_memory_sync(
    name: &str,
    handle: &PluginHandle,
    op: &'static str,
    f: extern "C" fn(*mut c_void, *const c_char, *const c_char) -> c_int,
    user_msg: &str,
    assistant_msg: &str,
) -> Result<(), PluginError> {
    let user = CString::new(user_msg)?;
    let assistant = CString::new(assistant_msg)?;
    let status = f(handle.instance, user.as_ptr(), assistant.as_ptr());
    if status == PluginStatus::Ok as c_int {
        Ok(())
    } else {
        Err(PluginError::PluginCall {
            name: name.to_string(),
            op,
            status,
        })
    }
}

pub(crate) fn call_memory_schemas(
    name: &str,
    handle: &PluginHandle,
    op: &'static str,
    f: extern "C" fn(*mut c_void, *mut *mut c_char) -> c_int,
) -> Result<String, PluginError> {
    let mut out = std::ptr::null_mut();
    let status = f(handle.instance, &mut out);
    if status != PluginStatus::Ok as c_int {
        if !out.is_null() {
            (handle.free_string)(out);
        }
        return Err(PluginError::PluginCall {
            name: name.to_string(),
            op,
            status,
        });
    }
    if out.is_null() {
        return Err(PluginError::NullOutput {
            name: name.to_string(),
            op,
        });
    }
    let value = unsafe { CStr::from_ptr(out) }
        .to_str()
        .map(str::to_owned)
        .map_err(|_| PluginError::NonUtf8 {
            name: name.to_string(),
            op,
        });
    (handle.free_string)(out);
    value
}

pub(crate) fn call_memory_tool(
    name: &str,
    handle: &PluginHandle,
    op: &'static str,
    f: extern "C" fn(*mut c_void, *const c_char, *const c_char, *mut *mut c_char) -> c_int,
    tool_name: &str,
    args_json: &str,
) -> Result<String, PluginError> {
    let tool = CString::new(tool_name)?;
    let args = CString::new(args_json)?;
    let mut out = std::ptr::null_mut();
    let status = f(handle.instance, tool.as_ptr(), args.as_ptr(), &mut out);
    if status != PluginStatus::Ok as c_int {
        if !out.is_null() {
            (handle.free_string)(out);
        }
        return Err(PluginError::PluginCall {
            name: name.to_string(),
            op,
            status,
        });
    }
    if out.is_null() {
        return Err(PluginError::NullOutput {
            name: name.to_string(),
            op,
        });
    }
    let value = unsafe { CStr::from_ptr(out) }
        .to_str()
        .map(str::to_owned)
        .map_err(|_| PluginError::NonUtf8 {
            name: name.to_string(),
            op,
        });
    (handle.free_string)(out);
    value
}

pub(crate) fn call_memory_init(
    name: &str,
    handle: &PluginHandle,
    f: extern "C" fn(*mut c_void, *const c_char, *const c_char, *const c_char) -> c_int,
    user_id: &str,
    scope_id: &str,
    session_id: &str,
) -> Result<(), PluginError> {
    let user = CString::new(user_id)?;
    let scope = CString::new(scope_id)?;
    let session = CString::new(session_id)?;
    let status = f(
        handle.instance,
        user.as_ptr(),
        scope.as_ptr(),
        session.as_ptr(),
    );
    if status == PluginStatus::Ok as c_int {
        Ok(())
    } else {
        Err(PluginError::PluginCall {
            name: name.to_string(),
            op: "initialize",
            status,
        })
    }
}
