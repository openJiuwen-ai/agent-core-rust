//! JNI bridge for gated-tool barge-cancel. All behaviour lives in `openjiuwen_core`
//! (the gated registry + `ua_commit_helper`); this module only marshals data across
//! the JNI boundary and registers the `com/openjiuwen/jni/JniGatedBargeCancel`
//! native methods.
//!
//! Java side is a thin delegation shell: `GatedToolCallRegistry` /
//! `GatedToolBargeCancelSupport` keep their public signatures but forward here.

use jni::objects::{JClass, JObject, JString};
use jni::sys::jlong;
use jni::sys::jstring;
use jni::JNIEnv;
use serde_json::Value;

use openjiuwen_core::duplexagent::schema::gated_tool_call::GatedToolCall;
use openjiuwen_core::duplexagent::schema::gated_tool_call_registry::default_registry;

use crate::helpers::*;
use crate::jni_context_engine::lookup_context;

const CLASS_PATH: &str = "com/openjiuwen/jni/JniGatedBargeCancel";

// ---------------------------------------------------------------------------
// Registry
// ---------------------------------------------------------------------------

/// `nativeGatedPark(sessionId, callJson)`.
#[no_mangle]
pub extern "system" fn gb_native_park(
    mut env: JNIEnv,
    _class: JClass,
    session_id: JString,
    call_json: JString,
) {
    let sid = extract_jstring(&mut env, session_id);
    let call_json = extract_jstring(&mut env, call_json);
    let gated: GatedToolCall = match serde_json::from_str(&call_json) {
        Ok(g) => g,
        Err(e) => {
            log::warn!("gb_native_park: invalid GatedToolCall json: {}", e);
            return;
        }
    };
    default_registry().park(&sid, gated);
}

/// `nativeGatedApprove(sessionId, callId)`.
#[no_mangle]
pub extern "system" fn gb_native_approve(
    mut env: JNIEnv,
    _class: JClass,
    session_id: JString,
    call_id: JString,
) {
    let sid = extract_jstring(&mut env, session_id);
    let cid = extract_jstring(&mut env, call_id);
    default_registry().approve(&sid, &cid);
}

/// `nativeGatedMarkBackground(sessionId, callId)`.
#[no_mangle]
pub extern "system" fn gb_native_mark_background(
    mut env: JNIEnv,
    _class: JClass,
    session_id: JString,
    call_id: JString,
) {
    let sid = extract_jstring(&mut env, session_id);
    let cid = extract_jstring(&mut env, call_id);
    default_registry().mark_background(&sid, &cid);
}

/// `nativeGatedComplete(sessionId, callId)`.
#[no_mangle]
pub extern "system" fn gb_native_complete(
    mut env: JNIEnv,
    _class: JClass,
    session_id: JString,
    call_id: JString,
) {
    let sid = extract_jstring(&mut env, session_id);
    let cid = extract_jstring(&mut env, call_id);
    default_registry().complete(&sid, &cid);
}

/// `nativeGatedGet(sessionId, callId) -> GatedToolCall json | "null"`.
#[no_mangle]
pub extern "system" fn gb_native_get(
    mut env: JNIEnv,
    _class: JClass,
    session_id: JString,
    call_id: JString,
) -> jstring {
    let sid = extract_jstring(&mut env, session_id);
    let cid = extract_jstring(&mut env, call_id);
    match default_registry().get(&sid, &cid) {
        Some(g) => jni_ok_json(&mut env, &serde_json::to_value(&g).unwrap_or(Value::Null)),
        None => jni_ok_json(&mut env, &Value::Null),
    }
}

/// `nativeGatedListResumable(sessionId) -> JSON array of GatedToolCall`.
#[no_mangle]
pub extern "system" fn gb_native_list_resumable(
    mut env: JNIEnv,
    _class: JClass,
    session_id: JString,
) -> jstring {
    let sid = extract_jstring(&mut env, session_id);
    let list = default_registry().list_resumable(&sid);
    jni_ok_json(
        &mut env,
        &serde_json::to_value(&list).unwrap_or(Value::Array(vec![])),
    )
}

