//! JNI bindings for openjiuwen-core.
//!
//! This crate exposes the Rust core library as a native library
//! loadable by the JVM. Java classes in `com.openjiuwen.jni` declare
//! native methods that are registered via `JNI_OnLoad`.

// 设备档和标准 L1 均提供长期记忆；网络 embedding 在桥接内部按标准档位单独门控。
#[cfg(any(
    feature = "cockipt_device",
    feature = "cockipt_device_no_mcp",
    feature = "l1",
    feature = "l2",
    feature = "full"
))]
mod agent_memory;

// 以下桥接依赖 Controller、Duplex 或多智能体 API。controller_agent 只在
// L2 / Full 编译；duplex 本地执行面由 `duplex_core` 能力门控，L2/Full、cockipt_device
// 与 cockipt_device_no_mcp 都隐含它。
#[cfg(any(feature = "l2", feature = "full"))]
mod controller_agent;
#[cfg(any(feature = "cockipt_device", feature = "cockipt_device_no_mcp", feature = "l2", feature = "full"))]
mod duplex_react_agent;

mod helpers;
mod jni_agent_lifecycle;

// A2A 基础客户端从标准 L1 起提供；设备档 cockipt_device 不启用 A2A。
// 同文件中的服务端桥接另由 L2 / Full 门控，避免客户端带入服务端依赖。
#[cfg(any(feature = "l1", feature = "l2", feature = "full"))]
mod jni_a2a;

// 会话转接、团队运行时和 duplex turn 管理依赖 duplex 本地执行面；
// multi_agent 专属桥接再叠加 `multi_agent`。
#[cfg(any(feature = "cockipt_device", feature = "cockipt_device_no_mcp", feature = "l2", feature = "full"))]
mod jni_agent_session;
#[cfg(any(feature = "cockipt_device", feature = "cockipt_device_no_mcp", feature = "l2", feature = "full"))]
mod jni_agent_team_runtime;
#[cfg(any(feature = "cockipt_device", feature = "cockipt_device_no_mcp", feature = "l2", feature = "full"))]
mod jni_barge_mirror;
#[cfg(any(feature = "cockipt_device", feature = "cockipt_device_no_mcp", feature = "l2", feature = "full"))]
mod jni_bg_completion_formatter;
#[cfg(any(feature = "cockipt_device", feature = "cockipt_device_no_mcp", feature = "l2", feature = "full"))]
mod jni_callback_duplex_task_executor;
#[cfg(any(feature = "cockipt_device", feature = "cockipt_device_no_mcp", feature = "l2", feature = "full"))]
mod jni_callback_matcher;
#[cfg(any(feature = "cockipt_device", feature = "cockipt_device_no_mcp", feature = "l2", feature = "full"))]
mod jni_duplex_turns;

// 基础 ReAct callbacks 留在 L0；桥接文件内部会单独门控 Duplex 专属实现。
mod jni_callback_rail;
mod jni_callback_tool;
mod jni_checkpointer;
mod jni_chunk_merge;
mod jni_context_engine;
mod jni_java_context_processor;
#[cfg(any(feature = "cockipt_device", feature = "l2", feature = "full"))]
mod jni_deferred_a2a_settle;
#[cfg(any(feature = "cockipt_device", feature = "cockipt_device_no_mcp", feature = "l2", feature = "full"))]
mod jni_event_queue;
#[cfg(any(feature = "cockipt_device", feature = "cockipt_device_no_mcp", feature = "l2", feature = "full"))]
mod jni_gated_barge_cancel;
mod jni_inmemory_checkpointer;
mod jni_jul_log;
#[cfg(any(feature = "cockipt_device", feature = "cockipt_device_no_mcp", feature = "l2", feature = "full"))]
mod jni_local_async_tool;

// MCP Client：cockipt_device（core duplex_local 带入 tools-mcp）与标准 L1+ 提供。
// 异步 MCP task 随设备档 / L2 / Full 的 Duplex 桥接一并编译。
#[cfg(any(
    feature = "cockipt_device",
    feature = "l1",
    feature = "l2",
    feature = "full"
))]
mod jni_mcp;
#[cfg(any(feature = "cockipt_device", feature = "l2", feature = "full"))]
mod jni_mcp_async_prompt;
#[cfg(any(feature = "cockipt_device", feature = "l2", feature = "full"))]
mod jni_mcp_async_sink;
#[cfg(any(feature = "cockipt_device", feature = "l2", feature = "full"))]
mod jni_mcp_async_task_ops;

