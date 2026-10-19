//! openjiuwen-napi — NAPI bindings for openjiuwen-core (HarmonyOS / ArkTS).
//!
//! This crate exposes the Rust core library as a HarmonyOS native module
//! loadable from ArkTS via `import jiuwen from 'libjiuwenrust_napi.so'`.
//!
//! # Design
//!
//! Mirrors the `openjiuwen-jni` crate's architecture (global tokio runtime +
//! agent registry + JSON-over-boundary + callback bridge), but for the
//! HarmonyOS NAPI surface instead of the JVM JNI surface. See
//! `openspec/changes/ohos-napi-bindings/design.md`.
//!
//! NAPI symbols are declared via hand-written `extern "C"` FFI and linked
//! against `libace_napi.z.so` (the OHOS Node-API-compatible runtime). We do
//! NOT use napi-rs/napi-sys: napi-rs has no official `*-linux-ohos` support
//! (napi-rs issue #1779). This mirrors the jni crate's "low-level binding +
//! hand-written register" approach (cf. `crates/openjiuwen-jni/src/lib.rs:60`
//! `JNI_OnLoad`).
//!
//! # Surface
//!
//! The crate registers one flat set of free functions on the `jiuwenrust_napi`
//! module (see `module_registration::module_init`). Naming follows
//! 《openjiuwen-napi 接口规范》: `<域前缀><动词><名词>`, 域前缀 = core 模块全名
//! (禁简写), 协议 = 位置化入参 + JSON 字符串返回, 错误码分核心域(透传)与
//! FFI 边界(自持)两类。`index.d.ts` / `sdk/.../Index.ets` 与本文件的注册名
//! 三者必须逐名一致。
//!
//! (History: the original M1 toolchain spike exposed a single
//! `add(i32, i32) -> i32`; it was deleted in B01 — the interface-normalization
//! batch — because a bare unprefixed name violates spec §2-2.)

// ============================================================
// FFI declarations — hand-mirrored from
//   native/sysroot/usr/include/{node_api.h, napi/native_api.h, js_native_api_types.h}
// Signature-for-signature. Link target: libace_napi.z.so
// ============================================================
//
// Names mirror the C headers verbatim (lower_snake / lowercase) so a header
// diff stays a 1:1 visual match — silence the non_camel_case / non_snake_case
// lints on the FFI surface rather than renaming away from the spec.

#![allow(non_camel_case_types, non_snake_case)]

// ============================================================
// 模块声明——**按刀分组，一刀一文件**（§15.4；`napi_registry` 于 NB5 拆成两半）。
//
// 底座（`base`，8 个，恒在、无 cfg，§16.2）：helpers / error_codes / log /
// common / cleanup / sysop / tools / context_engine——core 的 `l0` 就给得起它们，
// 故任何档位都有；底座文件体内也不得出现任何 `#[cfg(feature …)]`（唯一例外是
// `napi_cleanup.rs` 逐刀 cfg 的 15 行 `clear_*`，§15.3）。
//
// 其余每个文件随它所属的刀门控：窄档（`l0`/`l1`/`l2`）只编它能命名的那些文件，
// `full` 与默认档编全部。**漏挂一处的症状在 host 上完全看不出来**——`module_init`
// 整体是 `#[cfg(target_env = "ohos")]`，注册点漏挂既不报错也不警告（只是照旧编译、
// 照旧注册）。故由门禁 `arch_napi_naming.rs::knife_modules_are_gated_by_their_knife`
// 逐刀核对「mod 声明 / 注册点 / 清理点」三处（§15.1–15.3），配 `PENDING_KNIVES`
// 双向判（未落刀的刀三处都不许挂、已落刀的三处全挂），中间批次据此保持全绿。
// ============================================================

// ── base（底座 8 个） ───────────────────────────────────────
mod napi_helpers;
mod napi_error_codes;
mod napi_log;
mod napi_common;
mod napi_cleanup;
mod napi_sysop;
mod napi_tools;
mod napi_context_engine;

// ── react_agent ─────────────────────────────────────────────
// `napi_agent_stream` / `napi_callback_tool` 同属这把刀：它们的注册是 agent 域
// 块内的两行 `props.push`（§15.5），故与块头一起 cfg。
#[cfg(feature = "react_agent")]
mod napi_registry_react;
#[cfg(feature = "react_agent")]
mod napi_react_agent;
#[cfg(feature = "react_agent")]
mod napi_agent_stream;
#[cfg(feature = "react_agent")]
mod napi_callback_tool;

// ── controller_agent ────────────────────────────────────────
#[cfg(feature = "controller_agent")]
mod napi_registry_controller;
#[cfg(feature = "controller_agent")]
mod napi_controller_agent;

// ── models ──────────────────────────────────────────────────
#[cfg(feature = "models")]
mod napi_model;
#[cfg(feature = "models")]
mod napi_custom_model;

// ── tools ───────────────────────────────────────────────────
#[cfg(feature = "tools")]
mod napi_mcp;

// ── store ───────────────────────────────────────────────────
#[cfg(feature = "store")]
mod napi_store;