/// `nativeGatedIsGated(sessionId, callId) -> boolean`.
#[no_mangle]
pub extern "system" fn gb_native_is_gated(
    mut env: JNIEnv,
    _class: JClass,
    session_id: JString,
    call_id: JString,
) -> jni::sys::jboolean {
    let sid = extract_jstring(&mut env, session_id);
    let cid = extract_jstring(&mut env, call_id);
    default_registry().is_gated(&sid, &cid) as jni::sys::jboolean
}

/// `nativeGatedIsWaiting(sessionId, callId) -> boolean`.
#[no_mangle]
pub extern "system" fn gb_native_is_waiting(
    mut env: JNIEnv,
    _class: JClass,
    session_id: JString,
    call_id: JString,
) -> jni::sys::jboolean {
    let sid = extract_jstring(&mut env, session_id);
    let cid = extract_jstring(&mut env, call_id);
    default_registry().is_waiting(&sid, &cid) as jni::sys::jboolean
}

/// `nativeGatedIsApproved(sessionId, callId) -> boolean`.
#[no_mangle]
pub extern "system" fn gb_native_is_approved(
    mut env: JNIEnv,
    _class: JClass,
    session_id: JString,
    call_id: JString,
) -> jni::sys::jboolean {
    let sid = extract_jstring(&mut env, session_id);
    let cid = extract_jstring(&mut env, call_id);
    default_registry().is_approved(&sid, &cid) as jni::sys::jboolean
}

/// `nativeGatedMayExecute(sessionId, callId) -> boolean`.
#[no_mangle]
pub extern "system" fn gb_native_may_execute(
    mut env: JNIEnv,
    _class: JClass,
    session_id: JString,
    call_id: JString,
) -> jni::sys::jboolean {
    let sid = extract_jstring(&mut env, session_id);
    let cid = extract_jstring(&mut env, call_id);
    default_registry().may_execute(&sid, &cid) as jni::sys::jboolean
}

/// `nativeGatedHasWaitingForHost(sessionId, hostTaskId) -> boolean`.
#[no_mangle]
pub extern "system" fn gb_native_has_waiting_for_host(
    mut env: JNIEnv,
    _class: JClass,
    session_id: JString,
    host_task_id: JString,
) -> jni::sys::jboolean {
    let sid = extract_jstring(&mut env, session_id);
    let htid = extract_jstring(&mut env, host_task_id);
    default_registry().has_waiting_for_host(&sid, &htid) as jni::sys::jboolean
}

/// `nativeGatedListWaitingForHost(sessionId, hostTaskId) -> JSON array`.
#[no_mangle]
pub extern "system" fn gb_native_list_waiting_for_host(
    mut env: JNIEnv,
    _class: JClass,
    session_id: JString,
    host_task_id: JString,
) -> jstring {
    let sid = extract_jstring(&mut env, session_id);
    let htid = extract_jstring(&mut env, host_task_id);
    let list = default_registry().list_waiting_for_host(&sid, &htid);
    jni_ok_json(
        &mut env,
        &serde_json::to_value(&list).unwrap_or(Value::Array(vec![])),
    )
}

/// `nativeGatedListApprovedForHost(sessionId, hostTaskId) -> JSON array`.
#[no_mangle]
pub extern "system" fn gb_native_list_approved_for_host(
    mut env: JNIEnv,
    _class: JClass,
    session_id: JString,
    host_task_id: JString,
) -> jstring {
    let sid = extract_jstring(&mut env, session_id);
    let htid = extract_jstring(&mut env, host_task_id);
    let list = default_registry().list_approved_for_host(&sid, &htid);
    jni_ok_json(
        &mut env,
        &serde_json::to_value(&list).unwrap_or(Value::Array(vec![])),
    )
}

/// `nativeGatedClearSession(sessionId)`.
#[no_mangle]
pub extern "system" fn gb_native_clear_session(
    mut env: JNIEnv,
    _class: JClass,
    session_id: JString,
) {
    let sid = extract_jstring(&mut env, session_id);
    default_registry().clear_session(&sid);
}

// ---------------------------------------------------------------------------
// Barge-cancel orchestration (all behaviour in Rust)
// ---------------------------------------------------------------------------