mod jni_model;
// 自定义模型回调依赖 core 的 models-custom；L0 不包含该能力，因此只在
// 设备档、标准 L1、L2 和 Full 中编译并注册对应 JNI 方法。
#[cfg(any(
    feature = "cockipt_device",
    feature = "cockipt_device_no_mcp",
    feature = "l1",
    feature = "l2",
    feature = "full"
))]
mod jni_model_provider;
// 宿主 embedding 回调与长期记忆同档：设备档可用，无需 store-net。
#[cfg(any(
    feature = "cockipt_device",
    feature = "cockipt_device_no_mcp",
    feature = "l1",
    feature = "l2",
    feature = "full"
))]
mod jni_embedding_provider;
#[cfg(any(feature = "cockipt_device", feature = "cockipt_device_no_mcp", feature = "l2", feature = "full"))]
mod jni_multi_agent;
mod jni_redis_store;
#[cfg(any(feature = "cockipt_device", feature = "cockipt_device_no_mcp", feature = "l2", feature = "full"))]
mod jni_remote_a2a_cancel;
#[cfg(any(feature = "cockipt_device", feature = "l2", feature = "full"))]
mod jni_remote_tool_column;
mod jni_runner;
#[cfg(any(feature = "cockipt_device", feature = "cockipt_device_no_mcp", feature = "l2", feature = "full"))]
mod jni_runtime_config_bridges;

// stream callback 的 ReAct 基础传输留在 L0；Duplex 的事件路由在文件内门控。
mod jni_stream_callback;
#[cfg(any(feature = "l2", feature = "full"))]
mod jni_streaming_remote_agent;
mod jni_sysop;
#[cfg(any(feature = "cockipt_device", feature = "cockipt_device_no_mcp", feature = "l2", feature = "full"))]
mod jni_task_manager;
#[cfg(any(feature = "cockipt_device", feature = "cockipt_device_no_mcp", feature = "l2", feature = "full"))]
mod jni_task_scheduler;
mod jni_token_counter;
#[cfg(any(feature = "l2", feature = "full"))]
mod jni_workflow;

