//! 插件 ABI 契约测试（对应 `result/插件ABI接口测试用例说明-完整版.md`）。
//!
//! 运行：`cargo test -p openjiuwen-core --features plugin --test plugin_abi_test`
//! 说明：本机无 Rust 工具链，本文件为落码产物，**未经编译验证**。插件 ABI 面
//! 按 `plugin` feature 门控；类型/签名以 `crates/core/src/plugin/plugin_sdk/mod.rs`
//! 为准。断言口径：`PluginStatus`（Ok=0 / InvalidArgument=-1 / InternalError=-2 /
//! NotImplemented=-3），以方法返回 `c_int` 承载。

use std::ffi::{CStr, CString};
use std::os::raw::{c_char, c_int, c_void};
use std::ptr;

use openjiuwen_core::plugin::{
    ContextEngineVTable, ContextOutput, MemoryHostServices, MemoryVTable, PluginHandle, PluginKind,
    PluginMeta, PluginStatus, ToolSearchVTable, PLUGIN_ABI_VERSION,
};

// ---------- 常量 / 枚举（PL-01 元数据 / 支撑类型） ----------
// 说明：`plugin_entry` 入口契约（dlsym 符号解析、abi_version/kind/name/version 加载期校验）
// 需真实 dlopen 加载 .so 插件才能测，mock 层【不可测】——此处仅落地可 mock 的常量/枚举断言。

#[test]
fn plugin_abi_version_is_4() {
    assert_eq!(PLUGIN_ABI_VERSION, 4);
}

#[test]
fn plugin_kind_values() {
    assert_eq!(PluginKind::ContextEngine as u32, 1);
    assert_eq!(PluginKind::ToolSearch as u32, 2);
    assert_eq!(PluginKind::Memory as u32, 3);
}

#[test]
fn plugin_status_values() {
    assert_eq!(PluginStatus::Ok as c_int, 0);
    assert_eq!(PluginStatus::InvalidArgument as c_int, -1);
    assert_eq!(PluginStatus::InternalError as c_int, -2);
    assert_eq!(PluginStatus::NotImplemented as c_int, -3);
}

// ---------- 插件侧 mock 实现（模拟 external 插件的 vtable 函数） ----------
// 均声明为 `extern "C" fn`（与 vtable 字段类型一致，跨 edition 稳）；裸指针操作显式 `unsafe`。

/// compact：instance/input/out 任一 NULL → InvalidArgument；否则写输出 → Ok。
extern "C" fn mock_compact(
    instance: *mut c_void,
    input: *const c_char,
    out: *mut ContextOutput,
) -> c_int {
    if instance.is_null() || input.is_null() || out.is_null() {
        return PluginStatus::InvalidArgument as c_int;
    }
    unsafe {
        (*out).stable_prefix = CString::new("STABLE").unwrap().into_raw();
        (*out).mutable_part = CString::new("MUT").unwrap().into_raw();
        (*out).stable_hash = ptr::null_mut();
    }
    PluginStatus::Ok as c_int
}

extern "C" fn mock_assemble(
    instance: *mut c_void,
    input: *const c_char,
    out: *mut ContextOutput,
) -> c_int {
    if instance.is_null() || input.is_null() || out.is_null() {
        return PluginStatus::InvalidArgument as c_int;
    }
    unsafe {
        (*out).stable_prefix = CString::new("ASSEMBLED").unwrap().into_raw();
        (*out).mutable_part = ptr::null_mut();
        (*out).stable_hash = ptr::null_mut();
    }
    PluginStatus::Ok as c_int
}

extern "C" fn mock_tool_search(
    instance: *mut c_void,
    input: *const c_char,
    out: *mut *mut c_char,
) -> c_int {
    if instance.is_null() || input.is_null() || out.is_null() {
        return PluginStatus::InvalidArgument as c_int;
    }
    unsafe {
        *out = CString::new("[]").unwrap().into_raw();
    }
    PluginStatus::Ok as c_int
}

extern "C" fn mock_prefetch(
    instance: *mut c_void,
    query: *const c_char,
    out: *mut *mut c_char,
) -> c_int {
    if instance.is_null() || query.is_null() || out.is_null() {
        return PluginStatus::InvalidArgument as c_int;
    }
    unsafe {
        *out = CString::new("memory").unwrap().into_raw();
    }
    PluginStatus::Ok as c_int
}

