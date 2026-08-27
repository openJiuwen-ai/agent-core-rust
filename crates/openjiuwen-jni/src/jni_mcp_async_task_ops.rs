//! JNI bridge for MCP async live-registry ops
//! (`McpAsyncTaskContext::cancel_by_task_id` / `refresh_delegation_a2a_task_id`)
//! and progress settle helpers (`McpAsyncTaskProgressSupport`).

use jni::objects::{JClass, JString};
use jni::sys::{jboolean, jstring};
use jni::JNIEnv;
use openjiuwen_core::duplexagent::async_tasks::api::mcp_async_task_progress_support::{
    after_progress_settled, resolve_progress_payload,
};
use openjiuwen_core::duplexagent::async_tasks::runner::mcp_async_task_context::McpAsyncTaskContext;

use crate::helpers::extract_jstring;
use crate::TOKIO_RUNTIME;

const CLASS_PATH: &str = "com/openjiuwen/jni/JniMcpAsyncTaskOps";

pub fn register_mcp_async_task_ops_methods(env: &mut JNIEnv) {
    let methods = [
        jni::NativeMethod {
            name: jni::strings::JNIString::from("cancelTask"),
            sig: jni::strings::JNIString::from("(Ljava/lang/String;)Z"),
            fn_ptr: mcp_async_cancel_task as *mut std::ffi::c_void,
        },
        jni::NativeMethod {
            name: jni::strings::JNIString::from("refreshDelegationA2aTaskId"),
            sig: jni::strings::JNIString::from("(Ljava/lang/String;Ljava/lang/String;)V"),
            fn_ptr: mcp_async_refresh_delegation_a2a_task_id as *mut std::ffi::c_void,
        },
        jni::NativeMethod {
            name: jni::strings::JNIString::from("resolveProgressPayloadJson"),
            sig: jni::strings::JNIString::from("(Ljava/lang/String;)Ljava/lang/String;"),
            fn_ptr: mcp_async_resolve_progress_payload_json as *mut std::ffi::c_void,
        },
        jni::NativeMethod {
            name: jni::strings::JNIString::from("afterProgressSettled"),
            sig: jni::strings::JNIString::from("(Ljava/lang/String;Ljava/lang/String;)V"),
            fn_ptr: mcp_async_after_progress_settled as *mut std::ffi::c_void,
        },
    ];
    if let Ok(class) = env.find_class(CLASS_PATH) {
        if let Err(e) = env.register_native_methods(class, &methods) {
            log::error!("Failed to register JniMcpAsyncTaskOps natives: {}", e);
        }
    } else {
        log::warn!("JniMcpAsyncTaskOps class not found; MCP async cancel/refresh JNI disabled");
    }
}

#[no_mangle]
pub extern "system" fn mcp_async_cancel_task(
    mut env: JNIEnv,
    _class: JClass,
    mcp_task_id: JString,
) -> jboolean {
    let task_id = extract_jstring(&mut env, mcp_task_id);
    let id = if task_id.trim().is_empty() {
        None
    } else {
        Some(task_id.as_str())
    };
    let cancelled = TOKIO_RUNTIME.block_on(McpAsyncTaskContext::cancel_by_task_id(id));
    log::info!(
        "[duplex-runtime] runtime=rust op=mcp_async_cancel_task mcpTaskId={} cancelled={}",
        task_id,
        cancelled
    );
    if cancelled {
        jni::sys::JNI_TRUE
    } else {
        jni::sys::JNI_FALSE
    }
}

#[no_mangle]
pub extern "system" fn mcp_async_refresh_delegation_a2a_task_id(
    mut env: JNIEnv,
    _class: JClass,
    mcp_task_id: JString,
    a2a_task_id: JString,
) {
    let task_id = extract_jstring(&mut env, mcp_task_id);
    let a2a = extract_jstring(&mut env, a2a_task_id);
    if task_id.trim().is_empty() {
        return;
    }
    let Some(ctx) = McpAsyncTaskContext::find_live_context(Some(task_id.as_str())) else {
        log::debug!(
            "[duplex-runtime] runtime=rust op=mcp_async_refresh_a2a no live context mcpTaskId={}",
            task_id
        );
        return;
    };
    let a2a_opt = if a2a.trim().is_empty() {
        None
    } else {
        Some(a2a.clone())
    };
    TOKIO_RUNTIME.block_on(ctx.refresh_delegation_a2a_task_id(a2a_opt));
    log::info!(
        "[duplex-runtime] runtime=rust op=mcp_async_refresh_a2a mcpTaskId={} a2aTaskId={}",
        task_id,
        a2a
    );
}

#[no_mangle]
pub extern "system" fn mcp_async_resolve_progress_payload_json(
    mut env: JNIEnv,
    _class: JClass,
    mcp_task_id: JString,
) -> jstring {
    let task_id = extract_jstring(&mut env, mcp_task_id);
    let id = if task_id.trim().is_empty() {
        None
    } else {
        Some(task_id.as_str())
    };
    let Some(payload) = resolve_progress_payload(id) else {
        return std::ptr::null_mut();
    };
    let json = serde_json::to_string(&payload.to_notify_map()).unwrap_or_default();
    match env.new_string(json) {
        Ok(s) => s.into_raw(),
        Err(e) => {
            log::error!("resolveProgressPayloadJson: new_string failed: {}", e);
            std::ptr::null_mut()
        }
    }
}

#[no_mangle]
pub extern "system" fn mcp_async_after_progress_settled(
    mut env: JNIEnv,
    _class: JClass,
    mcp_task_id: JString,
    stage: JString,
) {
    let task_id = extract_jstring(&mut env, mcp_task_id);
    let stage_text = extract_jstring(&mut env, stage);
    let id = if task_id.trim().is_empty() {
        None
    } else {
        Some(task_id.as_str())
    };
    after_progress_settled(id, &stage_text);
    log::info!(
        "[duplex-runtime] runtime=rust op=mcp_async_after_progress_settled mcpTaskId={} stage={}",
        task_id,
        stage_text
    );
}
