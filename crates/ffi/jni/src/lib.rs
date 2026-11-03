//! JNI bindings for openjiuwen-core.
//!
//! This crate exposes the Rust core library as a native library
//! loadable by the JVM. Java classes in `com.openjiuwen.jni` declare
//! native methods that are registered via `JNI_OnLoad`.

mod agent_memory;
mod controller_agent;
mod duplex_react_agent;
mod helpers;
mod jni_agent_lifecycle;
mod jni_a2a;
mod jni_agent_session;
mod jni_agent_team_runtime;
mod jni_duplex_turns;
mod jni_barge_mirror;
mod jni_bg_completion_formatter;
mod jni_callback_duplex_task_executor;
mod jni_callback_matcher;
mod jni_callback_rail;
mod jni_callback_tool;
mod jni_checkpointer;
mod jni_chunk_merge;
mod jni_context_engine;
mod jni_deferred_a2a_settle;
mod jni_event_queue;
mod jni_gated_barge_cancel;
mod jni_inmemory_checkpointer;
mod jni_jul_log;
mod jni_local_async_tool;
mod jni_mcp;
mod jni_mcp_async_prompt;
mod jni_mcp_async_sink;
mod jni_mcp_async_task_ops;
mod jni_model;
mod jni_model_provider;
mod jni_multi_agent;
mod jni_redis_store;
mod jni_remote_a2a_cancel;
mod jni_remote_tool_column;
mod jni_runner;
mod jni_runtime_config_bridges;
mod jni_stream_callback;
mod jni_streaming_remote_agent;
mod jni_sysop;
mod jni_task_manager;
mod jni_task_scheduler;
mod jni_token_counter;
mod jni_workflow;
mod long_term_memory;
mod react_agent;
mod react_memory_rail;

use std::sync::atomic::{AtomicPtr, Ordering};

use jni::sys::{jint, JNI_VERSION_1_6};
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
    // Store JVM before installing the dual logger — JUL forward needs attach.
    JVM_RAW.store(vm_ptr, Ordering::SeqCst);

    // Dual logger: stderr (sa_java_core.log) + JUL (demo run*.log) for
    // first-class tags ([LLM-*]/[CHECKPOINT-*]/…). Replaces bare
    // openjiuwen_core::common::logging::init() so the first logger wins with JUL.
    jni_jul_log::install();

    let vm = unsafe { JavaVM::from_raw(vm_ptr) }
        .expect("Failed to create JavaVM from raw pointer in JNI_OnLoad");

    let mut env = vm
        .get_env()
        .expect("Failed to get JNIEnv from JavaVM in JNI_OnLoad");

    // Android: remember the application ClassLoader while we still run on a Java frame.
    // Attached native threads resolve FindClass against the boot loader, which cannot
    // see app classes — see helpers::find_class.
    helpers::cache_class_loader(&mut env);

    react_agent::register_react_agent_methods(&mut env);
    long_term_memory::register_long_term_memory_methods(&mut env);
    react_memory_rail::register_react_agent_memory_rail_methods(&mut env);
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
    jni_model_provider::register_model_provider_methods(&mut env);
    jni_chunk_merge::register_chunk_merge_methods(&mut env);
    jni_runner::register_runner_methods(&mut env);
    jni_context_engine::register_context_engine_methods(&mut env);
    jni_redis_store::register_redis_store_methods(&mut env);
    jni_token_counter::register_token_counter_methods(&mut env);
    jni_workflow::register_workflow_methods(&mut env);
    jni_inmemory_checkpointer::register_inmemory_checkpointer_methods(&mut env);
    jni_task_manager::register_task_manager_methods(&mut env);
    jni_event_queue::register_event_queue_methods(&mut env);
    jni_task_scheduler::register_task_scheduler_methods(&mut env);
    jni_local_async_tool::register_local_async_tool_methods(&mut env);
    jni_multi_agent::register_multi_agent_methods(&mut env);
    jni_agent_team_runtime::register_agent_team_runtime_methods(&mut env);
    jni_duplex_turns::register_duplex_turn_methods(&mut env);
    // The async team ledger is only useful when the runner executor reports
    // agent lifecycle; install once per process (idempotent).
    openjiuwen_core::multi_agent::execution::install_global_observer();
    jni_remote_tool_column::register_methods(&mut env);
    jni_mcp_async_task_ops::register_mcp_async_task_ops_methods(&mut env);
    jni_mcp_async_sink::register_mcp_async_sink_methods(&mut env);
    jni_mcp_async_prompt::register_mcp_async_prompt_methods(&mut env);
    jni_agent_session::register_agent_session_methods(&mut env);
    jni_barge_mirror::register_barge_mirror(&mut env);
    jni_gated_barge_cancel::register_gated_barge_cancel_methods(&mut env);
    jni_deferred_a2a_settle::register_deferred_a2a_settle_methods(&mut env);
    jni_remote_a2a_cancel::install_remote_a2a_cancel_handler();

    log::info!("openjiuwen-jni JNI_OnLoad complete");

    // Android ART only accepts up to JNI_VERSION_1_6; returning 1_8 makes
    // System.loadLibrary fail with "Bad JNI version returned from JNI_OnLoad".
    JNI_VERSION_1_6
}
