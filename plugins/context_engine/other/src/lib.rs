//! External context-engine 插件（cdylib 模板，ABI v3）。
//!
//! # 本文件 ≈ Java 插件模块（独立 jar + ClassLoader 加载）
//!
//! | 本文件（Rust dylib） | Java |
//! |---|---|
//! | `plugin_entry()` | `JiuwenContextEngineFactory.create(context)` |
//! | `EngineState` | 插件实现类的 private 字段 |
//! | `CONTEXT_ENGINE_VTABLE` | `implements ContextEnginePlugin` |
//! | `ext_compact` / `ext_assemble` | interface 方法 |
//! | `ext_init` | `@PostConstruct` / init hook（ABI v3） |
//! | `ext_free_string` | （无，GC 回收 String） |
//! | `ext_destroy` | `close()` |
//! | `Box::into_raw` | `new PluginImpl(...)` 交给宿主持有 |
//! | `#[no_mangle] pub extern "C"` | JNI 导出 / 固定 factory 入口 |

use std::ffi::{CStr, CString};
use std::os::raw::{c_char, c_int, c_void};

use openjiuwen_core::plugin::plugin_sdk::{
    ContextEngineVTable, ContextOutput, ModelPolicySnapshot, PluginHandle, PluginKind, PluginMeta,
    PluginStatus, PLUGIN_ABI_VERSION,
};

/// 每实例状态 — 对应 `PluginHandle.instance` 指向的对象。
///
/// [Java 类比] 插件实现类里的 session 相关字段。
struct EngineState {
    session_id: String,
}

impl EngineState {
    fn new() -> Self {
        Self {
            session_id: String::new(),
        }
    }

    fn init(&mut self, session_id: &str, model_policy_json: &str, _user_data_root: &str) -> bool {
        let _policy: ModelPolicySnapshot = match serde_json::from_str(model_policy_json) {
            Ok(value) => value,
            Err(_) => return false,
        };
        self.session_id = session_id.to_string();
        true
    }
}

const PLUGIN_NAME: &[u8] = b"other\0";
const PLUGIN_VERSION: &[u8] = b"0.1.0\0";

/// 静态 vtable — 生命周期贯穿 dylib 存活期。
/// [Java 类比] interface 方法表（JVM 自动生成）
static CONTEXT_ENGINE_VTABLE: ContextEngineVTable = ContextEngineVTable {
    compact: ext_compact,
    assemble: ext_assemble,
    init: Some(ext_init),
    dispose: None,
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

fn fill_output(out: *mut ContextOutput, prefix: &'static str, payload: String) -> c_int {
    if out.is_null() {
        return PluginStatus::InvalidArgument as c_int;
    }
    unsafe {
        *out = ContextOutput::default();
    }
    let stable = string_to_c(prefix.to_string());
    let mutable = string_to_c(payload);
    if stable.is_null() || mutable.is_null() {
        return PluginStatus::InternalError as c_int;
    }
    unsafe {
        (*out).stable_prefix = stable;
        (*out).mutable_part = mutable;
    }
    PluginStatus::Ok as c_int
}

extern "C" fn ext_compact(_instance: *mut c_void, input: *const c_char, out: *mut ContextOutput) -> c_int {
    let Some(input_str) = (unsafe { c_to_str(input) }) else {
        return PluginStatus::InvalidArgument as c_int;
    };
    fill_output(out, "[openjiuwen/compact v1] ", input_str.to_string())
}

extern "C" fn ext_assemble(_instance: *mut c_void, input: *const c_char, out: *mut ContextOutput) -> c_int {
    let Some(input_str) = (unsafe { c_to_str(input) }) else {
        return PluginStatus::InvalidArgument as c_int;
    };
    fill_output(out, "[openjiuwen/assemble v1] ", input_str.to_string())
}

extern "C" fn ext_init(
    instance: *mut c_void,
    session_id: *const c_char,
    model_policy_json: *const c_char,
    user_data_root: *const c_char,
) -> c_int {
    if instance.is_null() {
        return PluginStatus::InvalidArgument as c_int;
    }
    // 裸指针 cast 回 Rust 对象 — [Java 类比] `(MyPlugin) plugin` 强转
    let state = unsafe { &mut *(instance as *mut EngineState) };
    if !state.init(
        unsafe { c_to_str(session_id) }.unwrap_or(""),
        unsafe { c_to_str(model_policy_json) }.unwrap_or(""),
        unsafe { c_to_str(user_data_root) }.unwrap_or(""),
    ) {
        return PluginStatus::InternalError as c_int;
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
            let _ = Box::from_raw(boxed.instance as *mut EngineState);
        }
    }
}

/// 唯一导出入口 — 宿主通过 dlsym("plugin_entry") 调用。
#[no_mangle]
pub extern "C" fn plugin_entry() -> *mut PluginHandle {
    let state = Box::new(EngineState::new());
    let handle = Box::new(PluginHandle {
        meta: PluginMeta {
            abi_version: PLUGIN_ABI_VERSION,
            kind: PluginKind::ContextEngine as u32,
            name: PLUGIN_NAME.as_ptr() as *const c_char,
            version: PLUGIN_VERSION.as_ptr() as *const c_char,
        },
        instance: Box::into_raw(state) as *mut c_void,
        vtable: &CONTEXT_ENGINE_VTABLE as *const ContextEngineVTable as *const c_void,
        free_string: ext_free_string,
        destroy: ext_destroy,
    });
    Box::into_raw(handle)
}