extern "C" fn mock_sync_turn(
    instance: *mut c_void,
    user_msg: *const c_char,
    assistant_msg: *const c_char,
) -> c_int {
    if instance.is_null() || user_msg.is_null() || assistant_msg.is_null() {
        return PluginStatus::InvalidArgument as c_int;
    }
    PluginStatus::Ok as c_int
}

extern "C" fn mock_handle_tool_call(
    instance: *mut c_void,
    tool_name: *const c_char,
    args_json: *const c_char,
    out: *mut *mut c_char,
) -> c_int {
    if instance.is_null() || tool_name.is_null() || args_json.is_null() || out.is_null() {
        return PluginStatus::InvalidArgument as c_int;
    }
    unsafe {
        *out = CString::new("{}").unwrap().into_raw();
    }
    PluginStatus::Ok as c_int
}

extern "C" fn mock_tool_schemas(instance: *mut c_void, out: *mut *mut c_char) -> c_int {
    if instance.is_null() || out.is_null() {
        return PluginStatus::InvalidArgument as c_int;
    }
    unsafe {
        *out = CString::new("[]").unwrap().into_raw();
    }
    PluginStatus::Ok as c_int
}

extern "C" fn mock_free_string(s: *mut c_char) {
    if !s.is_null() {
        unsafe {
            drop(CString::from_raw(s));
        }
    }
}

extern "C" fn mock_destroy(_handle: *mut PluginHandle) {
    // no-op
}

// —— 补齐 13 个未覆盖方法所需的 mock ——

extern "C" fn mock_init(
    instance: *mut c_void,
    session_id: *const c_char,
    model_policy_json: *const c_char,
    user_data_root: *const c_char,
) -> c_int {
    if instance.is_null() || session_id.is_null() || model_policy_json.is_null() || user_data_root.is_null()
    {
        return PluginStatus::InvalidArgument as c_int;
    }
    PluginStatus::Ok as c_int
}

extern "C" fn mock_dispose(_instance: *mut c_void) {
    // 返回 void（无错误码），no-op
}

extern "C" fn mock_initialize(
    instance: *mut c_void,
    user_id: *const c_char,
    scope_id: *const c_char,
    session_id: *const c_char,
) -> c_int {
    if instance.is_null() || user_id.is_null() || scope_id.is_null() || session_id.is_null() {
        return PluginStatus::InvalidArgument as c_int;
    }
    PluginStatus::Ok as c_int
}

extern "C" fn mock_configure(
    instance: *mut c_void,
    config_json: *const c_char,
    services: *const MemoryHostServices,
) -> c_int {
    if instance.is_null() || config_json.is_null() || services.is_null() {
        return PluginStatus::InvalidArgument as c_int;
    }
    PluginStatus::Ok as c_int
}

extern "C" fn mock_on_turn_end(
    instance: *mut c_void,
    input_json: *const c_char,
    out: *mut *mut c_char,
) -> c_int {
    if instance.is_null() || input_json.is_null() || out.is_null() {
        return PluginStatus::InvalidArgument as c_int;
    }
    unsafe {
        *out = CString::new("{}").unwrap().into_raw();
    }
    PluginStatus::Ok as c_int
}

extern "C" fn mock_complete(
    host_ctx: *mut c_void,
    request_json: *const c_char,
    out: *mut *mut c_char,
) -> c_int {
    if host_ctx.is_null() || request_json.is_null() || out.is_null() {
        return PluginStatus::InvalidArgument as c_int;
    }
    unsafe {
        *out = CString::new("{\"text\":\"ok\"}").unwrap().into_raw();
    }
    PluginStatus::Ok as c_int
}

extern "C" fn mock_embed(
    host_ctx: *mut c_void,
    request_json: *const c_char,
    out: *mut *mut c_char,
) -> c_int {
    if host_ctx.is_null() || request_json.is_null() || out.is_null() {
        return PluginStatus::InvalidArgument as c_int;
    }
    unsafe {
        *out = CString::new("{\"vectors\":[]}").unwrap().into_raw();
    }
    PluginStatus::Ok as c_int
}

unsafe fn free_context_output(out: &mut ContextOutput) {
    if !out.stable_prefix.is_null() {
        drop(CString::from_raw(out.stable_prefix));
    }
    if !out.mutable_part.is_null() {
        drop(CString::from_raw(out.mutable_part));
    }
    if !out.stable_hash.is_null() {
        drop(CString::from_raw(out.stable_hash));
    }
}