// ── plugin ──────────────────────────────────────────────────
#[cfg(feature = "plugin")]
mod napi_plugin;

// ── memory ──────────────────────────────────────────────────
#[cfg(feature = "memory")]
mod napi_memory;

// ── workflow ────────────────────────────────────────────────
#[cfg(feature = "workflow")]
mod napi_workflow;

// ── runner ──────────────────────────────────────────────────
// `napi_runner` 引用 react / controller 两刀的模块（两个注册表 + `napi_callback_tool`），
// 故它必须与它们同批门控——否则窄档里「runner 在、reAct 不在」直接编不过（NB5 实测）。
#[cfg(feature = "runner")]
mod napi_runner;

// ── a2a_client ──────────────────────────────────────────────
#[cfg(feature = "a2a_client")]
mod napi_a2a_client;

// ── a2a_server ──────────────────────────────────────────────
#[cfg(feature = "a2a_server")]
mod napi_a2a_server;

// ── duplex_agent（含 session / remote_agent_access 两个子面） ──
// 同 runner 的道理：`napi_duplex_agent` 用 react 侧的 `parse_tool_card`。
#[cfg(feature = "duplex_agent")]
mod napi_duplex_agent;
#[cfg(feature = "duplex_agent")]
mod napi_duplex_agent_interaction;
#[cfg(feature = "duplex_agent")]
mod napi_session;
#[cfg(feature = "duplex_agent")]
mod napi_remote_agent_access;

// ── multi_agent ─────────────────────────────────────────────
#[cfg(feature = "multi_agent")]
mod napi_multi_agent;

// ============================================================
// Global tokio runtime for running async agent operations.
// ArkTS callers expect synchronous return, so every NAPI method that drives
// a core async fn (`invoke`/`stream`) `block_on`s against this runtime.
// Mirrors `crates/openjiuwen-jni/src/lib.rs:55-58` (TOKIO_RUNTIME) exactly.
// `pub` so `napi_react_agent::invoke_cb` can reach it via `crate::TOKIO_RUNTIME`.
// ============================================================
lazy_static::lazy_static! {
    pub static ref TOKIO_RUNTIME: tokio::runtime::Runtime =
        tokio::runtime::Runtime::new().expect("Failed to create tokio runtime");
}

use std::os::raw::{c_char, c_int, c_uint, c_void};

/// Opaque NAPI environment handle (the ArkTS VM context for the current call).
pub enum napi_env__ {}
pub type napi_env = *mut napi_env__;

/// Opaque NAPI value handle (an ArkTS value handed across the boundary).
pub enum napi_value__ {}
pub type napi_value = *mut napi_value__;

/// Opaque callback-info handle (carries argv/this/data for a native callback).
pub enum napi_callback_info__ {}
pub type napi_callback_info = *mut napi_callback_info__;

/// Opaque persistent-reference handle (`napi_create_reference` out-param).
/// A `napi_ref` keeps an ArkTS value alive across calls without a live
/// `napi_env` — used by `NapiCallbackTool`/`NapiStreamCallback` to hold the
/// ArkTS callback function after the creating call returns.
/// Mirrors `typedef struct napi_ref__* napi_ref;` (js_native_api_types.h).
pub enum napi_ref__ {}
pub type napi_ref = *mut napi_ref__;

/// Opaque thread-safe function handle (`napi_create_threadsafe_function`
/// out-param). The ONLY cross-thread channel into the ArkTS main thread —
/// native worker threads cannot `napi_call_function` an ArkTS fn directly.
/// Mirrors `typedef struct napi_threadsafe_function__* napi_threadsafe_function;`
/// (node_api_types.h:10).
pub enum napi_threadsafe_function__ {}
pub type napi_threadsafe_function = *mut napi_threadsafe_function__;

/// A safe owning handle around a raw `napi_threadsafe_function`.
///
/// The tsfn pointer is a handle to a reference-counted object that is
/// *designed* to be used from any thread (Node-API's spec for tsfn: "a
/// thread-safe function ... may be called from any thread"). The raw pointer
/// is not `Send`/`Sync` (a bare `*mut` never is), but the value it points to
/// is — that's the whole point of tsfn. So we wrap it in a newtype and assert
/// `Send + Sync`, which is correct for a `napi_threadsafe_function`: the
/// underlying object refcounts its own lifetime, and a release on any thread
/// is legal.
///
/// Used by `napi_agent_stream`/`napi_callback_tool` so the handle can move across
/// the tokio worker / ArkTS-main-thread boundary.
#[cfg_attr(not(target_env = "ohos"), allow(dead_code))]
#[derive(Copy, Clone)]
pub struct NapiThreadsafeFunction(pub napi_threadsafe_function);

// SAFETY: a `napi_threadsafe_function` is reference-counted by the NAPI runtime
// and may be called/released from any thread. Moving the raw handle between
// threads is exactly the design intent. The `Send`/`Sync` impls are therefore
// sound for the wrapped handle.
unsafe impl Send for NapiThreadsafeFunction {}
unsafe impl Sync for NapiThreadsafeFunction {}

