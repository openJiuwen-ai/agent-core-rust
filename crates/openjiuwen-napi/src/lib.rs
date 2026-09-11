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
//! # Milestone 1 (toolchain spike)
//!
//! This file proves the OHOS cross-compile toolchain end-to-end with the
//! smallest possible surface: a single `add(i32, i32) -> i32` exposed to
//! ArkTS. openjiuwen-core is NOT yet a dependency. M2 adds the core dep +
//! registry + tokio runtime + JSON helpers + the real ReAct agent surface.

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
// M2 modules — registry, JSON-over-boundary helpers, ReAct surface.
// All three are pure Rust + `openjiuwen-core` deps on the host (the NAPI
// FFI callbacks inside `react_agent` are ohos-gated); they link cleanly
// for host `cargo check`/`cargo test`. Mirrors the jni crate's module layout
// (`crates/openjiuwen-jni/src/lib.rs:7-20`), minus the M3+/M4+ modules.
// ============================================================
mod registry;
mod helpers;
mod react_agent;
mod napi_stream;
mod napi_callback_tool;
mod napi_sysop;
mod napi_model;
mod napi_runner;
mod napi_mcp;
mod controller_agent;
mod napi_context_engine;
mod napi_a2a;
mod napi_cleanup;
mod napi_log;
mod napi_custom_model;

// ============================================================
// Global tokio runtime for running async agent operations.
// ArkTS callers expect synchronous return, so every NAPI method that drives
// a core async fn (`invoke`/`stream`) `block_on`s against this runtime.
// Mirrors `crates/openjiuwen-jni/src/lib.rs:55-58` (TOKIO_RUNTIME) exactly.
// `pub` so `react_agent::invoke_cb` can reach it via `crate::TOKIO_RUNTIME`.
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
/// Used by `napi_stream`/`napi_callback_tool` so the handle can move across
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
    /// `result`. M2 uses this in `helpers::extract_string`.
    pub fn napi_get_value_string_utf8(
        env: napi_env,
        value: napi_value,
        buf: *mut c_char,
        bufsize: usize,
        result: *mut usize,
    ) -> napi_status;
    pub fn napi_get_undefined(env: napi_env, result: *mut napi_value) -> napi_status;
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
    // is libhilog_ndk.z.so (sysroot). Used only in the ohos-gated m1_surface.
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
// Both attributes are inert on a non-ohos host build (the whole m1_surface is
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

// NOTE: no hilog trace calls in the M1 surface. An earlier draft called
// `OH_LOG_Print` from the `.init_array` constructor — that segfaults because
// the constructor runs at dlopen time before the app's hilog channel is
// attached. Calling it from `module_init`/`add_cb` also crashed (the OHOS
// NAPI module init path is stricter than a typical app about what's callable
// there). The qwen-audio reference's `napi_init.cpp` ships zero hilog calls,
// and it runs fine — so we follow that: trace-free M1. `OH_LOG_Print` stays
// declared + linked (matches the reference's CMake link list) for M2+ where a
// later, non-init call site is safe to log from.

/// Sentinel for "string is null-terminated"; mirror of node-api `NAPI_AUTO_LENGTH`.
/// Defined here (not pulled from a header) since the headers `#define` it and
/// we hand-write FFI. Value is `usize::MAX` (node-api convention).
#[allow(dead_code)] // used only in the ohos-gated m1_surface
const NAPI_AUTO_LENGTH: usize = !0;