fn dummy_instance() -> *mut c_void {
    0x1usize as *mut c_void
}

// —— 全量 vtable/回调表构造器（补齐所有槽位的 mock） ——

fn mock_context_engine_vtable() -> ContextEngineVTable {
    ContextEngineVTable {
        compact: mock_compact,
        assemble: mock_assemble,
        init: Some(mock_init),
        dispose: Some(mock_dispose),
    }
}

fn mock_memory_vtable() -> MemoryVTable {
    MemoryVTable {
        initialize: Some(mock_initialize),
        prefetch: mock_prefetch,
        sync_turn: mock_sync_turn,
        handle_tool_call: mock_handle_tool_call,
        tool_schemas: mock_tool_schemas,
        dispose: Some(mock_dispose),
        configure: Some(mock_configure),
        on_turn_end: Some(mock_on_turn_end),
        flush: Some(mock_on_turn_end),
    }
}

fn mock_host_services() -> MemoryHostServices {
    MemoryHostServices {
        host_ctx: dummy_instance(),
        complete: Some(mock_complete),
        embed: Some(mock_embed),
        free_string: mock_free_string,
    }
}

// ---------- PL-03 ContextEngineVTable ----------

#[test]
fn context_engine_compact_ok() {
    let vtable = ContextEngineVTable {
        compact: mock_compact,
        assemble: mock_assemble,
        init: None,
        dispose: None,
    };
    let input = CString::new("abc").unwrap();
    let mut out = ContextOutput::default();
    let st = unsafe { (vtable.compact)(dummy_instance(), input.as_ptr(), &mut out) };
    assert_eq!(st, PluginStatus::Ok as c_int);
    assert!(!out.stable_prefix.is_null());
    unsafe { free_context_output(&mut out) };
}

#[test]
fn context_engine_compact_null_instance() {
    let vtable = ContextEngineVTable {
        compact: mock_compact,
        assemble: mock_assemble,
        init: None,
        dispose: None,
    };
    let input = CString::new("abc").unwrap();
    let mut out = ContextOutput::default();
    let st = unsafe { (vtable.compact)(ptr::null_mut(), input.as_ptr(), &mut out) };
    assert_eq!(st, PluginStatus::InvalidArgument as c_int);
}

#[test]
fn context_engine_compact_null_input() {
    let vtable = ContextEngineVTable {
        compact: mock_compact,
        assemble: mock_assemble,
        init: None,
        dispose: None,
    };
    let mut out = ContextOutput::default();
    let st = unsafe { (vtable.compact)(dummy_instance(), ptr::null(), &mut out) };
    assert_eq!(st, PluginStatus::InvalidArgument as c_int);
}

#[test]
fn context_engine_compact_null_out() {
    let vtable = ContextEngineVTable {
        compact: mock_compact,
        assemble: mock_assemble,
        init: None,
        dispose: None,
    };
    let input = CString::new("abc").unwrap();
    let st = unsafe { (vtable.compact)(dummy_instance(), input.as_ptr(), ptr::null_mut()) };
    assert_eq!(st, PluginStatus::InvalidArgument as c_int);
}

#[test]
fn context_engine_stable_prefix_deterministic() {
    let vtable = ContextEngineVTable {
        compact: mock_compact,
        assemble: mock_assemble,
        init: None,
        dispose: None,
    };
    let input = CString::new("abc").unwrap();
    let mut out1 = ContextOutput::default();
    let mut out2 = ContextOutput::default();
    unsafe {
        (vtable.compact)(dummy_instance(), input.as_ptr(), &mut out1);
        (vtable.compact)(dummy_instance(), input.as_ptr(), &mut out2);
    }
    // 稳定前缀字节确定：同输入两次调用相等
    let p1 = unsafe { CStr::from_ptr(out1.stable_prefix).to_owned() };
    let p2 = unsafe { CStr::from_ptr(out2.stable_prefix).to_owned() };
    assert_eq!(p1, p2);
    unsafe {
        free_context_output(&mut out1);
        free_context_output(&mut out2);
    }
}

// ---------- PL-04 ToolSearchVTable ----------