/// `nativeGatedHasToolResponse(contextHandle, callId) -> boolean`.
#[no_mangle]
pub extern "system" fn gb_native_has_tool_response(
    mut env: JNIEnv,
    _class: JClass,
    context_handle: JString,
    call_id: JString,
) -> jni::sys::jboolean {
    let handle = extract_jstring(&mut env, context_handle);
    let cid = extract_jstring(&mut env, call_id);
    let Some(entry) = lookup_context(&handle) else {
        return 0;
    };
    let ctx = entry.context.lock().unwrap();
    ctx.has_tool_response(&cid) as jni::sys::jboolean
}

/// `nativeGatedDefaultCancelText(toolName, parkedUserQuery, delegate) ->
/// (toolMessageContent, assistantMessageContent)` as a JSON `{t,a}`.
///
/// Mirrors Java `GatedToolCancelTaFormatter.DEFAULT` and
/// `GatedToolBargeCancelSupport.CancelTaFormatter.DEFAULT`.
#[no_mangle]
pub extern "system" fn gb_native_default_cancel_text(
    mut env: JNIEnv,
    _class: JClass,
    tool_name: JString,
    parked_user_query: JString,
    delegate: jni::sys::jboolean,
) -> jstring {
    let name = extract_jstring(&mut env, tool_name);
    let parked = extract_jstring(&mut env, parked_user_query);
    let delegate_side = delegate != 0;
    let (t, a) = default_cancel_text(&name, &parked, delegate_side);
    jni_ok_json(&mut env, &serde_json::json!({ "t": t, "a": a }))
}

/// `nativeRemoteDelegationProgressQuery(toolName, message, stage, mcpTaskId) ->
/// synthetic user query text`. Mirrors Java `RemoteDelegationProgressQueryFormatter.DEFAULT`.
#[no_mangle]
pub extern "system" fn gb_native_remote_delegation_progress_query(
    mut env: JNIEnv,
    _class: JClass,
    tool_name: JString,
    message: JString,
    stage: JString,
    mcp_task_id: JString,
) -> jstring {
    use openjiuwen_core::duplexagent::schema::remote_delegation_progress_payload::RemoteDelegationProgressPayload;
    let tool_name = extract_jstring(&mut env, tool_name);
    let message = extract_jstring(&mut env, message);
    let stage = extract_jstring(&mut env, stage);
    let mcp_task_id = extract_jstring(&mut env, mcp_task_id);
    let payload = RemoteDelegationProgressPayload {
        tool_name: (!tool_name.is_empty()).then(|| tool_name.clone()),
        message: (!message.is_empty()).then(|| message.clone()),
        stage,
        mcp_task_id: (!mcp_task_id.is_empty()).then(|| mcp_task_id.clone()),
        ..Default::default()
    };
    let text = RemoteDelegationProgressPayload::build_synthetic_user_query(Some(&payload));
    new_jstring(&mut env, &text)
}

/// `nativeMcpAsyncTaskProgressQuery(message, stage, mcpTaskId) -> synthetic
/// user query text`. Mirrors Java `McpAsyncTaskProgressQueryFormatter.DEFAULT`.
#[no_mangle]
pub extern "system" fn gb_native_mcp_async_task_progress_query(
    mut env: JNIEnv,
    _class: JClass,
    message: JString,
    stage: JString,
    mcp_task_id: JString,
) -> jstring {
    use openjiuwen_core::duplexagent::async_tasks::api::mcp_async_task_progress_payload::McpAsyncTaskProgressPayload;
    let message = extract_jstring(&mut env, message);
    let stage = extract_jstring(&mut env, stage);
    let mcp_task_id = extract_jstring(&mut env, mcp_task_id);
    let payload = McpAsyncTaskProgressPayload::from_progress_fields(
        stage,
        (!message.is_empty()).then(|| message.clone()),
        (!mcp_task_id.is_empty()).then(|| mcp_task_id.clone()),
    );
    let text = McpAsyncTaskProgressPayload::build_synthetic_user_query(Some(&payload));
    new_jstring(&mut env, &text)
}

