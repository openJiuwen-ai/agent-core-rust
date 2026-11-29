//! JNI bindings for openjiuwen-core's long-term memory — the memory-only
//! counterpart of `crates/ffi/jni`.
//!
//! Java class `com.openjiuwen.memory.JniLongTermMemory` declares the native
//! methods registered below; the `memory-core-rust-<version>.aar` ships them
//! with a feature-trimmed `openjiuwen-core` (memory-longterm / models-custom —
//! deliberately NOT `full`, which stays exclusive to the mainline bridge;
//! 面演进史见本 crate Cargo.toml 注释。2026-11-26 商用窄面：宿主存储
//! adapter + 端侧模型/向量回调 + K-V 快链路；SQLite / HTTP embedding /
//! 云侧 OpenAI 直连不在面内，配置被明确拒绝).
//!
//! Compared with the mainline `lib.rs` this one keeps only what the memory
//! boundary needs: the tokio runtime to `block_on` async engine calls, and
//! the four registration batches. No JUL bridge, no application ClassLoader
//! cache (`register_native_methods` runs on the Java frame of `JNI_OnLoad`,
//! where `FindClass` already resolves).
//!
//! `JVM_RAW` exists **only** for the Rust→Java upcalls: the host-storage mode
//! (`com.openjiuwen.memory.MemoryStorageAdapter` 适配器回调)、the host
//! embedding callback (`com.openjiuwen.memory.JniEmbeddingProvider`) 与 the
//! host model callback (`com.openjiuwen.memory.JniModelProvider`)，三者都
//! 需要在 worker 线程附着 JVM；host 存储模式必然配置其中至少一个回调。

mod agent_memory;
mod helpers;
mod host_embedding;
mod host_model;
mod host_storage;
mod long_term_memory;
mod query_fuser;

use std::sync::atomic::AtomicPtr;

use jni::sys::{jint, JNI_VERSION_1_6};
use jni::JavaVM;

/// Global JVM raw pointer — stored on `JNI_OnLoad`, read by
/// [`host_storage::JniHostStorage`] to attach worker threads for adapter
/// callbacks. AtomicPtr is Send + Sync, safe for cross-thread access.
pub static JVM_RAW: AtomicPtr<jni::sys::JavaVM> = AtomicPtr::new(std::ptr::null_mut());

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
    // 宿主模式回调需要 JVM 指针：先存再构造 env（主线同款顺序）。
    JVM_RAW.store(vm_ptr, std::sync::atomic::Ordering::SeqCst);

    let vm = unsafe { JavaVM::from_raw(vm_ptr) }
        .expect("Failed to create JavaVM from raw pointer in JNI_OnLoad");

    let mut env = vm
        .get_env()
        .expect("Failed to get JNIEnv from JavaVM in JNI_OnLoad");

    long_term_memory::register_long_term_memory_methods(&mut env);
    host_storage::register_host_storage_methods(&mut env);
    host_embedding::register_embedding_provider_methods(&mut env);
    host_model::register_model_provider_methods(&mut env);
    query_fuser::register_query_fuser_methods(&mut env);
    JNI_VERSION_1_6
}
