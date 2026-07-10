//! JNI bridge for the Rust `Runner` lifecycle (step 3d-3).
//!
//! Exposes `com/openjiuwen/jni/JniRunner` native methods that route the Java
//! `Runner.start()` / `stop()` / `release(sessionId)` facade to the Rust
//! `Runner::start` / `stop` / `release`. `start` / `stop` are plain flag flips
//! on a process-global `AtomicBool`; `release` clears the session's checkpointer
//! state via `Runner::release(session_id)` on the tokio runtime. The Java `Runner`
//! becomes a thin glue layer (core rule).

use jni::JNIEnv;
use jni::objects::{JClass, JString};

use openjiuwen_core::runner::runner::Runner;

use crate::helpers::*;

const CLASS_PATH: &str = "com/openjiuwen/jni/JniRunner";

/// Register JniRunner native methods — called from JNI_OnLoad.
pub fn register_runner_methods(env: &mut JNIEnv) {
    let methods = [
        jni::NativeMethod {
            name: jni::strings::JNIString::from("nativeStart"),
            sig: jni::strings::JNIString::from("()V"),
            fn_ptr: runner_native_start as *mut std::ffi::c_void,
        },
        jni::NativeMethod {
            name: jni::strings::JNIString::from("nativeStop"),
            sig: jni::strings::JNIString::from("()V"),
            fn_ptr: runner_native_stop as *mut std::ffi::c_void,
        },
        jni::NativeMethod {
            name: jni::strings::JNIString::from("nativeIsStarted"),
            sig: jni::strings::JNIString::from("()Z"),
            fn_ptr: runner_native_is_started as *mut std::ffi::c_void,
        },
        jni::NativeMethod {
            name: jni::strings::JNIString::from("nativeRelease"),
            sig: jni::strings::JNIString::from("(Ljava/lang/String;)V"),
            fn_ptr: runner_native_release as *mut std::ffi::c_void,
        },
    ];

    env.register_native_methods(CLASS_PATH, &methods)
        .unwrap_or_else(|e| log::error!("Failed to register JniRunner native methods: {}", e));
}

#[no_mangle]
pub extern "system" fn runner_native_start(_env: JNIEnv, _class: JClass) {
    Runner::start();
}

#[no_mangle]
pub extern "system" fn runner_native_stop(_env: JNIEnv, _class: JClass) {
    Runner::stop();
}

#[no_mangle]
pub extern "system" fn runner_native_is_started(_env: JNIEnv, _class: JClass) -> jni::sys::jboolean {
    if Runner::is_started() {
        jni::sys::JNI_TRUE
    } else {
        jni::sys::JNI_FALSE
    }
}

#[no_mangle]
pub extern "system" fn runner_native_release(mut env: JNIEnv, _class: JClass, session_id: JString) {
    let sid = extract_jstring(&mut env, session_id);
    if sid.is_empty() {
        return;
    }
    // release is async; block on the global tokio runtime. Idempotent — an
    // unknown session is a no-op on the Rust side.
    crate::TOKIO_RUNTIME.block_on(async {
        Runner::release(&sid).await;
    });
}