/// `nativeGatedCloseCallWithCancelMock(contextHandle, sessionId, callId,
/// toolName, hostTaskId, parkedUserQuery, delegate, toolContent, assistantContent)
/// -> boolean (a synthetic TA was written)`.
///
/// Mirrors Java `GatedToolBargeCancelSupport.closeCallWithCancelMock`.
#[no_mangle]
pub extern "system" fn gb_native_close_call_with_cancel_mock(
    mut env: JNIEnv,
    _class: JClass,
    context_handle: JString,
    session_id: JString,
    call_id: JString,
    tool_name: JString,
    host_task_id: JString,
    parked_user_query: JString,
    delegate: jni::sys::jboolean,
    tool_content: JString,
    assistant_content: JString,
) -> jni::sys::jboolean {
    let handle = extract_jstring(&mut env, context_handle);
    let sid = extract_jstring(&mut env, session_id);
    let cid = extract_jstring(&mut env, call_id);
    let tool_name = extract_jstring(&mut env, tool_name);
    let host_task_id = extract_jstring(&mut env, host_task_id);
    let _parked = extract_jstring(&mut env, parked_user_query);
    let _delegate = delegate != 0;
    let tool_content = extract_jstring(&mut env, tool_content);
    let assistant_content = extract_jstring(&mut env, assistant_content);
    close_call_with_cancel_mock(
        &handle,
        &sid,
        &cid,
        &tool_name,
        &host_task_id,
        &tool_content,
        &assistant_content,
    ) as jni::sys::jboolean
}

/// Register native methods on `JNI_OnLoad`.
fn gb_native_set_release_timeout_ms(_env: &mut JNIEnv, _obj: JObject, timeout_ms: jlong) {
    if timeout_ms >= 0 {
        openjiuwen_core::duplexagent::schema::gated_tool_call_keys::GatedToolCallKeys::set_release_timeout_override_ms(timeout_ms as u64);
    }
}