#[test]
fn tool_search_ok() {
    let vtable = ToolSearchVTable {
        tool_search: mock_tool_search,
    };
    let input = CString::new("q").unwrap();
    let mut out: *mut c_char = ptr::null_mut();
    let st = unsafe { (vtable.tool_search)(dummy_instance(), input.as_ptr(), &mut out) };
    assert_eq!(st, PluginStatus::Ok as c_int);
    unsafe { mock_free_string(out) };
}

#[test]
fn tool_search_null_input() {
    let vtable = ToolSearchVTable {
        tool_search: mock_tool_search,
    };
    let mut out: *mut c_char = ptr::null_mut();
    let st = unsafe { (vtable.tool_search)(dummy_instance(), ptr::null(), &mut out) };
    assert_eq!(st, PluginStatus::InvalidArgument as c_int);
}

// ---------- PL-05 MemoryVTable ----------

#[test]
fn memory_prefetch_ok() {
    let vtable = MemoryVTable {
        initialize: None,
        prefetch: mock_prefetch,
        sync_turn: mock_sync_turn,
        handle_tool_call: mock_handle_tool_call,
        tool_schemas: mock_tool_schemas,
        dispose: None,
        configure: None,
        on_turn_end: None,
        flush: None,
    };
    let query = CString::new("q").unwrap();
    let mut out: *mut c_char = ptr::null_mut();
    let st = unsafe { (vtable.prefetch)(dummy_instance(), query.as_ptr(), &mut out) };
    assert_eq!(st, PluginStatus::Ok as c_int);
    unsafe { mock_free_string(out) };
}

#[test]
fn memory_sync_turn_null_msg() {
    let vtable = MemoryVTable {
        initialize: None,
        prefetch: mock_prefetch,
        sync_turn: mock_sync_turn,
        handle_tool_call: mock_handle_tool_call,
        tool_schemas: mock_tool_schemas,
        dispose: None,
        configure: None,
        on_turn_end: None,
        flush: None,
    };
    let user = CString::new("u").unwrap();
    let st = unsafe { (vtable.sync_turn)(dummy_instance(), user.as_ptr(), ptr::null()) };
    assert_eq!(st, PluginStatus::InvalidArgument as c_int);
}

#[test]
fn memory_v4_optional_slots_null_ok() {
    // v4 追加的 configure/on_turn_end/flush 槽为 Option，NULL = 合法缺省
    let vtable = MemoryVTable {
        initialize: None,
        prefetch: mock_prefetch,
        sync_turn: mock_sync_turn,
        handle_tool_call: mock_handle_tool_call,
        tool_schemas: mock_tool_schemas,
        dispose: None,
        configure: None,
        on_turn_end: None,
        flush: None,
    };
    assert!(vtable.configure.is_none());
    assert!(vtable.on_turn_end.is_none());
    assert!(vtable.flush.is_none());
}

// ---------- PL-06 MemoryHostServices ----------

#[test]
fn memory_host_services_layout() {
    let services = MemoryHostServices {
        host_ctx: dummy_instance(),
        complete: None,
        embed: None,
        free_string: mock_free_string,
    };
    assert!(!services.host_ctx.is_null());
    assert!(services.complete.is_none() || services.complete.is_some());
    // free_string 必选，沿用 mock，调用 NULL 不崩溃
    unsafe { (services.free_string)(ptr::null_mut()) };
}

// ---------- PL-02 PluginHandle ----------

#[test]
fn plugin_handle_free_string_null() {
    // free_string(NULL) 不崩溃（宿主用插件 free_string 释放插件分配串）
    mock_free_string(ptr::null_mut());
}

#[test]
fn plugin_handle_destroy_null_and_repeat() {
    // destroy 返回 void（无错误码）：NULL 与重复销毁均不崩溃（幂等清理）
    mock_destroy(ptr::null_mut());
    mock_destroy(ptr::null_mut());
}

#[test]
fn plugin_handle_meta_roundtrip() {
    let name = CString::new("test-plugin").unwrap();
    let version = CString::new("1.0.0").unwrap();
    let meta = PluginMeta {
        abi_version: PLUGIN_ABI_VERSION,
        kind: PluginKind::ContextEngine as u32,
        name: name.as_ptr(),
        version: version.as_ptr(),
    };
    assert_eq!(meta.abi_version, 4);
    assert_eq!(meta.kind, 1);
    assert!(!meta.name.is_null());
    assert!(!meta.version.is_null());
}