/// Thread-safe-function call mode. Mirrors `napi_threadsafe_function_call_mode`
/// (node_api_types.h:19-22). `nonblocking` returns `napi_queue_full` if the
/// queue is full (caller can retry); `blocking` waits for space.
#[repr(C)]
#[derive(PartialEq, Eq, Copy, Clone)]
#[allow(non_camel_case_types)]
pub enum napi_threadsafe_function_call_mode {
    nonblocking = 0,
    blocking = 1,
}

/// Thread-safe-function release mode. Mirrors
/// `napi_threadsafe_function_release_mode` (node_api_types.h:14-17).
/// `release` says "no more calls from this thread"; `abort` discards the
/// queue and cancels pending items. Only meaningful with initial_thread_count.
#[repr(C)]
#[derive(PartialEq, Eq, Copy, Clone)]
#[allow(non_camel_case_types)]
pub enum napi_threadsafe_function_release_mode {
    release = 0,
    abort = 1,
}

/// The `call_js_cb` invoked by the tsfn machinery on the ArkTS main thread:
/// it receives the (already-extracted) `js_callback`, the `context` set at
/// `napi_create_threadsafe_function`, and the `data` pointer handed to
/// `napi_call_threadsafe_function`. Mirrors
/// `typedef void (*napi_threadsafe_function_call_js)(napi_env, napi_value,
/// void*, void*)` (node_api_types.h:31-34).
pub type napi_threadsafe_function_call_js =
    unsafe extern "C" fn(env: napi_env, js_callback: napi_value, context: *mut c_void, data: *mut c_void);

/// Finalize callback invoked when a resource is GC'd / the env closes.
/// Mirrors `typedef void (*napi_finalize)(napi_env, void*, void*)`
/// (js_native_api_types.h:110-113). Used as the tsfn `thread_finalize_cb`.
pub type napi_finalize =
    unsafe extern "C" fn(env: napi_env, finalize_data: *mut c_void, finalize_hint: *mut c_void);

/// Result status of every NAPI call. Mirrors `js_native_api_types.h` enum
/// `napi_status` (`napi_ok = 0`, …). We only need the head of the enum.
#[repr(C)]
#[derive(PartialEq, Eq, Copy, Clone)]
#[allow(non_camel_case_types)]
pub enum napi_status {
    ok = 0,
    invalid_arg = 1,
    object_expected = 2,
    string_expected = 3,
    name_expected = 4,
    function_expected = 5,
    number_expected = 6,
    boolean_expected = 7,
    array_expected = 8,
    generic_failure = 9,
    pending_exception = 10,
    cancelled = 11,
    // …tail omitted — unused by M1.
}

/// Native callback type — the C signature ArkTS calls into for a registered
/// function. Mirrors `typedef napi_value (*napi_callback)(...)` in node_api.h.
pub type napi_callback =
    unsafe extern "C" fn(env: napi_env, info: napi_callback_info) -> napi_value;

/// Module registration callback type. Mirrors `napi_addon_register_func`.
pub type napi_addon_register_func =
    unsafe extern "C" fn(env: napi_env, exports: napi_value) -> napi_value;

/// Property attributes bitmask. Mirrors `napi_property_attributes` in
/// js_native_api_types.h. `napi_default = 0` (writable | enumerable |
/// configurable). M1 only uses `napi_default`, so the other bits are elided.
pub type napi_property_attributes = c_int;

/// Property descriptor. Mirrors `struct napi_property_descriptor` field-for-
/// field (utf8name / name / method / getter / setter / value / attributes /
/// data). Used to batch-define named properties on the exports object — the
/// path the OHOS CNapi template and the qwen-audio reference both take
/// (`napi_define_properties` + a `{ "name", nullptr, Cb, ..., napi_default,
/// nullptr }` array), more battle-tested on OHOS than per-property
/// `napi_set_named_property`.
#[repr(C)]
pub struct napi_property_descriptor {
    pub utf8name: *const c_char,
    pub name: napi_value,
    pub method: Option<napi_callback>,
    pub getter: Option<napi_callback>,
    pub setter: Option<napi_callback>,
    pub value: napi_value,
    pub attributes: napi_property_attributes,
    pub data: *mut c_void,
}

/// Native module descriptor. Mirrors `struct napi_module` in node_api.h
/// field-for-field (version / flags / filename / register / modname / priv /
/// reserved[4]).
#[repr(C)]
pub struct napi_module {
    pub nm_version: c_int,
    pub nm_flags: u32,
    pub nm_filename: *const c_char,
    pub nm_register_func: napi_addon_register_func,
    pub nm_modname: *const c_char,
    pub nm_priv: *mut c_void,
    pub reserved: [*mut c_void; 4],
}

