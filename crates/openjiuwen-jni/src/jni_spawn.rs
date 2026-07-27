//! JNI bridge for spawn-isolation (B1) - the rust analogue of java
//! `SpawnProcesses` + `SpawnedProcessHandle`.
//!
//! Exposes `com/openjiuwen/jni/JniSpawnHandle` native methods:
//! - `nativeSpawnAgent`: spawn a child process on the Rust side (routing by
//!   `agent_kind`: java child vs the `openjiuwen-spawn` binary) and return a
//!   native pointer to the Rust `SpawnedProcessHandle`.
//! - `nativeSpawnHandle*`: operate on that pointer. Each call borrows the
//!   Rust handle immutably (its state is all behind `Mutex`/`Arc`, so its
//!   methods are `&self`); `nativeSpawnHandleRelease` frees it.
//!
//! The Rust `Runner::spawn_agent` facade delegates to
//! `SpawnProcesses::spawn_process`; this bridge sets the `OPENJIUWEN_JAVA_HOME`
//! / `OPENJIUWEN_JAVA_CLASSPATH` env vars from the host JVM's system properties
//! first, so the java-child route works inside a JVM host without extra env
//! setup (pure-rust callers must provide those env vars themselves).

use jni::objects::{JClass, JString};
use jni::sys::{jboolean, jdouble, jint, jlong, jstring};
use jni::JNIEnv;

use openjiuwen_core::runner::runner::Runner;
use openjiuwen_core::runner::spawn::{Message, SpawnConfig, SpawnedProcessHandle};

use crate::helpers::{extract_jstring, extract_optional_jstring, new_jstring};

const CLASS_PATH: &str = "com/openjiuwen/jni/JniSpawnHandle";

/// Sentinel returned by `nativeSpawnHandleGetExitCode` when the child has not
/// yet exited (the Java side maps it to `null`). Matches
/// `Integer.MIN_VALUE` on the Java side.
const NO_EXIT_CODE: jint = jint::MIN;

/// Register JniSpawnHandle native methods - called from JNI_OnLoad.
pub fn register_spawn_methods(env: &mut JNIEnv) {
    let methods = [
        // (name, signature, fn_ptr)
        nm("nativeSpawnAgent", "(Ljava/lang/String;Ljava/lang/String;Ljava/lang/String;Ljava/lang/String;Ljava/lang/String;)J", spawn_native_spawn_agent as *mut std::ffi::c_void),
        nm("nativeSpawnHandleGetProcessId", "(J)Ljava/lang/String;", spawn_handle_get_process_id as *mut std::ffi::c_void),
        nm("nativeSpawnHandleIsAlive", "(J)Z", spawn_handle_is_alive as *mut std::ffi::c_void),
        nm("nativeSpawnHandleGetPid", "(J)J", spawn_handle_get_pid as *mut std::ffi::c_void),
        nm("nativeSpawnHandleGetExitCode", "(J)I", spawn_handle_get_exit_code as *mut std::ffi::c_void),
        nm("nativeSpawnHandleIsHealthy", "(J)Z", spawn_handle_is_healthy as *mut std::ffi::c_void),
        nm("nativeSpawnHandleSendMessage", "(JLjava/lang/String;)V", spawn_handle_send_message as *mut std::ffi::c_void),
        nm("nativeSpawnHandleReceiveMessage", "(J)Ljava/lang/String;", spawn_handle_receive_message as *mut std::ffi::c_void),
        nm("nativeSpawnHandleReadStderrLine", "(J)Ljava/lang/String;", spawn_handle_read_stderr_line as *mut std::ffi::c_void),
        nm("nativeSpawnHandleStartHealthCheck", "(JD)V", spawn_handle_start_health_check as *mut std::ffi::c_void),
        nm("nativeSpawnHandleStopHealthCheck", "(J)V", spawn_handle_stop_health_check as *mut std::ffi::c_void),
        nm("nativeSpawnHandleIsHealthCheckRunning", "(J)Z", spawn_handle_is_health_check_running as *mut std::ffi::c_void),
        nm("nativeSpawnHandleShutdown", "(JD)Z", spawn_handle_shutdown as *mut std::ffi::c_void),
        nm("nativeSpawnHandleForceKill", "(J)V", spawn_handle_force_kill as *mut std::ffi::c_void),
        nm("nativeSpawnHandleWaitForCompletion", "(J)I", spawn_handle_wait_for_completion as *mut std::ffi::c_void),
        nm("nativeSpawnHandleSetMaxHealthFailures", "(JI)V", spawn_handle_set_max_health_failures as *mut std::ffi::c_void),
        nm("nativeSpawnHandleRelease", "(J)V", spawn_handle_release as *mut std::ffi::c_void),
    ];

    env.register_native_methods(CLASS_PATH, &methods)
        .unwrap_or_else(|e| log::error!("Failed to register JniSpawnHandle native methods: {}", e));
}