// ============================================================
// M1 surface: add(i32, i32) -> i32
// ============================================================
//
// The whole call path (add_cb -> module_init -> MODULE -> register_module) is
// gated to `target_env = "ohos"`: it references NAPI symbols that live only in
// `libace_napi.z.so` (absent on a Windows host). A host build (`cargo check`
// / `cargo test`) therefore emits an *empty* lib — the FFI type/decl block above
// is decl-only and emits no link demand — so host tests link cleanly. The OHOS
// cross-compile (which links the sysroot where libace_napi.z.so lives) compiles
// this whole block and produces the real .so.
#[cfg(target_env = "ohos")]
mod m1_surface {
#![allow(dead_code)]

use super::*;

/// Native callback for `add(a, b)`. Reads two int32 args off cb_info, returns
/// their sum as an ArkTS number. On arg-count mismatch returns undefined (the
/// node-api convention for a no-value return).
///
/// `allow(dead_code)`: only reachable via the NAPI runtime (registered in
/// `module_init` → `MODULE` → `.init_array`); the Rust dead-code analyzer
/// can't see that FFI call path.
#[allow(dead_code)]
unsafe extern "C" fn add_cb(env: napi_env, info: napi_callback_info) -> napi_value {
    let mut argv: [napi_value; 2] = [std::ptr::null_mut(); 2];
    let mut argc: usize = 2;

    let info_st = napi_get_cb_info(
        env,
        info,
        &mut argc,
        argv.as_mut_ptr(),
        std::ptr::null_mut(),
        std::ptr::null_mut(),
    );
    if info_st != napi_status::ok {
        let mut undef = std::ptr::null_mut();
        napi_get_undefined(env, &mut undef);
        return undef;
    }

    if argc < 2 {
        let mut undef = std::ptr::null_mut();
        napi_get_undefined(env, &mut undef);
        return undef;
    }

    let mut a: i32 = 0;
    let mut b: i32 = 0;
    if napi_get_value_int32(env, argv[0], &mut a) != napi_status::ok
        || napi_get_value_int32(env, argv[1], &mut b) != napi_status::ok
    {
        let mut undef = std::ptr::null_mut();
        napi_get_undefined(env, &mut undef);
        return undef;
    }

    let mut result = std::ptr::null_mut();
    let _ = napi_create_int32(env, a.wrapping_add(b), &mut result);
    result
}

/// Module init: called by the NAPI runtime on `import`. Defines the module's
/// methods on the exports object via `napi_define_properties` — the batch
/// path the OHOS CNapi template and the qwen-audio reference both use (more
/// battle-tested on OHOS than per-property `napi_set_named_property`, though
/// both are spec-legal). Written by hand (no `NAPI_MODULE` macro) so the
/// `napi_module` static + constructor stay explicit and auditable.
///
/// M1 surface: `add`.
/// M2 surface: `createReActAgent`, `configure`, `invoke`, `getCard`,
/// `destroy`, `addTool` (from `react_agent::m2_property_descriptors()`).
/// M3 surface: `stream`, `addCallbackTool` (from `napi_stream` /
/// `napi_callback_tool`).
#[allow(dead_code)]
pub(crate) unsafe extern "C" fn module_init(env: napi_env, exports: napi_value) -> napi_value {
    // Install the Rust `log` facade → hilog bridge BEFORE any other code runs,
    // so core/reqwest records during createReActAgent/configure/stream land in
    // `hdc hilog` (otherwise a failed HTTP call inside the stream worker is
    // silent — only a `stream_end` frame reaches ArkTS). Safe to call from
    // module_init (hilog channel is up by import time — see note at lib.rs:588).
    crate::napi_log::register_hilog_logger();
    // M1 `add` — static descriptor (the toolchain-spike surface).
    let mut props: Vec<napi_property_descriptor> = vec![napi_property_descriptor {
        utf8name: b"add\0".as_ptr() as *const c_char,
        name: std::ptr::null_mut(),
        method: Some(add_cb),
        getter: None,
        setter: None,
        value: std::ptr::null_mut(),
        attributes: 0, // napi_default
        data: std::ptr::null_mut(),
    }];
    // M2 ReAct methods — six descriptors for the sync ReAct surface.
    props.extend(crate::react_agent::m2_property_descriptors());
    // M3 stream + callback tool — tsfn-backed async surface.
    props.push(crate::napi_stream::stream_property_descriptor());
    props.push(crate::napi_callback_tool::add_callback_tool_property_descriptor());
    // M4 sysop — local fs/code/shell execution (eight methods).
    props.extend(crate::napi_sysop::sysop_property_descriptors());
    // M4 model — LLM invoke/stream/generate + model-call-id (ten methods).
    props.extend(crate::napi_model::model_property_descriptors());
    // M4 runner — Runner lifecycle + agent execution + tool dispatch (nine methods).
    props.extend(crate::napi_runner::runner_property_descriptors());
    // M4 mcp — MCP client lifecycle + tool calls (seven methods).
    props.extend(crate::napi_mcp::mcp_property_descriptors());
    // M4 controller-agent — createControllerAgent/invoke/stream/getCard/destroy (five methods).
    props.extend(crate::controller_agent::controller_agent_property_descriptors());
    // M4 context-engine — ceCreate/ceCreateContext/ceContext* (sixteen methods).
    props.extend(crate::napi_context_engine::context_engine_property_descriptors());
    // M4 a2a client — a2aCreate/SendMessage/GetTask/CancelTask/Destroy +
    // SendStreamingStart/PollEvent/SendStreamingStop (pull-mode) + 10
    // transformer/URL helpers (eighteen methods; server DEFERRED to M5).
    props.extend(crate::napi_a2a::a2a_property_descriptors());
    // Custom model bridge — ArkTS submit/cancel callbacks + event ingress.
    props.extend(crate::napi_custom_model::custom_model_property_descriptors());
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
    // (SIGSEGV/SEGV_ACCERR). Trace lives in module_init / add_cb instead,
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

} // end mod m1_surface

// ============================================================
// Sanity tests (host, no NAPI runtime) — pure logic only.
// M1's real validation is cross-compiling + loading in DevEco.
// ============================================================

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn wrapping_add_matches_rust_semantics() {
        // The add_cb path uses i32::wrapping_add; pin its behavior so a future
        // refactor can't silently swap to overflowing add (which would panic).
        assert_eq!(i32::MAX.wrapping_add(1), i32::MIN);
    }

    #[test]
    fn napi_status_ok_is_zero() {
        // napi_ok == 0 is load-bearing: get_cb_info/create_int32 return 0 on
        // success and we compare against napi_status::ok. If a future header
        // sync reordered the enum this test would catch it.
        assert_eq!(napi_status::ok as c_int, 0);
    }

    /// `module_descriptor_fields_populated` is gated to `target_env = "ohos"`
    /// because it touches `m1_surface::MODULE`, which references the NAPI FFI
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
                m1_surface::MODULE.nm_register_func as usize,
                m1_surface::module_init as usize,
                "nm_register_func must point at module_init"
            );
            assert!(!m1_surface::MODULE.nm_modname.is_null());
            assert_eq!(m1_surface::MODULE.nm_version, 1);
            assert_eq!(m1_surface::MODULE.nm_flags, 0);
        }
    }
}