extern "C" {
    // node_api.h
    pub fn napi_module_register(mod_: *mut napi_module);

    // napi/native_api.h
    pub fn napi_create_function(
        env: napi_env,
        utf8name: *const c_char,
        length: usize,
        cb: napi_callback,
        data: *mut c_void,
        result: *mut napi_value,
    ) -> napi_status;
    pub fn napi_get_cb_info(
        env: napi_env,
        cbinfo: napi_callback_info,
        argc: *mut usize,
        argv: *mut napi_value,
        this_arg: *mut napi_value,
        data: *mut *mut c_void,
    ) -> napi_status;
    pub fn napi_create_int32(env: napi_env, value: i32, result: *mut napi_value) -> napi_status;
    pub fn napi_get_value_int32(env: napi_env, value: napi_value, result: *mut i32) -> napi_status;
    /// Read an i64 from an ArkTS number (M4 sysop handle / model ints).
    pub fn napi_get_value_int64(env: napi_env, value: napi_value, result: *mut i64) -> napi_status;
    /// Create an ArkTS number from an i64.
    pub fn napi_create_int64(env: napi_env, value: i64, result: *mut napi_value) -> napi_status;
    /// Read a boolean from an ArkTS bool.
    pub fn napi_get_value_bool(env: napi_env, value: napi_value, result: *mut bool) -> napi_status;
    /// Read an f64 from an ArkTS number. Used by M4 a2a client for the `timeout`
    /// arg (a float in the jni signature `jfloat`, crossed as a double here).
    pub fn napi_get_value_double(env: napi_env, value: napi_value, result: *mut f64) -> napi_status;

    /// Register an env-teardown cleanup hook (M5 / 7.4). The runtime calls
    /// `fun(arg)` once when the `napi_env` is destroyed — the sanctioned place
    /// to release the global registries (agents / contexts / mcp / a2a clients)
    /// so their underlying transports don't outlive the VM. Mirrors
    /// `napi_add_env_cleanup_hook` (native_api.h:199, @since 11). Used by
    /// `napi_cleanup::register_env_cleanup_hook`.
    pub fn napi_add_env_cleanup_hook(
        env: napi_env,
        fun: Option<unsafe extern "C" fn(arg: *mut c_void)>,
        arg: *mut c_void,
    ) -> napi_status;
    /// Read a UTF-8 string value into a buffer. Two-pass: pass `buf=null,
    /// bufsize=0` to query the byte length (incl. NUL) via `result`; then
    /// allocate and pass `bufsize=len`, get bytes-written (excl. NUL) in
    /// `result`. M2 uses this in `napi_helpers::extract_string`.
    pub fn napi_get_value_string_utf8(
        env: napi_env,
        value: napi_value,
        buf: *mut c_char,
        bufsize: usize,
        result: *mut usize,
    ) -> napi_status;
    pub fn napi_get_undefined(env: napi_env, result: *mut napi_value) -> napi_status;
    /// `napi_is_promise(env, value, bool* is_promise)` — used by the callback
    /// tool to accept ArkTS callbacks that return a `Promise<string>`.
    pub fn napi_is_promise(
        env: napi_env,
        value: napi_value,
        is_promise: *mut bool,
    ) -> napi_status;
    /// `napi_get_named_property(env, object, utf8name, napi_value* result)` —
    /// used to read `promise.then` before attaching the settlement handlers.
    pub fn napi_get_named_property(
        env: napi_env,
        object: napi_value,
        utf8name: *const c_char,
        result: *mut napi_value,
    ) -> napi_status;
    pub fn napi_set_named_property(
        env: napi_env,
        object: napi_value,
        utf8name: *const c_char,
        value: napi_value,
    ) -> napi_status;
    pub fn napi_define_properties(
        env: napi_env,
        object: napi_value,
        count: usize,
        descriptors: *const napi_property_descriptor,
    ) -> napi_status;
    pub fn napi_create_string_utf8(
        env: napi_env,
        str_: *const c_char,
        length: usize,
        result: *mut napi_value,
    ) -> napi_status;

    // ---- M3: thread-safe function (tsfn) + persistent reference + call-back
    // into ArkTS from a native worker thread. All signatures mirror
    // {node_api.h, node_api_types.h, js_native_api.h}.

    /// Create a persistent reference to an ArkTS value. The ref keeps the value
    /// alive independent of the current call frame — the tsfn `call_js_cb` may
    /// need the callback fn after the creating `env`/`napi_value` is gone.
    pub fn napi_create_reference(
        env: napi_env,
        value: napi_value,
        initial_refcount: u32,
        result: *mut napi_ref,
    ) -> napi_status;
    /// Delete a persistent reference (release the held value). Called when the
    /// tool/stream callback is torn down — otherwise the ArkTS fn leaks.
    pub fn napi_delete_reference(env: napi_env, ref_: napi_ref) -> napi_status;

    /// Get the global object (passed as `recv` to `napi_call_function` — the
    /// `this` the ArkTS callback sees; use global, not the module exports).
    pub fn napi_get_global(env: napi_env, result: *mut napi_value) -> napi_status;

    /// Call an ArkTS function from the ArkTS main thread. `recv` is the `this`
    /// for the call, `func` the function value. M3's tsfn `call_js_cb` uses
    /// this to invoke the ArkTS `onChunk(type, payload)` / tool callback.
    pub fn napi_call_function(
        env: napi_env,
        recv: napi_value,
        func: napi_value,
        argc: usize,
        argv: *const napi_value,
        result: *mut napi_value,
    ) -> napi_status;

    /// Wrap an ArkTS function as a thread-safe function. After this, ANY
    /// thread may `napi_call_threadsafe_function` to schedule a call to the
    /// ArkTS fn (which runs on the main thread via `call_js_cb`). This is the
    /// ONLY legal cross-thread call path into ArkTS.
    ///
    /// `max_queue_size` bounds the pending queue (0 = unlimited); data flowing
    /// into the tsfn is opaque `void*` — for one call-site payloads we pass a
    /// heap `StreamChunk`/`ToolInvoke` box and free it in `call_js_cb` (or a
    /// finalize hook) to avoid a leak on the abandoned-queue path.
    pub fn napi_create_threadsafe_function(
        env: napi_env,
        func: napi_value,
        async_resource: napi_value,
        async_resource_name: napi_value,
        max_queue_size: usize,
        initial_thread_count: usize,
        thread_finalize_data: *mut c_void,
        thread_finalize_cb: Option<napi_finalize>,
        context: *mut c_void,
        call_js_cb: napi_threadsafe_function_call_js,
        result: *mut napi_threadsafe_function,
    ) -> napi_status;

    /// Schedule a call to the tsfn's ArkTS fn. `data` is handed to `call_js_cb`
    /// on the main thread. `nonblocking` returns `napi_queue_full` if the (bounded)
    /// queue is full; `blocking` waits. Streaming chunks use nonblocking (drop on
    /// full is acceptable — a slow ArkTS consumer stalls the loop's emission).
    pub fn napi_call_threadsafe_function(
        func: napi_threadsafe_function,
        data: *mut c_void,
        is_blocking: napi_threadsafe_function_call_mode,
    ) -> napi_status;

    /// Release the tsfn. `release` = "no more calls from this thread" (queue
    /// drains then finalize); `abort` = discard the queue immediately. Must be
    /// called once per thread that called `initial_thread_count` at create —
    /// for single-shot stream/tool tsfns, release once on a worker (e.g.
    /// `tokio::task::block_in_place` on the drain side) after the loop ends.
    pub fn napi_release_threadsafe_function(
        func: napi_threadsafe_function,
        mode: napi_threadsafe_function_release_mode,
    ) -> napi_status;

    // hilog/log.h — native logging to the same buffer `hdc hilog` reads, so
    // M1 trace lands in the device log without a separate channel. Link target
    // is libhilog_ndk.z.so (sysroot). Used only in the ohos-gated module_registration.
    pub fn OH_LOG_Print(
        type_: c_int,
        level: c_int,
        domain: c_uint,
        tag: *const c_char,
        fmt: *const c_char,
        ...
    ) -> c_int;
}