/// Helper to build a `NativeMethod` entry (keeps the table above readable).
fn nm(
    name: &'static str,
    sig: &'static str,
    fn_ptr: *mut std::ffi::c_void,
) -> jni::NativeMethod {
    jni::NativeMethod {
        name: jni::strings::JNIString::from(name),
        sig: jni::strings::JNIString::from(sig),
        fn_ptr,
    }
}

/// Borrow the Rust `SpawnedProcessHandle` behind `ptr` for the duration of one
/// call. Returns `None` for a null/released handle. The borrow is safe because
/// the handle is alive (held by the Java side) and its methods are `&self`
/// (state behind `Mutex`/`Arc`); the reference is dropped at call end.
fn borrow_handle(ptr: jlong) -> Option<&'static SpawnedProcessHandle> {
    if ptr == 0 {
        return None;
    }
    // SAFETY: `ptr` is a live `Box<SpawnedProcessHandle>` produced by
    // `spawn_native_spawn_agent` and not yet freed by `spawn_handle_release`.
    // The Java side nulls its pointer on release, so a non-zero `ptr` is live.
    Some(unsafe { &*(ptr as *const SpawnedProcessHandle) })
}

#[no_mangle]
pub extern "system" fn spawn_native_spawn_agent(
    mut env: JNIEnv,
    _class: JClass,
    config_json: JString,
    inputs_json: JString,
    spawn_config_json: JString,
    java_home: JString,
    classpath: JString,
) -> jlong {
    let config_str = extract_jstring(&mut env, config_json);
    let inputs_str = extract_jstring(&mut env, inputs_json);
    let spawn_config_str = extract_optional_jstring(&mut env, spawn_config_json);
    let java_home = extract_optional_jstring(&mut env, java_home).unwrap_or_default();
    let classpath = extract_optional_jstring(&mut env, classpath).unwrap_or_default();

    // Feed the host JVM's java.home / java.class.path to the Rust resolver so
    // the java-child route (CLASS_AGENT / TEAM_AGENT) works inside a JVM host
    // without extra env setup. No-op for the rust-binary route.
    if !java_home.is_empty() {
        std::env::set_var("OPENJIUWEN_JAVA_HOME", java_home);
    }
    if !classpath.is_empty() {
        std::env::set_var("OPENJIUWEN_JAVA_CLASSPATH", classpath);
    }

    let agent_config: serde_json::Value = serde_json::from_str(&config_str)
        .unwrap_or(serde_json::Value::Object(serde_json::Map::new()));
    let inputs: serde_json::Value = serde_json::from_str(&inputs_str)
        .unwrap_or(serde_json::Value::Object(serde_json::Map::new()));
    let spawn_config = spawn_config_str
        .as_deref()
        .filter(|s| !s.is_empty())
        .and_then(|s| serde_json::from_str::<SpawnConfig>(s).ok());

    match Runner::spawn_agent(&agent_config, &inputs, spawn_config.as_ref()) {
        Ok(handle) => Box::into_raw(Box::new(handle)) as jlong,
        Err(e) => {
            log::error!(
                "nativeSpawnAgent failed: {} (status={:?})",
                e.message(),
                e.status()
            );
            0
        }
    }
}

#[no_mangle]
pub extern "system" fn spawn_handle_get_process_id(
    mut env: JNIEnv,
    _class: JClass,
    ptr: jlong,
) -> jstring {
    match borrow_handle(ptr) {
        Some(h) => new_jstring(&mut env, h.process_id()),
        None => std::ptr::null_mut(),
    }
}

#[no_mangle]
pub extern "system" fn spawn_handle_is_alive(
    _env: JNIEnv,
    _class: JClass,
    ptr: jlong,
) -> jboolean {
    match borrow_handle(ptr) {
        Some(h) => bool_to_jboolean(h.is_alive()),
        None => jni::sys::JNI_FALSE,
    }
}

#[no_mangle]
pub extern "system" fn spawn_handle_get_pid(
    _env: JNIEnv,
    _class: JClass,
    ptr: jlong,
) -> jlong {
    match borrow_handle(ptr).and_then(|h| h.get_pid()) {
        Some(pid) => pid as jlong,
        None => 0,
    }
}

#[no_mangle]
pub extern "system" fn spawn_handle_get_exit_code(
    _env: JNIEnv,
    _class: JClass,
    ptr: jlong,
) -> jint {
    match borrow_handle(ptr).and_then(|h| h.get_exit_code()) {
        Some(code) => code as jint,
        None => NO_EXIT_CODE,
    }
}

#[no_mangle]
pub extern "system" fn spawn_handle_is_healthy(
    _env: JNIEnv,
    _class: JClass,
    ptr: jlong,
) -> jboolean {
    match borrow_handle(ptr) {
        Some(h) => bool_to_jboolean(h.is_healthy()),
        None => jni::sys::JNI_FALSE,
    }
}

