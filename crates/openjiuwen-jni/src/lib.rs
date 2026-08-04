//! JNI bindings for openjiuwen-core.
//!
//! This crate exposes the Rust core library as a native library
//! loadable by the JVM. Java classes in `com.openjiuwen.jni` declare
//! native methods that are registered via `JNI_OnLoad`.

mod registry;
mod helpers;
mod jni_callback_tool;
mod jni_stream_callback;
mod jni_callback_rail;
mod jni_callback_matcher;
mod jni_callback_duplex_task_executor;
mod jni_checkpointer;
mod jni_mcp;
mod jni_a2a;
mod jni_a2a_remote_client;
mod jni_streaming_remote_agent;
mod a2a_server_executor;
mod react_agent;
mod controller_agent;
mod duplex_react_agent;
mod jni_sysop;
mod jni_model;
mod jni_chunk_merge;
mod jni_runner;
mod jni_context_engine;
mod jni_redis_store;
mod jni_token_counter;
mod jni_inmemory_checkpointer;
mod jni_task_manager;
mod jni_event_queue;
mod jni_task_scheduler;
mod jni_remote_tool_column;
mod jni_mcp_async_task_ops;

use std::sync::atomic::{AtomicPtr, Ordering};

use jni::sys::{jint, JNI_VERSION_1_8};
use jni::JavaVM;

/// Global JVM raw pointer — stored on JNI_OnLoad.
/// AtomicPtr is Send + Sync, safe for cross-thread access.
/// Used by JniCallbackTool/JniEventHandler to reconstruct JavaVM
/// and attach tokio worker threads for Java callbacks.
pub static JVM_RAW: AtomicPtr<jni::sys::JavaVM> = AtomicPtr::new(std::ptr::null_mut());

// Global tokio runtime for running async agent operations.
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
    // Install the env_logger backend once per process so log::debug!/info!/.../
    // error! from the Rust core actually emit to stderr (→ sa_java_core.log).
    // Compile-time ceiling via max_level_* features; runtime level via RUST_LOG
    // (default debug). Idempotent — safe to call again from PyO3 in another host.
    openjiuwen_core::logging::init();

    JVM_RAW.store(vm_ptr, Ordering::SeqCst);

    let vm = unsafe { JavaVM::from_raw(vm_ptr) }
        .expect("Failed to create JavaVM from raw pointer in JNI_OnLoad");

    let mut env = vm.get_env()
        .expect("Failed to get JNIEnv from JavaVM in JNI_OnLoad");

    react_agent::register_react_agent_methods(&mut env);
    controller_agent::register_controller_agent_methods(&mut env);
    duplex_react_agent::register_duplex_react_agent_methods(&mut env);
    jni_sysop::register_sysop_methods(&mut env);
    jni_checkpointer::register_checkpointer_methods(&mut env);
    jni_mcp::register_mcp_methods(&mut env);
    jni_a2a::register_a2a_methods(&mut env);
    jni_a2a::register_a2a_server_methods(&mut env);
    jni_streaming_remote_agent::register_streaming_remote_agent_methods(&mut env);
    jni_model::register_model_methods(&mut env);
    jni_model::register_model_call_id_methods(&mut env);
    jni_chunk_merge::register_chunk_merge_methods(&mut env);
    jni_runner::register_runner_methods(&mut env);
    jni_context_engine::register_context_engine_methods(&mut env);
    jni_redis_store::register_redis_store_methods(&mut env);
    jni_token_counter::register_token_counter_methods(&mut env);
    jni_inmemory_checkpointer::register_inmemory_checkpointer_methods(&mut env);
    jni_task_manager::register_task_manager_methods(&mut env);
    jni_event_queue::register_event_queue_methods(&mut env);
    jni_task_scheduler::register_task_scheduler_methods(&mut env);
    jni_remote_tool_column::register_methods(&mut env);
    jni_mcp_async_task_ops::register_mcp_async_task_ops_methods(&mut env);

    log::info!("openjiuwen-jni JNI_OnLoad complete");

    JNI_VERSION_1_8
}