// Link directives. On OHOS the NAPI runtime (`libace_napi.z.so`) and the hilog
// NDK (`libhilog_ndk.z.so`) are NOT auto-loaded into an app's namespace by
// the dynamic linker — a .so that only *declares* their symbols as `extern
// "C"` (UND) compiles, but at dlopen time the `.init_array` constructor calls
// `napi_module_register`/`OH_LOG_Print` through unresolved symbols, so module
// registration silently no-ops and ArkTS sees an empty exports object
// ("module 'X' does not provide an export name 'add'").
//
// `#[link(name = "ace_napi.z")]` tells rustc to pass `-lace_napi.z` to the
// linker, which emits a `DT_NEEDED libace_napi.z.so` entry — at dlopen the
// linker then resolves the NAPI symbols from that dep. The OHOS .so naming is
// `lib<name>.z.so`, so `name="ace_napi.z"` → `libace_napi.z.so` (matches).
// This mirrors the CNapi CMake template's `target_link_libraries(... libace_napi.z.so)`.
//
// Both attributes are inert on a non-ohos host build (the whole module_registration is
// gated), and on host these extern blocks are decl-only with no link demand
// anyway — but to keep host builds from emitting a `-lace_napi.z` the linker
// can't satisfy, the attributes are attached to *all-target* extern blocks yet
// only the ohos-gated code references the symbols. Rust resolves `#[link]`
// lazily for `extern` blocks whose symbols are unreferenced, so host builds
// (empty lib) incur no link demand.
#[cfg(target_env = "ohos")]
#[link(name = "ace_napi.z", kind = "dylib")]
extern "C" {}

#[cfg(target_env = "ohos")]
#[link(name = "hilog_ndk.z", kind = "dylib")]
extern "C" {}

// NOTE: no hilog trace calls in the module-init surface. An earlier draft called
// `OH_LOG_Print` from the `.init_array` constructor — that segfaults because
// the constructor runs at dlopen time before the app's hilog channel is
// attached. Calling it from `module_init` also crashed (the OHOS
// NAPI module init path is stricter than a typical app about what's callable
// there). The qwen-audio reference's `napi_init.cpp` ships zero hilog calls,
// and it runs fine — so we follow that: trace-free M1. `OH_LOG_Print` stays
// declared + linked (matches the reference's CMake link list) for M2+ where a
// later, non-init call site is safe to log from.

/// Sentinel for "string is null-terminated"; mirror of node-api `NAPI_AUTO_LENGTH`.
/// Defined here (not pulled from a header) since the headers `#define` it and
/// we hand-write FFI. Value is `usize::MAX` (node-api convention).
#[allow(dead_code)] // used only in the ohos-gated module_registration
const NAPI_AUTO_LENGTH: usize = !0;