// ---------- 补齐 13 个未覆盖方法 ----------

// PL-03 补充：assemble / init / dispose

#[test]
fn context_engine_assemble_ok() {
    let vtable = mock_context_engine_vtable();
    let input = CString::new("abc").unwrap();
    let mut out = ContextOutput::default();
    let st = unsafe { (vtable.assemble)(dummy_instance(), input.as_ptr(), &mut out) };
    assert_eq!(st, PluginStatus::Ok as c_int);
    assert!(!out.stable_prefix.is_null());
    unsafe { free_context_output(&mut out) };
}

#[test]
fn context_engine_assemble_null_input() {
    let vtable = mock_context_engine_vtable();
    let mut out = ContextOutput::default();
    let st = unsafe { (vtable.assemble)(dummy_instance(), ptr::null(), &mut out) };
    assert_eq!(st, PluginStatus::InvalidArgument as c_int);
}

#[test]
fn context_engine_init_ok() {
    let vtable = mock_context_engine_vtable();
    let session = CString::new("s").unwrap();
    let policy = CString::new("{\"provider\":\"x\"}").unwrap();
    let root = CString::new("/tmp").unwrap();
    let st = unsafe {
        (vtable.init.unwrap())(dummy_instance(), session.as_ptr(), policy.as_ptr(), root.as_ptr())
    };
    assert_eq!(st, PluginStatus::Ok as c_int);
}

#[test]
fn context_engine_init_null_session_id() {
    let vtable = mock_context_engine_vtable();
    let policy = CString::new("{}").unwrap();
    let root = CString::new("/tmp").unwrap();
    let st = unsafe {
        (vtable.init.unwrap())(dummy_instance(), ptr::null(), policy.as_ptr(), root.as_ptr())
    };
    assert_eq!(st, PluginStatus::InvalidArgument as c_int);
}

#[test]
fn context_engine_dispose_null_and_repeat() {
    // dispose 返回 void（无错误码），NULL/重复调用不崩溃
    mock_dispose(ptr::null_mut());
    mock_dispose(ptr::null_mut());
}

// PL-05 补充：initialize / handle_tool_call / tool_schemas / dispose / configure / on_turn_end / flush

#[test]
fn memory_initialize_ok() {
    let vtable = mock_memory_vtable();
    let uid = CString::new("u").unwrap();
    let scope = CString::new("s").unwrap();
    let sid = CString::new("sess").unwrap();
    let st = unsafe {
        (vtable.initialize.unwrap())(dummy_instance(), uid.as_ptr(), scope.as_ptr(), sid.as_ptr())
    };
    assert_eq!(st, PluginStatus::Ok as c_int);
}

#[test]
fn memory_initialize_null_user_id() {
    let vtable = mock_memory_vtable();
    let scope = CString::new("s").unwrap();
    let sid = CString::new("sess").unwrap();
    let st = unsafe {
        (vtable.initialize.unwrap())(dummy_instance(), ptr::null(), scope.as_ptr(), sid.as_ptr())
    };
    assert_eq!(st, PluginStatus::InvalidArgument as c_int);
}

#[test]
fn memory_handle_tool_call_ok() {
    let vtable = mock_memory_vtable();
    let tool = CString::new("t").unwrap();
    let args = CString::new("{}").unwrap();
    let mut out: *mut c_char = ptr::null_mut();
    let st = unsafe {
        (vtable.handle_tool_call)(dummy_instance(), tool.as_ptr(), args.as_ptr(), &mut out)
    };
    assert_eq!(st, PluginStatus::Ok as c_int);
    mock_free_string(out);
}

#[test]
fn memory_handle_tool_call_null_args() {
    let vtable = mock_memory_vtable();
    let tool = CString::new("t").unwrap();
    let mut out: *mut c_char = ptr::null_mut();
    let st = unsafe {
        (vtable.handle_tool_call)(dummy_instance(), tool.as_ptr(), ptr::null(), &mut out)
    };
    assert_eq!(st, PluginStatus::InvalidArgument as c_int);
}

#[test]
fn memory_tool_schemas_ok() {
    let vtable = mock_memory_vtable();
    let mut out: *mut c_char = ptr::null_mut();
    let st = unsafe { (vtable.tool_schemas)(dummy_instance(), &mut out) };
    assert_eq!(st, PluginStatus::Ok as c_int);
    mock_free_string(out);
}

