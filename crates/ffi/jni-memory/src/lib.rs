//! JNI bindings for openjiuwen-core's long-term memory — the memory-only
//! counterpart of `crates/ffi/jni` (openspec/changes/2026-11-12-memory-jni-aar).
//!
//! Java class `com.openjiuwen.memory.JniLongTermMemory` declares the native
//! methods registered below; the `memory-core-rust-<version>.aar` ships them
//! with a feature-trimmed `openjiuwen-core` (memory-longterm / store-sqlite /
//! store-net — deliberately NOT `full`, which stays exclusive to the mainline
//! bridge).
//!
//! Compared with the mainline `lib.rs` this one keeps only what the memory
//! boundary needs: the tokio runtime to `block_on` async engine calls, and the
//! single method registration. No `JVM_RAW` (no Java→Rust callbacks), no JUL
//! bridge, no application ClassLoader cache (`register_native_methods` runs on
//! the Java frame of `JNI_OnLoad`, where `FindClass` already resolves).

mod agent_memory;
mod helpers;
mod long_term_memory;

use jni::sys::{jint, JNI_VERSION_1_6};
use jni::JavaVM;

// Global tokio runtime for running async memory operations.
// Java callers expect synchronous return, so we block_on this runtime.
lazy_static::lazy_static! {
    pub static ref TOKIO_RUNTIME: tokio::runtime::Runtime = tokio::runtime::Runtime::new()
        .expect("Failed to create tokio runtime");
}

#[no_mangle]
pub extern "system" fn JNI_OnLoad(
    vm_ptr: *mut jni::sys::JavaVM,
    _reserved: *mut std::ffi::c_void,
) -> jint {
    let vm = unsafe { JavaVM::from_raw(vm_ptr) }
        .expect("Failed to create JavaVM from raw pointer in JNI_OnLoad");

    let mut env = vm
        .get_env()
        .expect("Failed to get JNIEnv from JavaVM in JNI_OnLoad");

    long_term_memory::register_long_term_memory_methods(&mut env);
    JNI_VERSION_1_6
}