// ============================================================
// NAPI module registration (module_init + MODULE static)
// ============================================================
//
// The whole call path (module_init -> MODULE -> register_module) is
// gated to `target_env = "ohos"`: it references NAPI symbols that live only in
// `libace_napi.z.so` (absent on a Windows host). A host build (`cargo check`
// / `cargo test`) therefore emits an *empty* lib — the FFI type/decl block above
// is decl-only and emits no link demand — so host tests link cleanly. The OHOS
// cross-compile (which links the sysroot where libace_napi.z.so lives) compiles
// this whole block and produces the real .so.
#[cfg(target_env = "ohos")]
mod module_registration {
#![allow(dead_code)]

use super::*;

/// Module init: called by the NAPI runtime on `import`. Defines the module's
/// methods on the exports object via `napi_define_properties` — the batch
/// path the OHOS CNapi template and the qwen-audio reference both use (more
/// battle-tested on OHOS than per-property `napi_set_named_property`, though
/// both are spec-legal). Written by hand (no `NAPI_MODULE` macro) so the
/// `napi_module` static + constructor stay explicit and auditable.
///
/// Agent surface: `agentCreate`, `agentConfigure`, `agentInvoke`, `agentGetCard`,
/// `agentDestroy`, `agentAddTool` (from `napi_react_agent::m2_property_descriptors()`),
/// `agentStream` (`napi_agent_stream`), `agentAddCallbackTool` (`napi_callback_tool`).
///
/// napi surface names follow《openjiuwen-napi 接口规范》§2/§3 (`<域前缀><动词><名词>`,
/// 域前缀 = core 模块全名，禁简写). B01 renamed the original unprefixed M1–M3
/// names (`add`/`createReActAgent`/`configure`/`invoke`/`getCard`/`destroy`/
/// `addTool`/`stream`/`addCallbackTool`) into their domain prefixes; the M1
/// toolchain-spike `add(a, b)` was deleted outright (spec §13.4 / 方案 §3.3.3 ③).
#[allow(dead_code)]
pub(crate) unsafe extern "C" fn module_init(env: napi_env, exports: napi_value) -> napi_value {
    // Install the Rust `log` facade → hilog bridge BEFORE any other code runs,
    // so core/reqwest records during agentCreate/agentConfigure/agentStream land in
    // `hdc hilog` (otherwise a failed HTTP call inside the stream worker is
    // silent — only a `stream_end` frame reaches ArkTS). Safe to call from
    // module_init (hilog channel is up by import time — see note at lib.rs:588).
    crate::napi_log::register_hilog_logger();
    // Agent domain (`react_agent` 刀) — 同步 ReAct 六面（agentCreate/Configure/
    // Invoke/GetCard/Destroy/AddTool）+ 两个 tsfn 异步面（agentStream /
    // agentAddCallbackTool）。§15.5：后两面的注册就在**本块内**（两行
    // `props.push`），故与块头**一起 cfg**——只 grep `props.extend` 找注册点会漏。
    #[cfg(feature = "react_agent")]
    let mut props: Vec<napi_property_descriptor> =
        crate::napi_react_agent::m2_property_descriptors();
    #[cfg(not(feature = "react_agent"))]
    let mut props: Vec<napi_property_descriptor> = Vec::new();
    #[cfg(feature = "react_agent")]
    props.push(crate::napi_agent_stream::stream_property_descriptor());
    #[cfg(feature = "react_agent")]
    props.push(crate::napi_callback_tool::add_callback_tool_property_descriptor());
    // M4 sysop — local fs/code/shell execution (eight methods).
    props.extend(crate::napi_sysop::sysop_property_descriptors());
    // M4 model — LLM invoke/stream/generate + model-call-id (ten methods).
    #[cfg(feature = "models")]
    props.extend(crate::napi_model::model_property_descriptors());
    // M4 runner — Runner lifecycle + agent execution + tool dispatch (nine methods).
    #[cfg(feature = "runner")]
    props.extend(crate::napi_runner::runner_property_descriptors());
    // M4 mcp — MCP client lifecycle + tool calls (nine methods).
    #[cfg(feature = "tools")]
    props.extend(crate::napi_mcp::mcp_property_descriptors());
    // M4 controller-agent — controllerCreate/invoke/stream/getCard/destroy (five methods).
    #[cfg(feature = "controller_agent")]
    props.extend(crate::napi_controller_agent::controller_agent_property_descriptors());
    // M4 context-engine — contextEngine{Create,Dispose} + context* (sixteen methods).
    props.extend(crate::napi_context_engine::context_engine_property_descriptors());
    // M4 a2a client — a2aCreate/SendMessage/GetTask/CancelTask/Destroy +
    // SendStreamingStart/PollEvent/SendStreamingStop (pull-mode) + the
    // transformer/URL/card-resolver helpers.
    #[cfg(feature = "a2a_client")]
    props.extend(crate::napi_a2a_client::a2a_property_descriptors());
    // B02 a2a server — a2aServerStart/Stop/IsRunning + the host-callback
    // executor (RegisterHandler/UnregisterHandler/EmitStreamFrame/EmitStreamEnd)
    // + the transport path (RegisterExecutor/SetTaskStoreInMemory|Redis/
    // HandleRequest/CancelTaskExecution) + BuildJsonRpcCard/ConvertMessage.
    #[cfg(feature = "a2a_server")]
    props.extend(crate::napi_a2a_server::a2a_server_property_descriptors());
    // B03 duplexagent 基座 — duplexAgent{Create,Configure,GetConfig,GetCard,
    // AddTool,Invoke,Stream,ReleaseSession,List,Destroy} (the main type +
    // agent_registry) and the four process-level stream-bridge faces
    // (HasEmitter/SetLivePushHandler/ForwardHostEvent/FlushFinalOutput).
    #[cfg(feature = "duplex_agent")]
    props.extend(crate::napi_duplex_agent::duplex_agent_property_descriptors());
    // B04 duplexagent 交互面 — the gated-tool-call registry (15), deferred
    // handoff settle (2), the three process-level host handlers (remote cancel
    // / reply-id bind / stream-task bind, 3), tool-exposure policy (1) and the
    // MCP async-task ops (4).
    #[cfg(feature = "duplex_agent")]
    props.extend(crate::napi_duplex_agent_interaction::duplex_agent_interaction_property_descriptors());
    // B05 workflow — handle lifecycle + the builder (host node bodies and
    // conditional routers) + draw + the two async execution faces.
    #[cfg(feature = "workflow")]
    props.extend(crate::napi_workflow::workflow_property_descriptors());
    // B06 store — the two externally nameable storage faces: `store::kv`
    // (handle + nine read/write ops + prefix scan + batch) and
    // `store::checkpoint` (handle + backend builder + the five session faces +
    // the process-default install/fetch pair).
    #[cfg(feature = "store")]
    props.extend(crate::napi_store::store_property_descriptors());
    // B07 multi_agent — team handle lifecycle + member registration +
    // execution (invokeAsync / stream / sendAsync / publish) + the
    // subscription faces.
    #[cfg(feature = "multi_agent")]
    props.extend(crate::napi_multi_agent::multi_agent_property_descriptors());
    // B08 memory — the one reachable `memory::external` surface: the concrete
    // mem0 provider (handle lifecycle + initialize / introspection / tool
    // dispatch / prefetch / turn sync / session end / shutdown / warm-up).
    // The three engines (long_term / graph / lite) and `dreaming` are not
    // constructible outside the crate — see `napi_memory`'s module note.
    #[cfg(feature = "memory")]
    props.extend(crate::napi_memory::memory_property_descriptors());
    // B09 session — the live-session bridges (write an output frame, read env /
    // state, merge state, mark a barge-in supersede). Sessions are addressed by
    // business id and resolved against the live duplex-agent registry, exactly
    // as jni's `JniAgentSessionApi` does; the handle-based reserve natives are
    // not ported.
    #[cfg(feature = "duplex_agent")]
    props.extend(crate::napi_session::session_property_descriptors());
    // B09 tools — the pure metadata face (card parse/normalize + the LLM
    // function declaration + MCP task-support read). Register / dispatch / list
    // live on the agent and `runner` faces; `tools::service_api` is `pub(crate)`.
    props.extend(crate::napi_tools::tools_property_descriptors());
    // Custom model bridge — ArkTS submit/cancel callbacks + event ingress.
    #[cfg(feature = "models")]
    props.extend(crate::napi_custom_model::custom_model_property_descriptors());
    // B10 common — the one process-level base face reachable on its own: the
    // global log level. (The other B10 补面 — agentGetConfig / agentListTools /
    // agentRemoveTool / agentRegisterSkill — ride the react_agent descriptor
    // table above; contextHasProcessor rides the context-engine table; and
    // runnerGetConfig rides the runner table. All three are extended in place,
    // so no new `extend` line for them.)
    props.extend(crate::napi_common::common_property_descriptors());
    // B11 plugin — the host-side dylib plugin runtime: manager lifecycle
    // (create / loadSlots / externalLibrary / destroy) + instance lifecycle
    // (create / initialize / destroy) + the two context-engine calls
    // (compact / assemble) and the tool-search call. All sync, JSON-driven.
    #[cfg(feature = "plugin")]
    props.extend(crate::napi_plugin::plugin_property_descriptors());
    // B11 remoteAgentAccess — the six natives jni exposes over
    // `StreamingRemoteAgent` (create / invoke / invokeStreaming / cancel /
    // stop / destroy); the endpoint is passed as a `RemoteClientConfig` JSON
    // rather than resolved through a host callback (napi has no per-thread
    // attach — see the module divergence note).
    #[cfg(feature = "duplex_agent")]
    props.extend(crate::napi_remote_agent_access::remote_agent_access_property_descriptors());
    let _ = napi_define_properties(env, exports, props.len(), props.as_ptr());
    // M5 / 7.4 — register the env-teardown cleanup hook so the global
    // registries (agents / contexts / mcp / a2a / sysop / model) are drained
    // when the ArkTS VM env is destroyed, not leaked until process exit.
    crate::napi_cleanup::register_env_cleanup_hook(env);
    exports
}

// The module descriptor + auto-registration. `NAPI_MODULE(modname, regfunc)`
// in node_api.h expands to exactly: a `static napi_module _module = {...}`
// initialized with NAPI_MODULE_VERSION / flags=0 / __FILE__ / regfunc /
// #modname / NULL / {0}, plus a `__attribute__((constructor))` that calls
// `napi_module_register(&_module)`. We emit the same by hand.
//
// (M2+ will add a build.rs / #[link] for libace_napi.z.so. For M1 the linker
// is pointed at the sysroot via .cargo/config.toml and the .so is found there.)
#[allow(dead_code)]
pub(crate) static mut MODULE: napi_module = napi_module {
    nm_version: 1, // NAPI_MODULE_VERSION
    nm_flags: 0,
    nm_filename: b"<openjiuwen-napi>\0".as_ptr() as *const c_char,
    nm_register_func: module_init,
    nm_modname: b"jiuwenrust_napi\0".as_ptr() as *const c_char,
    nm_priv: std::ptr::null_mut(),
    reserved: [std::ptr::null_mut(); 4],
};

/// Constructor — runs at .so load. Registers the module with the NAPI runtime.
/// `__attribute__((constructor))` mirrors `NAPI_C_CTOR` in node_api.h. OHOS
/// uses ELF `.init_array` (not MSVC `.CRT$XCU`); the parent `target_env="ohos"`
/// gate already restricts this to ELF targets.
#[no_mangle]
#[link_section = ".init_array"]
#[used]
static REGISTER_MODULE: [extern "C" fn(); 1] = [register_module];

extern "C" fn register_module() {
    // NOTE: no hilog trace here on purpose. This constructor runs in the
    // `.init_array` phase at dlopen time, BEFORE the app process's hilog
    // channel is attached — calling OH_LOG_Print here segfaults
    // (SIGSEGV/SEGV_ACCERR). Trace lives in module_init instead,
    // which run later (at ArkTS import / call time) when hilog is ready.
    unsafe { napi_module_register(&raw mut MODULE as *mut napi_module) };
}

// ---------------------------------------------------------------------------
// libunwind frame-info stubs.
//
// Rust cdylibs (even with panic=abort) statically link libunwind and emit a
// `.init_array` constructor `__do_init` that calls `__register_frame_info` /
// `__deregister_frame_info` to register the .eh_frame table for unwinding.
// OHOS's musl libc does NOT export these symbols — in the final .so they are
// *weak undefined* (`w *UND*`), so at dlopen the dynamic linker resolves them
// to NULL and `__do_init` jumps through a zero GOT entry → SIGSEGV, before our
// `register_module` ever runs. C++ NDK modules don't have this constructor
// (their .eh_frame is handled directly by the linker), which is why the
// reference project loads cleanly.
//
// Fix: provide strong no-op definitions in *this* crate. A strong definition
// satisfies the weak undefined reference, so `__do_init`'s PLT call lands on
// our empty function instead of NULL. (We never unwind across the FFI seam
// anyway — napi callbacks return through napi-owned frames — so dropping the
// registration is harmless.)
// ---------------------------------------------------------------------------
#[no_mangle]
pub extern "C" fn __register_frame_info(_begin: *const u8, _ob: *mut u8) {}
#[no_mangle]
pub extern "C" fn __deregister_frame_info(_begin: *const u8) {}

} // end mod module_registration