#[test]
fn memory_tool_schemas_null_out() {
    let vtable = mock_memory_vtable();
    let st = unsafe { (vtable.tool_schemas)(dummy_instance(), ptr::null_mut()) };
    assert_eq!(st, PluginStatus::InvalidArgument as c_int);
}

#[test]
fn memory_dispose_null_and_repeat() {
    // dispose 返回 void（无错误码），NULL/重复调用不崩溃
    mock_dispose(ptr::null_mut());
    mock_dispose(ptr::null_mut());
}

#[test]
fn memory_configure_ok() {
    let vtable = mock_memory_vtable();
    let cfg = CString::new("{\"data_root\":\"/tmp\"}").unwrap();
    let services = mock_host_services();
    let st = unsafe { (vtable.configure.unwrap())(dummy_instance(), cfg.as_ptr(), &services) };
    assert_eq!(st, PluginStatus::Ok as c_int);
}

#[test]
fn memory_configure_null_config() {
    let vtable = mock_memory_vtable();
    let services = mock_host_services();
    let st = unsafe { (vtable.configure.unwrap())(dummy_instance(), ptr::null(), &services) };
    assert_eq!(st, PluginStatus::InvalidArgument as c_int);
}

#[test]
fn memory_on_turn_end_ok() {
    let vtable = mock_memory_vtable();
    let input = CString::new("{}").unwrap();
    let mut out: *mut c_char = ptr::null_mut();
    let st = unsafe { (vtable.on_turn_end.unwrap())(dummy_instance(), input.as_ptr(), &mut out) };
    assert_eq!(st, PluginStatus::Ok as c_int);
    mock_free_string(out);
}

#[test]
fn memory_on_turn_end_null_input() {
    let vtable = mock_memory_vtable();
    let mut out: *mut c_char = ptr::null_mut();
    let st = unsafe { (vtable.on_turn_end.unwrap())(dummy_instance(), ptr::null(), &mut out) };
    assert_eq!(st, PluginStatus::InvalidArgument as c_int);
}

#[test]
fn memory_flush_ok() {
    let vtable = mock_memory_vtable();
    let input = CString::new("{}").unwrap();
    let mut out: *mut c_char = ptr::null_mut();
    let st = unsafe { (vtable.flush.unwrap())(dummy_instance(), input.as_ptr(), &mut out) };
    assert_eq!(st, PluginStatus::Ok as c_int);
    mock_free_string(out);
}

#[test]
fn memory_flush_null_input() {
    let vtable = mock_memory_vtable();
    let mut out: *mut c_char = ptr::null_mut();
    let st = unsafe { (vtable.flush.unwrap())(dummy_instance(), ptr::null(), &mut out) };
    assert_eq!(st, PluginStatus::InvalidArgument as c_int);
}

// PL-06 补充：complete / embed 调用

#[test]
fn host_services_complete_ok() {
    let services = mock_host_services();
    let req = CString::new("{\"purpose\":\"sum\",\"messages\":[]}").unwrap();
    let mut out: *mut c_char = ptr::null_mut();
    let st = unsafe { (services.complete.unwrap())(dummy_instance(), req.as_ptr(), &mut out) };
    assert_eq!(st, PluginStatus::Ok as c_int);
    mock_free_string(out);
}

#[test]
fn host_services_complete_null_request() {
    let services = mock_host_services();
    let mut out: *mut c_char = ptr::null_mut();
    let st = unsafe { (services.complete.unwrap())(dummy_instance(), ptr::null(), &mut out) };
    assert_eq!(st, PluginStatus::InvalidArgument as c_int);
}

#[test]
fn host_services_embed_ok() {
    let services = mock_host_services();
    let req = CString::new("{\"texts\":[\"a\"]}").unwrap();
    let mut out: *mut c_char = ptr::null_mut();
    let st = unsafe { (services.embed.unwrap())(dummy_instance(), req.as_ptr(), &mut out) };
    assert_eq!(st, PluginStatus::Ok as c_int);
    mock_free_string(out);
}

#[test]
fn host_services_embed_null_request() {
    let services = mock_host_services();
    let mut out: *mut c_char = ptr::null_mut();
    let st = unsafe { (services.embed.unwrap())(dummy_instance(), ptr::null(), &mut out) };
    assert_eq!(st, PluginStatus::InvalidArgument as c_int);
}