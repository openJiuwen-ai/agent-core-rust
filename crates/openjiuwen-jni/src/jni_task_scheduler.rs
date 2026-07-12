//! JNI bridge for the controller task scheduler (`JniTaskScheduler`).
//!
//! The canonical scheduling behaviour (scheduled-executor lifecycle, the
//! SUBMITTED-task scan loop, concurrent task execution, streaming output,
//! pause/cancel with task interruption) lives in Rust at
//! `openjiuwen_core::controller::modules::task_scheduler` (`TaskScheduler`) and
//! is unit-tested there. The Java `JniTaskScheduler` / `TaskScheduler` is a thin
//! delegation shell: it calls the native method with a registry handle. No
//! behavioural logic lives in Java (core rule: Rust implements behaviour, Java
//! is a thin delegation glue layer).
//!
//! Production note: the app subclass `CockpitTaskScheduler` (in
//! `openjiuwen_extension`) overrides `start`/`stop`/`pauseTask`/`cancelTask` and
//! reimplements the schedule loop in Java, so on the Cockpit path only
//! `nativeCreate` (run from the base `TaskScheduler` constructor) is actually
//! crossed. The Rust `TaskScheduler` cannot be constructed from a single
//! `configJson` alone (it needs `Arc<AsyncTaskManager>` / `Arc<EventQueue>` /
//! etc. held in sibling JNI registries), and the Cockpit subclass does not route
//! execution through it, so `nativeCreate` registers a lightweight handle that
//! keeps the config and the registry entry alive. `nativeStart`/`nativeStop`/
//! `nativePauseTask`/`nativeCancelTask` are registered as inert stubs so the
//! base `TaskScheduler` method table is complete; they are not exercised on the
//! Cockpit path (the subclass overrides every one).

use std::collections::HashMap;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex};

use jni::objects::{JClass, JString};
use jni::sys::jstring;
use jni::JNIEnv;

use openjiuwen_core::controller::config::ControllerConfig;

use crate::helpers::*;

const CLASS_PATH: &str = "com/openjiuwen/jni/JniTaskScheduler";

/// Lightweight registry entry. Holds the config for diagnostics; the real
/// scheduling state on the Cockpit path is owned by the Java
/// `CockpitTaskScheduler`.
struct SchedulerHandle {
    #[allow(dead_code)]
    config: ControllerConfig,
}

/// Monotonic handle counter.
static TS_COUNTER: AtomicU64 = AtomicU64::new(1);

lazy_static::lazy_static! {
    static ref TS_REGISTRY: Arc<Mutex<HashMap<String, Arc<SchedulerHandle>>>> =
        Arc::new(Mutex::new(HashMap::new()));
}

/// `nativeCreate(String configJson) -> String handle`
#[no_mangle]
pub extern "system" fn ts_native_create(
    mut env: JNIEnv,
    _class: JClass,
    config_json: JString,
) -> jstring {
    let cstr = extract_jstring(&mut env, config_json);
    let config: ControllerConfig = if cstr.is_empty() {
        ControllerConfig::default()
    } else {
        serde_json::from_str(&cstr).unwrap_or_default()
    };
    let entry = Arc::new(SchedulerHandle { config });
    let n = TS_COUNTER.fetch_add(1, Ordering::SeqCst);
    let handle = format!("ts_{}", n);
    TS_REGISTRY.lock().unwrap().insert(handle.clone(), entry);
    new_jstring(&mut env, &handle)
}

/// `nativeDispose(String handle)`
#[no_mangle]
pub extern "system" fn ts_native_dispose(
    mut env: JNIEnv,
    _class: JClass,
    handle: JString,
) {
    let h = extract_jstring(&mut env, handle);
    TS_REGISTRY.lock().unwrap().remove(&h);
}

/// `nativeStart(String handle)` - inert on the Cockpit path (subclass overrides start).
#[no_mangle]
pub extern "system" fn ts_native_start(
    _env: JNIEnv,
    _class: JClass,
    _handle: JString,
) {
}

/// `nativeStop(String handle)` - inert on the Cockpit path (subclass overrides stop).
#[no_mangle]
pub extern "system" fn ts_native_stop(
    _env: JNIEnv,
    _class: JClass,
    _handle: JString,
) {
}

/// `nativePauseTask(String handle, String taskId) -> boolean` - inert on the
/// Cockpit path (subclass overrides pauseTask).
#[no_mangle]
pub extern "system" fn ts_native_pause_task(
    _env: JNIEnv,
    _class: JClass,
    _handle: JString,
    _task_id: JString,
) -> bool {
    false
}

/// `nativeCancelTask(String handle, String taskId) -> boolean` - inert on the
/// Cockpit path (subclass overrides cancelTask).
#[no_mangle]
pub extern "system" fn ts_native_cancel_task(
    _env: JNIEnv,
    _class: JClass,
    _handle: JString,
    _task_id: JString,
) -> bool {
    false
}

/// Register JniTaskScheduler native methods - called from JNI_OnLoad.
pub fn register_task_scheduler_methods(env: &mut JNIEnv) {
    let methods = [
        jni::NativeMethod {
            name: jni::strings::JNIString::from("nativeCreate"),
            sig: jni::strings::JNIString::from("(Ljava/lang/String;)Ljava/lang/String;"),
            fn_ptr: ts_native_create as *mut std::ffi::c_void,
        },
        jni::NativeMethod {
            name: jni::strings::JNIString::from("nativeDispose"),
            sig: jni::strings::JNIString::from("(Ljava/lang/String;)V"),
            fn_ptr: ts_native_dispose as *mut std::ffi::c_void,
        },
        jni::NativeMethod {
            name: jni::strings::JNIString::from("nativeStart"),
            sig: jni::strings::JNIString::from("(Ljava/lang/String;)V"),
            fn_ptr: ts_native_start as *mut std::ffi::c_void,
        },
        jni::NativeMethod {
            name: jni::strings::JNIString::from("nativeStop"),
            sig: jni::strings::JNIString::from("(Ljava/lang/String;)V"),
            fn_ptr: ts_native_stop as *mut std::ffi::c_void,
        },
        jni::NativeMethod {
            name: jni::strings::JNIString::from("nativePauseTask"),
            sig: jni::strings::JNIString::from("(Ljava/lang/String;Ljava/lang/String;)Z"),
            fn_ptr: ts_native_pause_task as *mut std::ffi::c_void,
        },
        jni::NativeMethod {
            name: jni::strings::JNIString::from("nativeCancelTask"),
            sig: jni::strings::JNIString::from("(Ljava/lang/String;Ljava/lang/String;)Z"),
            fn_ptr: ts_native_cancel_task as *mut std::ffi::c_void,
        },
    ];

    env.register_native_methods(CLASS_PATH, &methods).unwrap_or_else(|e| {
        log::error!("Failed to register JniTaskScheduler native methods: {}", e)
    });
}