// ============================================================
// Sanity tests (host, no NAPI runtime) — pure logic only.
// Real validation is cross-compiling + loading in DevEco.
// ============================================================

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn napi_status_ok_is_zero() {
        // napi_ok == 0 is load-bearing: get_cb_info/create_int32 return 0 on
        // success and we compare against napi_status::ok. If a future header
        // sync reordered the enum this test would catch it.
        assert_eq!(napi_status::ok as c_int, 0);
    }

    /// `module_descriptor_fields_populated` is gated to `target_env = "ohos"`
    /// because it touches `module_registration::MODULE`, which references the NAPI FFI
    /// surface (`module_init` → `napi_create_function` etc.). Those symbols
    /// only exist in `libace_napi.z.so` — absent on a Windows host, so a host
    /// test build would fail to link. The OHOS cross-compiled test build
    /// (which links the sysroot) runs it.
    #[cfg(target_env = "ohos")]
    #[test]
    fn module_descriptor_fields_populated() {
        // The static napi_module must be non-null in the load-bearing fields
        // (register func + modname) — a null modname causes a silent no-load.
        unsafe {
            // nm_register_func is a non-nullable fn pointer (set to module_init);
            // verify its address equals module_init's address. nm_modname is a
            // raw pointer — assert it's non-null (a null modname silently
            // no-loads).
            assert_eq!(
                module_registration::MODULE.nm_register_func as usize,
                module_registration::module_init as usize,
                "nm_register_func must point at module_init"
            );
            assert!(!module_registration::MODULE.nm_modname.is_null());
            assert_eq!(module_registration::MODULE.nm_version, 1);
            assert_eq!(module_registration::MODULE.nm_flags, 0);
        }
    }
}