// 设备档及标准 L1 均启用 memory-longterm，模块声明与 JNI 注册使用相同条件。
#[cfg(any(
    feature = "cockipt_device",
    feature = "cockipt_device_no_mcp",
    feature = "l1",
    feature = "l2",
    feature = "full"
))]
mod long_term_memory;
mod react_agent;
#[cfg(any(
    feature = "cockipt_device",
    feature = "cockipt_device_no_mcp",
    feature = "l1",
    feature = "l2",
    feature = "full"
))]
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
    #[cfg(any(
        feature = "cockipt_device",
        feature = "l1",
        feature = "l2",
        feature = "full"
    ))]
    long_term_memory::register_long_term_memory_methods(&mut env);
    #[cfg(any(
        feature = "cockipt_device",
        feature = "l1",
        feature = "l2",
        feature = "full"
    ))]
    react_memory_rail::register_react_agent_memory_rail_methods(&mut env);
    #[cfg(any(feature = "l2", feature = "full"))]
    controller_agent::register_controller_agent_methods(&mut env);
    #[cfg(any(feature = "cockipt_device", feature = "cockipt_device_no_mcp", feature = "l2", feature = "full"))]
    duplex_react_agent::register_duplex_react_agent_methods(&mut env);
    jni_sysop::register_sysop_methods(&mut env);
    jni_checkpointer::register_checkpointer_methods(&mut env);
    #[cfg(any(
        feature = "cockipt_device",
        feature = "l1",
        feature = "l2",
        feature = "full"
    ))]
    jni_mcp::register_mcp_methods(&mut env);
    #[cfg(any(feature = "l1", feature = "l2", feature = "full"))]
    jni_a2a::register_a2a_methods(&mut env);
    #[cfg(any(feature = "l2", feature = "full"))]
    jni_a2a::register_a2a_server_methods(&mut env);
    #[cfg(any(feature = "l2", feature = "full"))]
    jni_streaming_remote_agent::register_streaming_remote_agent_methods(&mut env);
    jni_model::register_model_methods(&mut env);
    jni_model::register_model_call_id_methods(&mut env);
    #[cfg(any(
        feature = "cockipt_device",
        feature = "l1",
        feature = "l2",
        feature = "full"
    ))]
    jni_model_provider::register_model_provider_methods(&mut env);
    #[cfg(any(
        feature = "cockipt_device",
        feature = "l1",
        feature = "l2",
        feature = "full"
    ))]
    jni_embedding_provider::register_embedding_provider_methods(&mut env);
    jni_chunk_merge::register_chunk_merge_methods(&mut env);
    jni_runner::register_runner_methods(&mut env);
    #[cfg(any(
        feature = "cockipt_device",
        feature = "l1",
        feature = "l2",
        feature = "full"
    ))]
    jni_runner::register_runner_mcp_methods(&mut env);
    jni_context_engine::register_context_engine_methods(&mut env);
    jni_redis_store::register_redis_store_methods(&mut env);
    jni_token_counter::register_token_counter_methods(&mut env);
    #[cfg(any(feature = "l2", feature = "full"))]
    jni_workflow::register_workflow_methods(&mut env);
    jni_inmemory_checkpointer::register_inmemory_checkpointer_methods(&mut env);
    #[cfg(any(feature = "cockipt_device", feature = "cockipt_device_no_mcp", feature = "l2", feature = "full"))]
    jni_task_manager::register_task_manager_methods(&mut env);
    #[cfg(any(feature = "cockipt_device", feature = "cockipt_device_no_mcp", feature = "l2", feature = "full"))]
    jni_event_queue::register_event_queue_methods(&mut env);
    #[cfg(any(feature = "cockipt_device", feature = "cockipt_device_no_mcp", feature = "l2", feature = "full"))]
    jni_task_scheduler::register_task_scheduler_methods(&mut env);
    #[cfg(any(feature = "cockipt_device", feature = "cockipt_device_no_mcp", feature = "l2", feature = "full"))]
    jni_local_async_tool::register_local_async_tool_methods(&mut env);
    #[cfg(any(feature = "cockipt_device", feature = "cockipt_device_no_mcp", feature = "l2", feature = "full"))]
    jni_multi_agent::register_multi_agent_methods(&mut env);
    #[cfg(any(feature = "cockipt_device", feature = "cockipt_device_no_mcp", feature = "l2", feature = "full"))]
    jni_agent_team_runtime::register_agent_team_runtime_methods(&mut env);
    #[cfg(any(feature = "cockipt_device", feature = "cockipt_device_no_mcp", feature = "l2", feature = "full"))]
    jni_duplex_turns::register_duplex_turn_methods(&mut env);
    // The async team ledger is only useful when the runner executor reports
    // agent lifecycle; install once per process (idempotent).
    #[cfg(any(feature = "cockipt_device", feature = "cockipt_device_no_mcp", feature = "l2", feature = "full"))]
    openjiuwen_core::multi_agent::execution::install_global_observer();
    #[cfg(any(feature = "cockipt_device", feature = "l2", feature = "full"))]
    jni_remote_tool_column::register_methods(&mut env);
    #[cfg(any(feature = "cockipt_device", feature = "l2", feature = "full"))]
    jni_mcp_async_task_ops::register_mcp_async_task_ops_methods(&mut env);
    #[cfg(any(feature = "cockipt_device", feature = "l2", feature = "full"))]
    jni_mcp_async_sink::register_mcp_async_sink_methods(&mut env);
    #[cfg(any(feature = "cockipt_device", feature = "l2", feature = "full"))]
    jni_mcp_async_prompt::register_mcp_async_prompt_methods(&mut env);
    #[cfg(any(feature = "cockipt_device", feature = "cockipt_device_no_mcp", feature = "l2", feature = "full"))]
    jni_agent_session::register_agent_session_methods(&mut env);
    #[cfg(any(feature = "cockipt_device", feature = "cockipt_device_no_mcp", feature = "l2", feature = "full"))]
    jni_barge_mirror::register_barge_mirror(&mut env);
    #[cfg(any(feature = "cockipt_device", feature = "cockipt_device_no_mcp", feature = "l2", feature = "full"))]
    jni_gated_barge_cancel::register_gated_barge_cancel_methods(&mut env);
    #[cfg(any(feature = "cockipt_device", feature = "l2", feature = "full"))]
    jni_deferred_a2a_settle::register_deferred_a2a_settle_methods(&mut env);
    #[cfg(any(feature = "cockipt_device", feature = "cockipt_device_no_mcp", feature = "l2", feature = "full"))]
    jni_remote_a2a_cancel::install_remote_a2a_cancel_handler();

    log::info!("openjiuwen-jni JNI_OnLoad complete");

    // Android ART only accepts up to JNI_VERSION_1_6; returning 1_8 makes
    // System.loadLibrary fail with "Bad JNI version returned from JNI_OnLoad".
    JNI_VERSION_1_6
}