/// Register native methods on `JNI_OnLoad`.
pub fn register_gated_barge_cancel_methods(env: &mut JNIEnv) {
    let methods = [
        jni::NativeMethod {
            name: jni::strings::JNIString::from("nativeSetGatedReleaseTimeoutMs"),
            sig: jni::strings::JNIString::from("(J)V"),
            fn_ptr: gb_native_set_release_timeout_ms as *mut std::ffi::c_void,
        },
        jni::NativeMethod {
            name: jni::strings::JNIString::from("nativeGatedPark"),
            sig: jni::strings::JNIString::from("(Ljava/lang/String;Ljava/lang/String;)V"),
            fn_ptr: gb_native_park as *mut std::ffi::c_void,
        },
        jni::NativeMethod {
            name: jni::strings::JNIString::from("nativeGatedApprove"),
            sig: jni::strings::JNIString::from("(Ljava/lang/String;Ljava/lang/String;)V"),
            fn_ptr: gb_native_approve as *mut std::ffi::c_void,
        },
        jni::NativeMethod {
            name: jni::strings::JNIString::from("nativeGatedMarkBackground"),
            sig: jni::strings::JNIString::from("(Ljava/lang/String;Ljava/lang/String;)V"),
            fn_ptr: gb_native_mark_background as *mut std::ffi::c_void,
        },
        jni::NativeMethod {
            name: jni::strings::JNIString::from("nativeGatedComplete"),
            sig: jni::strings::JNIString::from("(Ljava/lang/String;Ljava/lang/String;)V"),
            fn_ptr: gb_native_complete as *mut std::ffi::c_void,
        },
        jni::NativeMethod {
            name: jni::strings::JNIString::from("nativeGatedGet"),
            sig: jni::strings::JNIString::from("(Ljava/lang/String;Ljava/lang/String;)Ljava/lang/String;"),
            fn_ptr: gb_native_get as *mut std::ffi::c_void,
        },
        jni::NativeMethod {
            name: jni::strings::JNIString::from("nativeGatedListResumable"),
            sig: jni::strings::JNIString::from("(Ljava/lang/String;)Ljava/lang/String;"),
            fn_ptr: gb_native_list_resumable as *mut std::ffi::c_void,
        },
        jni::NativeMethod {
            name: jni::strings::JNIString::from("nativeGatedIsGated"),
            sig: jni::strings::JNIString::from("(Ljava/lang/String;Ljava/lang/String;)Z"),
            fn_ptr: gb_native_is_gated as *mut std::ffi::c_void,
        },
        jni::NativeMethod {
            name: jni::strings::JNIString::from("nativeGatedIsWaiting"),
            sig: jni::strings::JNIString::from("(Ljava/lang/String;Ljava/lang/String;)Z"),
            fn_ptr: gb_native_is_waiting as *mut std::ffi::c_void,
        },
        jni::NativeMethod {
            name: jni::strings::JNIString::from("nativeGatedIsApproved"),
            sig: jni::strings::JNIString::from("(Ljava/lang/String;Ljava/lang/String;)Z"),
            fn_ptr: gb_native_is_approved as *mut std::ffi::c_void,
        },
        jni::NativeMethod {
            name: jni::strings::JNIString::from("nativeGatedMayExecute"),
            sig: jni::strings::JNIString::from("(Ljava/lang/String;Ljava/lang/String;)Z"),
            fn_ptr: gb_native_may_execute as *mut std::ffi::c_void,
        },
        jni::NativeMethod {
            name: jni::strings::JNIString::from("nativeGatedHasWaitingForHost"),
            sig: jni::strings::JNIString::from("(Ljava/lang/String;Ljava/lang/String;)Z"),
            fn_ptr: gb_native_has_waiting_for_host as *mut std::ffi::c_void,
        },
        jni::NativeMethod {
            name: jni::strings::JNIString::from("nativeGatedListWaitingForHost"),
            sig: jni::strings::JNIString::from("(Ljava/lang/String;Ljava/lang/String;)Ljava/lang/String;"),
            fn_ptr: gb_native_list_waiting_for_host as *mut std::ffi::c_void,
        },
        jni::NativeMethod {
            name: jni::strings::JNIString::from("nativeGatedListApprovedForHost"),
            sig: jni::strings::JNIString::from("(Ljava/lang/String;Ljava/lang/String;)Ljava/lang/String;"),
            fn_ptr: gb_native_list_approved_for_host as *mut std::ffi::c_void,
        },
        jni::NativeMethod {
            name: jni::strings::JNIString::from("nativeGatedClearSession"),
            sig: jni::strings::JNIString::from("(Ljava/lang/String;)V"),
            fn_ptr: gb_native_clear_session as *mut std::ffi::c_void,
        },
        jni::NativeMethod {
            name: jni::strings::JNIString::from("nativeGatedHasToolResponse"),
            sig: jni::strings::JNIString::from("(Ljava/lang/String;Ljava/lang/String;)Z"),
            fn_ptr: gb_native_has_tool_response as *mut std::ffi::c_void,
        },
        jni::NativeMethod {
            name: jni::strings::JNIString::from("nativeGatedDefaultCancelText"),
            sig: jni::strings::JNIString::from(
                "(Ljava/lang/String;Ljava/lang/String;Z)Ljava/lang/String;",
            ),
            fn_ptr: gb_native_default_cancel_text as *mut std::ffi::c_void,
        },
        jni::NativeMethod {
            name: jni::strings::JNIString::from("nativeRemoteDelegationProgressQuery"),
            sig: jni::strings::JNIString::from(
                "(Ljava/lang/String;Ljava/lang/String;Ljava/lang/String;Ljava/lang/String;)Ljava/lang/String;",
            ),
            fn_ptr: gb_native_remote_delegation_progress_query as *mut std::ffi::c_void,
        },
        jni::NativeMethod {
            name: jni::strings::JNIString::from("nativeMcpAsyncTaskProgressQuery"),
            sig: jni::strings::JNIString::from(
                "(Ljava/lang/String;Ljava/lang/String;Ljava/lang/String;)Ljava/lang/String;",
            ),
            fn_ptr: gb_native_mcp_async_task_progress_query as *mut std::ffi::c_void,
        },
        jni::NativeMethod {
            name: jni::strings::JNIString::from("nativeGatedCloseCallWithCancelMock"),
            sig: jni::strings::JNIString::from(
                "(Ljava/lang/String;Ljava/lang/String;Ljava/lang/String;Ljava/lang/String;Ljava/lang/String;Ljava/lang/String;ZLjava/lang/String;Ljava/lang/String;)Z",
            ),
            fn_ptr: gb_native_close_call_with_cancel_mock as *mut std::ffi::c_void,
        },
    ];
    let _ = env.register_native_methods(CLASS_PATH, &methods);
}

// ---------------------------------------------------------------------------
// Pure-rust helpers (behaviour)
// ---------------------------------------------------------------------------

