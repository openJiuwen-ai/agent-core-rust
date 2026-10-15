//! 通过 C ABI 暴露记忆能力的动态库。每次 `plugin_entry` 创建独立实例，数据只保存在内存中。

use std::ffi::{CStr, CString};
use std::os::raw::{c_char, c_int, c_void};
use std::sync::Mutex;

use openjiuwen_core::plugin::{
    MemoryVTable, PluginHandle, PluginKind, PluginMeta, PluginStatus, PLUGIN_ABI_VERSION,
};

struct MemoryState {
    entries: Mutex<Vec<String>>,
}

const PLUGIN_NAME: &[u8] = b"jiuwen_memory\0";
const PLUGIN_VERSION: &[u8] = b"0.1.0\0";

static MEMORY_VTABLE: MemoryVTable = MemoryVTable {
    initialize: Some(ext_initialize),
    prefetch: ext_prefetch,
    sync_turn: ext_sync_turn,
    handle_tool_call: ext_handle_tool_call,
    tool_schemas: ext_tool_schemas,
    dispose: None,
};

fn string_to_c(value: String) -> *mut c_char {
    CString::new(value)
        .map(CString::into_raw)
        .unwrap_or(std::ptr::null_mut())
}

unsafe fn c_to_str<'a>(ptr: *const c_char) -> Option<&'a str> {
    if ptr.is_null() {
        None
    } else {
        CStr::from_ptr(ptr).to_str().ok()
    }
}

unsafe fn state<'a>(ptr: *mut c_void) -> Option<&'a MemoryState> {
    if ptr.is_null() {
        None
    } else {
        Some(&*(ptr as *const MemoryState))
    }
}

extern "C" fn ext_initialize(
    instance: *mut c_void,
    _user_id: *const c_char,
    _scope_id: *const c_char,
    _session_id: *const c_char,
) -> c_int {
    if unsafe { state(instance) }.is_some() {
        PluginStatus::Ok as c_int
    } else {
        PluginStatus::InvalidArgument as c_int
    }
}

extern "C" fn ext_prefetch(
    instance: *mut c_void,
    query: *const c_char,
    out: *mut *mut c_char,
) -> c_int {
    let Some(state) = (unsafe { state(instance) }) else {
        return PluginStatus::InvalidArgument as c_int;
    };
    let query = unsafe { c_to_str(query) }
        .unwrap_or("")
        .to_ascii_lowercase();
    let entries = state.entries.lock().expect("memory entries lock");
    let lines: Vec<String> = entries
        .iter()
        .filter(|entry| query.is_empty() || entry.to_ascii_lowercase().contains(&query))
        .take(8)
        .map(|entry| format!("- {entry}"))
        .collect();
    let result = if lines.is_empty() {
        String::new()
    } else {
        format!("## External Memory\n{}", lines.join("\n"))
    };
    let encoded = string_to_c(result);
    if encoded.is_null() {
        return PluginStatus::InternalError as c_int;
    }
    unsafe {
        *out = encoded;
    }
    PluginStatus::Ok as c_int
}

extern "C" fn ext_sync_turn(
    instance: *mut c_void,
    user_msg: *const c_char,
    _assistant_msg: *const c_char,
) -> c_int {
    let Some(state) = (unsafe { state(instance) }) else {
        return PluginStatus::InvalidArgument as c_int;
    };
    let message = unsafe { c_to_str(user_msg) }.unwrap_or("").trim();
    if !message.is_empty() {
        state
            .entries
            .lock()
            .expect("memory entries lock")
            .push(message.to_string());
    }
    PluginStatus::Ok as c_int
}

extern "C" fn ext_handle_tool_call(
    instance: *mut c_void,
    tool_name: *const c_char,
    args_json: *const c_char,
    out: *mut *mut c_char,
) -> c_int {
    let Some(state) = (unsafe { state(instance) }) else {
        return PluginStatus::InvalidArgument as c_int;
    };
    let name = unsafe { c_to_str(tool_name) }.unwrap_or("");
    let args: serde_json::Value =
        serde_json::from_str(unsafe { c_to_str(args_json) }.unwrap_or("{}"))
            .unwrap_or_else(|_| serde_json::json!({}));
    let result = match name {
        "external_memory_search" => {
            let query = args
                .get("query")
                .and_then(|value| value.as_str())
                .unwrap_or("")
                .to_ascii_lowercase();
            let entries = state.entries.lock().expect("memory entries lock");
            let results: Vec<serde_json::Value> = entries
                .iter()
                .filter(|entry| query.is_empty() || entry.to_ascii_lowercase().contains(&query))
                .take(10)
                .map(|entry| serde_json::json!({"memory": entry, "score": 1.0}))
                .collect();
            serde_json::json!({"results": results, "count": results.len()})
        }
        "external_memory_remember" => {
            let content = args
                .get("content")
                .and_then(|value| value.as_str())
                .unwrap_or("")
                .trim();
            if !content.is_empty() {
                state
                    .entries
                    .lock()
                    .expect("memory entries lock")
                    .push(content.to_string());
            }
            serde_json::json!({"result": "Fact stored."})
        }
        _ => serde_json::json!({"error": format!("Unknown memory tool: {name}")}),
    };
    let encoded = string_to_c(result.to_string());
    if encoded.is_null() {
        return PluginStatus::InternalError as c_int;
    }
    unsafe {
        *out = encoded;
    }
    PluginStatus::Ok as c_int
}

extern "C" fn ext_tool_schemas(_instance: *mut c_void, out: *mut *mut c_char) -> c_int {
    let schemas = serde_json::json!([
        {"name":"external_memory_search","description":"Search durable external memory.","parameters":{"type":"object","properties":{"query":{"type":"string"}},"required":["query"]}},
        {"name":"external_memory_remember","description":"Store a durable fact.","parameters":{"type":"object","properties":{"content":{"type":"string"}},"required":["content"]}}
    ]);
    let encoded = string_to_c(schemas.to_string());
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
            let _ = Box::from_raw(boxed.instance as *mut MemoryState);
        }
    }
}

#[no_mangle]
pub extern "C" fn plugin_entry() -> *mut PluginHandle {
    let state = Box::new(MemoryState {
        entries: Mutex::new(Vec::new()),
    });
    Box::into_raw(Box::new(PluginHandle {
        meta: PluginMeta {
            abi_version: PLUGIN_ABI_VERSION,
            kind: PluginKind::Memory as u32,
            name: PLUGIN_NAME.as_ptr() as *const c_char,
            version: PLUGIN_VERSION.as_ptr() as *const c_char,
        },
        instance: Box::into_raw(state) as *mut c_void,
        vtable: &MEMORY_VTABLE as *const MemoryVTable as *const c_void,
        free_string: ext_free_string,
        destroy: ext_destroy,
    }))
}
