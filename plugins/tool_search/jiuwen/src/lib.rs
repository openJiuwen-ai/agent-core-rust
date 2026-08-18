//! External tool-search 插件（cdylib 模板）。
//!
//! [Java 类比] `implements ToolSearchPlugin { String toolSearch(String query) }`
//! 返回 JSON 字符串描述匹配的工具列表。

use std::ffi::{CStr, CString};
use std::os::raw::{c_char, c_int, c_void};
use std::sync::atomic::{AtomicU64, Ordering};

use openjiuwen_core::plugin::plugin_sdk::{
    PluginHandle, PluginKind, PluginMeta, PluginStatus, ToolSearchVTable, PLUGIN_ABI_VERSION,
};

struct SearchState {
    /// 调用计数 — 演示 instance 级状态（类似插件类里的 AtomicLong）。
    invocations: AtomicU64,
}

impl SearchState {
    fn new() -> Self {
        Self {
            invocations: AtomicU64::new(0),
        }
    }
}

const PLUGIN_NAME: &[u8] = b"jiuwen\0";
const PLUGIN_VERSION: &[u8] = b"0.1.0\0";

static TOOL_SEARCH_VTABLE: ToolSearchVTable = ToolSearchVTable {
    tool_search: ext_tool_search,
};

fn string_to_c(value: String) -> *mut c_char {
    CString::new(value).map(CString::into_raw).unwrap_or(std::ptr::null_mut())
}

unsafe fn c_to_str<'a>(ptr: *const c_char) -> Option<&'a str> {
    if ptr.is_null() {
        None
    } else {
        CStr::from_ptr(ptr).to_str().ok()
    }
}

unsafe fn instance(ptr: *mut c_void) -> Option<&'static SearchState> {
    if ptr.is_null() {
        None
    } else {
        Some(&*(ptr as *const SearchState))
    }
}

extern "C" fn ext_tool_search(
    instance_ptr: *mut c_void,
    input: *const c_char,
    out: *mut *mut c_char,
) -> c_int {
    let Some(state) = (unsafe { instance(instance_ptr) }) else {
        return PluginStatus::InvalidArgument as c_int;
    };
    let Some(query) = (unsafe { c_to_str(input) }) else {
        return PluginStatus::InvalidArgument as c_int;
    };
    let invocation = state.invocations.fetch_add(1, Ordering::Relaxed) + 1;
    let payload = serde_json::json!({
        "plugin": "jiuwen",
        "invocation": invocation,
        "query": query,
        "matches": [],
    });
    let encoded = string_to_c(payload.to_string());
    if encoded.is_null() {
        return PluginStatus::InternalError as c_int;
    }
    unsafe {
        *out = encoded;
    }
    PluginStatus::Ok as c_int
}

extern "C" fn ext_free_string(value: *mut c_char) {
    if !value.is_null() {
        unsafe {
            let _ = CString::from_raw(value);
        }
    }
}

extern "C" fn ext_destroy(handle: *mut PluginHandle) {
    if handle.is_null() {
        return;
    }
    unsafe {
        let boxed = Box::from_raw(handle);
        if !boxed.instance.is_null() {
            let _ = Box::from_raw(boxed.instance as *mut SearchState);
        }
    }
}

#[no_mangle]
pub extern "C" fn plugin_entry() -> *mut PluginHandle {
    let state = Box::new(SearchState::new());
    let handle = Box::new(PluginHandle {
        meta: PluginMeta {
            abi_version: PLUGIN_ABI_VERSION,
            kind: PluginKind::ToolSearch as u32,
            name: PLUGIN_NAME.as_ptr() as *const c_char,
            version: PLUGIN_VERSION.as_ptr() as *const c_char,
        },
        instance: Box::into_raw(state) as *mut c_void,
        vtable: &TOOL_SEARCH_VTABLE as *const ToolSearchVTable as *const c_void,
        free_string: ext_free_string,
        destroy: ext_destroy,
    });
    Box::into_raw(handle)
}