fn close_call_with_cancel_mock(
    context_handle: &str,
    session_id: &str,
    call_id: &str,
    tool_name: &str,
    host_task_id: &str,
    tool_content: &str,
    assistant_content: &str,
) -> bool {
    let entry = match lookup_context(context_handle) {
        Some(e) => e,
        None => return false,
    };
    use openjiuwen_core::duplexagent::schema::in_flight_delegation_keys::InFlightDelegationKeys;
    use openjiuwen_core::duplexagent::ua::ua_commit_helper::commit_ta_pair;
    use openjiuwen_core::foundation::llm::message::BaseMessage;
    // Mirror Java `GatedToolBargeCancelSupport.GATED_CANCEL_METADATA_KEY`.
    const GATED_CANCEL_METADATA_KEY: &str = "gated_cancel";

    // The synthetic cancel T*A* is a rail-produced mock: it must carry the
    // synthetic/gated_cancel (+ tool_name on the T) metadata so downstream
    // UA matching / anti-duplicate logic treats it as a placeholder close,
    // not a real tool result. Mirrors Java `closeCallWithCancelMock`.
    let mut tool_metadata = serde_json::Map::new();
    tool_metadata.insert(
        InFlightDelegationKeys::METADATA_SYNTHETIC.to_string(),
        serde_json::Value::Bool(true),
    );
    tool_metadata.insert(
        InFlightDelegationKeys::METADATA_TOOL_NAME.to_string(),
        serde_json::Value::String(tool_name.to_string()),
    );
    tool_metadata.insert(
        GATED_CANCEL_METADATA_KEY.to_string(),
        serde_json::Value::Bool(true),
    );
    let mut assistant_metadata = serde_json::Map::new();
    assistant_metadata.insert(
        InFlightDelegationKeys::METADATA_SYNTHETIC.to_string(),
        serde_json::Value::Bool(true),
    );
    assistant_metadata.insert(
        GATED_CANCEL_METADATA_KEY.to_string(),
        serde_json::Value::Bool(true),
    );

    let tool_msg = BaseMessage {
        role: "tool".to_string(),
        content: serde_json::Value::String(tool_content.to_string()),
        name: None,
        tool_call_id: Some(call_id.to_string()),
        tool_calls: None,
        reasoning_content: None,
        metadata: Some(serde_json::Value::Object(tool_metadata)),
    };
    let assistant_msg = BaseMessage {
        role: "assistant".to_string(),
        content: serde_json::Value::String(assistant_content.to_string()),
        name: None,
        tool_call_id: None,
        tool_calls: None,
        reasoning_content: None,
        metadata: Some(serde_json::Value::Object(assistant_metadata)),
    };
    // Task ref = host task id when present, else the gated-cancel fallback —
    // mirrors Java `taskRef = hostTaskId != null ? hostTaskId : "gated-cancel"`.
    let task_ref = if host_task_id.trim().is_empty() {
        "gated-cancel".to_string()
    } else {
        host_task_id.to_string()
    };
    let mut ctx = entry.context.lock().unwrap();
    // Only write the mock when the real tool response has NOT landed yet —
    // mirrors Java `!hasToolResponse(modelContext, callId)` guard.
    if ctx.has_tool_response(call_id) {
        return false;
    }
    crate::TOKIO_RUNTIME.block_on(commit_ta_pair(
        &mut ctx,
        std::slice::from_ref(&tool_msg),
        &assistant_msg,
        &task_ref,
        0,
    ));
    default_registry().complete(session_id, call_id);
    true
}

/// Default cancel copy - mirrors Java `GatedToolCancelTaFormatter.DEFAULT`.
fn default_cancel_text(
    tool_name: &str,
    parked_user_query: &str,
    delegate: bool,
) -> (String, String) {
    let name = tool_name;
    let query_part = if parked_user_query.trim().is_empty() {
        String::new()
    } else {
        format!("「{}」", parked_user_query.trim())
    };
    if delegate {
        (
            format!(
                "[synthetic/gated_cancel] {}{} 已取消，未执行。",
                name, query_part
            ),
            format!("上一轮门控工具 {} 已因用户新请求取消。", name),
        )
    } else {
        (
            format!(
                "[synthetic/gated_cancel] {}{} 已因用户新请求取消，不再等待批准执行。",
                name, query_part
            ),
            format!("已取消上一轮待执行的 {}，先处理您的新问题。", name),
        )
    }
}