#[no_mangle]
pub extern "system" fn spawn_handle_send_message(
    mut env: JNIEnv,
    _class: JClass,
    ptr: jlong,
    msg_json: JString,
) {
    let handle = match borrow_handle(ptr) {
        Some(h) => h,
        None => return,
    };
    let msg_str = extract_jstring(&mut env, msg_json);
    let msg: Message = match serde_json::from_str(&msg_str) {
        Ok(m) => m,
        Err(e) => {
            log::warn!("nativeSpawnHandleSendMessage: bad message JSON: {}", e);
            return;
        }
    };
    if let Err(e) = handle.send_message(&msg) {
        log::warn!(
            "nativeSpawnHandleSendMessage: send failed: {} (status={:?})",
            e.message(),
            e.status()
        );
    }
}

#[no_mangle]
pub extern "system" fn spawn_handle_receive_message(
    mut env: JNIEnv,
    _class: JClass,
    ptr: jlong,
) -> jstring {
    let handle = match borrow_handle(ptr) {
        Some(h) => h,
        None => return std::ptr::null_mut(),
    };
    match handle.receive_message() {
        Ok(Some(msg)) => match serde_json::to_string(&msg) {
            Ok(s) => new_jstring(&mut env, &s),
            Err(e) => {
                log::warn!("nativeSpawnHandleReceiveMessage: serialize failed: {}", e);
                std::ptr::null_mut()
            }
        },
        Ok(None) => std::ptr::null_mut(),
        Err(e) => {
            log::warn!(
                "nativeSpawnHandleReceiveMessage: receive failed: {} (status={:?})",
                e.message(),
                e.status()
            );
            std::ptr::null_mut()
        }
    }
}

#[no_mangle]
pub extern "system" fn spawn_handle_read_stderr_line(
    mut env: JNIEnv,
    _class: JClass,
    ptr: jlong,
) -> jstring {
    match borrow_handle(ptr).and_then(|h| h.read_stderr_line()) {
        Some(line) => new_jstring(&mut env, &line),
        None => std::ptr::null_mut(),
    }
}

#[no_mangle]
pub extern "system" fn spawn_handle_start_health_check(
    _env: JNIEnv,
    _class: JClass,
    ptr: jlong,
    interval_seconds: jdouble,
) {
    if let Some(h) = borrow_handle(ptr) {
        h.start_health_check(Some(interval_seconds as f64));
    }
}

#[no_mangle]
pub extern "system" fn spawn_handle_stop_health_check(
    _env: JNIEnv,
    _class: JClass,
    ptr: jlong,
) {
    if let Some(h) = borrow_handle(ptr) {
        h.stop_health_check();
    }
}

#[no_mangle]
pub extern "system" fn spawn_handle_is_health_check_running(
    _env: JNIEnv,
    _class: JClass,
    ptr: jlong,
) -> jboolean {
    match borrow_handle(ptr) {
        Some(h) => bool_to_jboolean(h.is_health_check_running()),
        None => jni::sys::JNI_FALSE,
    }
}

#[no_mangle]
pub extern "system" fn spawn_handle_shutdown(
    _env: JNIEnv,
    _class: JClass,
    ptr: jlong,
    timeout_seconds: jdouble,
) -> jboolean {
    match borrow_handle(ptr) {
        Some(h) => bool_to_jboolean(h.shutdown(Some(timeout_seconds as f64))),
        None => jni::sys::JNI_FALSE,
    }
}

#[no_mangle]
pub extern "system" fn spawn_handle_force_kill(
    _env: JNIEnv,
    _class: JClass,
    ptr: jlong,
) {
    if let Some(h) = borrow_handle(ptr) {
        h.force_kill();
    }
}

#[no_mangle]
pub extern "system" fn spawn_handle_wait_for_completion(
    _env: JNIEnv,
    _class: JClass,
    ptr: jlong,
) -> jint {
    match borrow_handle(ptr) {
        Some(h) => h.wait_for_completion() as jint,
        None => -1,
    }
}

#[no_mangle]
pub extern "system" fn spawn_handle_set_max_health_failures(
    _env: JNIEnv,
    _class: JClass,
    ptr: jlong,
    max_failures: jint,
) {
    if let Some(h) = borrow_handle(ptr) {
        h.set_max_health_failures(max_failures as i32);
    }
}

#[no_mangle]
pub extern "system" fn spawn_handle_release(
    _env: JNIEnv,
    _class: JClass,
    ptr: jlong,
) {
    if ptr != 0 {
        // SAFETY: `ptr` was produced by `Box::into_raw` in
        // `spawn_native_spawn_agent` and is released exactly once (the Java
        // side nulls its pointer after calling release).
        unsafe {
            drop(Box::from_raw(ptr as *mut SpawnedProcessHandle));
        }
    }
}

fn bool_to_jboolean(b: bool) -> jboolean {
    if b {
        jni::sys::JNI_TRUE
    } else {
        jni::sys::JNI_FALSE
    }
}
