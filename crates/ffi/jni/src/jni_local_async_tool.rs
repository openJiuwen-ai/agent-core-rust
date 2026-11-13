//! JNI bridge for the local async tool runtime (`JniLocalAsyncToolRuntime`).
//!
//! All behaviour (task ledger, state machine, cancellation, merge windows) lives
//! in `openjiuwen_core::duplexagent::local_async`. This module only marshals JSON
//! strings across the JNI boundary.
//!
//! Native methods never call Java back synchronously: task events are published
//! through [`JavaEventSink`], which invokes the static
//! `JniLocalAsyncToolRuntime.dispatchEvent(String)`. The Java side enqueues the
//! event on a single-thread daemon executor, so a slow listener cannot block the
//! Rust caller.

use std::sync::atomic::Ordering;
use std::sync::Arc;

use jni::objects::{JClass, JObject, JString, JValue};
use jni::sys::{jboolean, jint, jlong, jstring, JNI_FALSE, JNI_TRUE};
use jni::JNIEnv;
use serde_json::{json, Value};

use openjiuwen_core::common::exception::BaseError;
use openjiuwen_core::duplexagent::local_async::{
    AsyncToolCompletion, AsyncToolEventSink, AsyncToolFailure, AsyncToolProgress, CancelReason,
    LocalAsyncToolEvent, LocalAsyncToolEventType, LocalAsyncToolService, LocalAsyncToolStatus,
    StartAsyncToolRequest,
};
use openjiuwen_core::runner::duplex_turns::{DuplexTurnRegistry, LateAsyncRoute};

use crate::helpers::{extract_jstring, new_jstring};
use crate::TOKIO_RUNTIME;

const CLASS_PATH: &str = "com/openjiuwen/jni/JniLocalAsyncToolRuntime";
const API_VERSION: i64 = 1;

fn service() -> &'static LocalAsyncToolService {
    LocalAsyncToolService::global()
}

// ---------------------------------------------------------------------------
// JSON helpers
// ---------------------------------------------------------------------------

fn respond(env: &mut JNIEnv, value: Value) -> jstring {
    let text = serde_json::to_string(&value).unwrap_or_else(|_| "{\"ok\":false}".to_string());
    new_jstring(env, &text)
}

fn ok_response(task_id: &str, status: LocalAsyncToolStatus) -> Value {
    json!({
        "ok": true,
        "taskId": task_id,
        "status": status_str(status),
    })
}

fn error_response(code: &str, message: impl Into<String>) -> Value {
    json!({
        "ok": false,
        "error": {
            "code": code,
            "message": message.into(),
        },
    })
}

/// Map a core error back to its stable `LAT_*` code. Core errors carry the code
/// as the message prefix (`"LAT_NOT_FOUND: ..."`).
fn error_from_core(err: &BaseError) -> Value {
    let message = err.message();
    let code = message
        .split_once(':')
        .map(|(code, _)| code.trim())
        .unwrap_or(message);
    error_response(code, message)
}

fn parse_body(raw: String, op: &str) -> Result<Value, Value> {
    serde_json::from_str(&raw)
        .map_err(|e| error_response("LAT_INVALID_REQUEST", format!("invalid {op} JSON: {e}")))
}

fn check_api_version(body: &Value) -> Result<(), Value> {
    match body.get("apiVersion") {
        None | Some(Value::Null) => Ok(()),
        Some(version) if version.as_i64() == Some(API_VERSION) => Ok(()),
        Some(version) => Err(error_response(
            "LAT_UNSUPPORTED_API_VERSION",
            format!("unsupported apiVersion: {version}"),
        )),
    }
}

fn string_field(body: &Value, name: &str) -> Option<String> {
    body.get(name).and_then(Value::as_str).map(str::to_string)
}

fn required_string(body: &Value, name: &str) -> Result<String, Value> {
    match string_field(body, name) {
        Some(text) if !text.trim().is_empty() => Ok(text),
        _ => Err(error_response(
            "LAT_INVALID_REQUEST",
            format!("{name} is required"),
        )),
    }
}

fn status_str(status: LocalAsyncToolStatus) -> &'static str {
    match status {
        LocalAsyncToolStatus::Started => "STARTED",
        LocalAsyncToolStatus::Running => "RUNNING",
        LocalAsyncToolStatus::Completed => "COMPLETED",
        LocalAsyncToolStatus::Failed => "FAILED",
        LocalAsyncToolStatus::Cancelled => "CANCELLED",
        LocalAsyncToolStatus::Late => "LATE",
        LocalAsyncToolStatus::Abandoned => "ABANDONED",
    }
}

fn event_type_str(event_type: LocalAsyncToolEventType) -> &'static str {
    match event_type {
        LocalAsyncToolEventType::Progress => "PROGRESS",
        LocalAsyncToolEventType::Completed => "COMPLETED",
        LocalAsyncToolEventType::Failed => "FAILED",
        LocalAsyncToolEventType::Cancelled => "CANCELLED",
        LocalAsyncToolEventType::Merged => "MERGED",
        LocalAsyncToolEventType::Late => "LATE",
    }
}

// ---------------------------------------------------------------------------
// Native methods
// ---------------------------------------------------------------------------

/// `nativeStart(String requestJson) -> String`
#[no_mangle]
pub extern "system" fn lat_native_start(
    mut env: JNIEnv,
    _class: JClass,
    request_json: JString,
) -> jstring {
    let raw = extract_jstring(&mut env, request_json);
    let body = match parse_body(raw, "start") {
        Ok(body) => body,
        Err(err) => return respond(&mut env, err),
    };
    if let Err(err) = check_api_version(&body) {
        return respond(&mut env, err);
    }

    let request = StartAsyncToolRequest {
        session_id: string_field(&body, "sessionId").unwrap_or_default(),
        agent_id: string_field(&body, "agentId").unwrap_or_else(|| "system-local".to_string()),
        call_id: string_field(&body, "callId").unwrap_or_default(),
        tool_name: string_field(&body, "toolName").unwrap_or_default(),
        user_query: string_field(&body, "userQuery"),
        host_task_id: string_field(&body, "hostTaskId"),
        ua_turn_seq: body.get("uaTurnSeq").and_then(Value::as_i64),
        merge_group_id: string_field(&body, "mergeGroupId"),
        deadline_ms: body.get("deadlineMs").and_then(Value::as_u64),
        payload: body.get("payload").cloned().unwrap_or(Value::Null),
    };

    match TOKIO_RUNTIME.block_on(service().start(request)) {
        Ok(handle) => respond(&mut env, ok_response(&handle.task_id, handle.status)),
        Err(err) => respond(&mut env, error_from_core(&err)),
    }
}

/// `nativeMarkRunning(String taskId) -> String`
#[no_mangle]
pub extern "system" fn lat_native_mark_running(
    mut env: JNIEnv,
    _class: JClass,
    task_id: JString,
) -> jstring {
    let task_id = extract_jstring(&mut env, task_id);
    match TOKIO_RUNTIME.block_on(service().mark_running(&task_id)) {
        Ok(()) => respond(
            &mut env,
            ok_response(&task_id, LocalAsyncToolStatus::Running),
        ),
        Err(err) => respond(&mut env, error_from_core(&err)),
    }
}

/// `nativeComplete(String completionJson) -> String`
#[no_mangle]
pub extern "system" fn lat_native_complete(
    mut env: JNIEnv,
    _class: JClass,
    completion_json: JString,
) -> jstring {
    let raw = extract_jstring(&mut env, completion_json);
    let body = match parse_body(raw, "complete") {
        Ok(body) => body,
        Err(err) => return respond(&mut env, err),
    };
    if let Err(err) = check_api_version(&body) {
        return respond(&mut env, err);
    }
    let task_id = match required_string(&body, "taskId") {
        Ok(task_id) => task_id,
        Err(err) => return respond(&mut env, err),
    };

    let completion = AsyncToolCompletion {
        task_id: task_id.clone(),
        result: body.get("result").cloned().unwrap_or(Value::Null),
        result_type: string_field(&body, "resultType"),
        metadata: body
            .get("metadata")
            .and_then(Value::as_object)
            .cloned()
            .unwrap_or_default(),
    };

    match TOKIO_RUNTIME.block_on(service().complete(completion)) {
        Ok(()) => {
            let status = TOKIO_RUNTIME
                .block_on(service().status(&task_id))
                .unwrap_or(LocalAsyncToolStatus::Completed);
            respond(&mut env, ok_response(&task_id, status))
        }
        Err(err) => respond(&mut env, error_from_core(&err)),
    }
}

/// `nativeFail(String failureJson) -> String`
#[no_mangle]
pub extern "system" fn lat_native_fail(
    mut env: JNIEnv,
    _class: JClass,
    failure_json: JString,
) -> jstring {
    let raw = extract_jstring(&mut env, failure_json);
    let body = match parse_body(raw, "fail") {
        Ok(body) => body,
        Err(err) => return respond(&mut env, err),
    };
    if let Err(err) = check_api_version(&body) {
        return respond(&mut env, err);
    }
    let task_id = match required_string(&body, "taskId") {
        Ok(task_id) => task_id,
        Err(err) => return respond(&mut env, err),
    };

    let failure = AsyncToolFailure {
        task_id: task_id.clone(),
        code: string_field(&body, "code").unwrap_or_else(|| "DA_ERROR".to_string()),
        message: string_field(&body, "message").unwrap_or_default(),
        retryable: body
            .get("retryable")
            .and_then(Value::as_bool)
            .unwrap_or(false),
    };

    match TOKIO_RUNTIME.block_on(service().fail(failure)) {
        Ok(()) => {
            let status = TOKIO_RUNTIME
                .block_on(service().status(&task_id))
                .unwrap_or(LocalAsyncToolStatus::Failed);
            respond(&mut env, ok_response(&task_id, status))
        }
        Err(err) => respond(&mut env, error_from_core(&err)),
    }
}

/// `nativeProgress(String progressJson) -> void`
#[no_mangle]
pub extern "system" fn lat_native_progress(
    mut env: JNIEnv,
    _class: JClass,
    progress_json: JString,
) {
    let raw = extract_jstring(&mut env, progress_json);
    let body = match parse_body(raw, "progress") {
        Ok(body) => body,
        Err(err) => {
            log::warn!("[local-async] progress rejected: {}", err);
            return;
        }
    };
    if let Err(err) = check_api_version(&body) {
        log::warn!("[local-async] progress rejected: {}", err);
        return;
    }
    let task_id = match required_string(&body, "taskId") {
        Ok(task_id) => task_id,
        Err(err) => {
            log::warn!("[local-async] progress rejected: {}", err);
            return;
        }
    };
    let progress = AsyncToolProgress {
        task_id: task_id.clone(),
        stage: string_field(&body, "stage").unwrap_or_else(|| "working".to_string()),
        message: string_field(&body, "message"),
        payload: body.get("payload").cloned().unwrap_or(Value::Null),
        seq: body.get("seq").and_then(Value::as_u64),
    };
    if let Err(err) = TOKIO_RUNTIME.block_on(service().progress(progress)) {
        log::debug!(
            "[local-async] progress ignored taskId={} error={}",
            task_id,
            err.message()
        );
    }
}

/// `nativeCancel(String taskId) -> boolean`
#[no_mangle]
pub extern "system" fn lat_native_cancel(
    mut env: JNIEnv,
    _class: JClass,
    task_id: JString,
) -> jboolean {
    let task_id = extract_jstring(&mut env, task_id);
    match TOKIO_RUNTIME.block_on(service().cancel(&task_id, CancelReason::Explicit)) {
        Ok(true) => JNI_TRUE,
        _ => JNI_FALSE,
    }
}

/// `nativeIsCancelled(String taskId) -> boolean`
#[no_mangle]
pub extern "system" fn lat_native_is_cancelled(
    mut env: JNIEnv,
    _class: JClass,
    task_id: JString,
) -> jboolean {
    let task_id = extract_jstring(&mut env, task_id);
    if TOKIO_RUNTIME.block_on(service().is_cancelled(&task_id)) {
        JNI_TRUE
    } else {
        JNI_FALSE
    }
}

/// `nativeCancelBySession(String sessionId) -> int`
#[no_mangle]
pub extern "system" fn lat_native_cancel_by_session(
    mut env: JNIEnv,
    _class: JClass,
    session_id: JString,
) -> jint {
    let session_id = extract_jstring(&mut env, session_id);
    match TOKIO_RUNTIME
        .block_on(service().cancel_by_session(&session_id, CancelReason::UserBargeIn))
    {
        Ok(count) => count.min(jint::MAX as usize) as jint,
        Err(_) => 0,
    }
}

/// `nativeCancelByCallId(String sessionId, String callId) -> boolean`
#[no_mangle]
pub extern "system" fn lat_native_cancel_by_call_id(
    mut env: JNIEnv,
    _class: JClass,
    session_id: JString,
    call_id: JString,
) -> jboolean {
    let session_id = extract_jstring(&mut env, session_id);
    let call_id = extract_jstring(&mut env, call_id);
    match TOKIO_RUNTIME.block_on(service().cancel_by_call_id(
        &session_id,
        &call_id,
        CancelReason::UserBargeIn,
    )) {
        Ok(true) => JNI_TRUE,
        _ => JNI_FALSE,
    }
}

/// `nativeCancelByGroup(String sessionId, String groupId) -> int`
#[no_mangle]
pub extern "system" fn lat_native_cancel_by_group(
    mut env: JNIEnv,
    _class: JClass,
    session_id: JString,
    group_id: JString,
) -> jint {
    let session_id = extract_jstring(&mut env, session_id);
    let group_id = extract_jstring(&mut env, group_id);
    match TOKIO_RUNTIME.block_on(service().cancel_by_group(
        &session_id,
        &group_id,
        CancelReason::UserBargeIn,
    )) {
        Ok(count) => count.min(jint::MAX as usize) as jint,
        Err(_) => 0,
    }
}

/// `nativeListOpen(String sessionId) -> String` (JSON array)
#[no_mangle]
pub extern "system" fn lat_native_list_open(
    mut env: JNIEnv,
    _class: JClass,
    session_id: JString,
) -> jstring {
    let session_id = extract_jstring(&mut env, session_id);
    let open = TOKIO_RUNTIME.block_on(service().list_open(&session_id));
    let array: Vec<Value> = open
        .into_iter()
        .map(|snapshot| {
            json!({
                "taskId": snapshot.task_id,
                "callId": snapshot.call_id,
                "status": status_str(snapshot.status),
                "mergeGroupId": snapshot.merge_group_id,
                "startedAt": snapshot.started_at_ms,
                "deadlineMs": snapshot.deadline_ms,
            })
        })
        .collect();
    respond(&mut env, Value::Array(array))
}

/// `nativeStatus(String taskId) -> String`
#[no_mangle]
pub extern "system" fn lat_native_status(
    mut env: JNIEnv,
    _class: JClass,
    task_id: JString,
) -> jstring {
    let task_id = extract_jstring(&mut env, task_id);
    match TOKIO_RUNTIME.block_on(service().status(&task_id)) {
        Some(status) => respond(&mut env, ok_response(&task_id, status)),
        None => respond(
            &mut env,
            error_response("LAT_NOT_FOUND", format!("unknown taskId: {task_id}")),
        ),
    }
}

/// `nativeReleaseSession(String sessionId) -> void`
#[no_mangle]
pub extern "system" fn lat_native_release_session(
    mut env: JNIEnv,
    _class: JClass,
    session_id: JString,
) {
    let session_id = extract_jstring(&mut env, session_id);
    if let Err(err) = TOKIO_RUNTIME.block_on(service().release_session(&session_id)) {
        log::warn!(
            "[local-async] releaseSession failed sessionId={} error={}",
            session_id,
            err.message()
        );
    }
}

/// `nativeSweep(long nowMs) -> int` — converge deadlines/TTL. Java schedules
/// this periodically so `deadlineMs` is enforced even when a worker is blocked.
#[no_mangle]
pub extern "system" fn lat_native_sweep(
    _env: JNIEnv,
    _class: JClass,
    now_ms: jlong,
) -> jint {
    let changed = TOKIO_RUNTIME.block_on(service().sweep(now_ms));
    let merged = TOKIO_RUNTIME.block_on(service().sweep_merges(now_ms));
    (changed + merged).min(jint::MAX as usize) as jint
}

/// `nativeSetListenerEnabled(boolean enabled) -> void`
#[no_mangle]
pub extern "system" fn lat_native_set_listener_enabled(
    _env: JNIEnv,
    _class: JClass,
    enabled: jboolean,
) {
    let sink: Option<Arc<dyn AsyncToolEventSink>> = if enabled != JNI_FALSE {
        Some(Arc::new(JavaEventSink))
    } else {
        None
    };
    service().set_event_sink(sink);
}

// ---------------------------------------------------------------------------
// Event delivery (Rust -> Java)
// ---------------------------------------------------------------------------

struct JavaEventSink;

impl AsyncToolEventSink for JavaEventSink {
    fn publish(&self, event: LocalAsyncToolEvent) {
        // A local async DA result that completes after its turn was superseded
        // is merged into the running successor's next model call instead of
        // being dispatched as a separate U* broadcast.
        if route_late_event(&event) {
            return;
        }
        let payload = event_to_json(&event).to_string();
        let vm_ptr = crate::JVM_RAW.load(Ordering::SeqCst);
        if vm_ptr.is_null() {
            return;
        }
        let vm = match unsafe { jni::JavaVM::from_raw(vm_ptr) } {
            Ok(vm) => vm,
            Err(e) => {
                log::warn!("[local-async] failed to reconstruct JavaVM: {}", e);
                return;
            }
        };
        let mut env = match vm.attach_current_thread_permanently() {
            Ok(env) => env,
            Err(e) => {
                log::warn!("[local-async] failed to attach JVM thread: {}", e);
                return;
            }
        };
        let class = match crate::helpers::find_class(&mut env, CLASS_PATH) {
            Ok(class) => class,
            Err(e) => {
                let _ = env.exception_clear();
                log::warn!("[local-async] class {} not found: {}", CLASS_PATH, e);
                return;
            }
        };
        let event_jstr = match env.new_string(&payload) {
            Ok(value) => value,
            Err(e) => {
                log::warn!("[local-async] failed to create event string: {}", e);
                return;
            }
        };
        let event_obj = JObject::from(event_jstr);
        if let Err(e) = env.call_static_method(
            class,
            "dispatchEvent",
            "(Ljava/lang/String;)V",
            &[JValue::Object(&event_obj)],
        ) {
            let _ = env.exception_clear();
            log::warn!("[local-async] dispatchEvent failed: {}", e);
        }
    }
}

/// Route a completed merge group into the duplex turn runtime.
///
/// Returns `true` when the event was consumed (queued for the successor's
/// merge rail, or suppressed after an explicit cancel) and must not be
/// dispatched to Java. `false` keeps the existing one-speak `MERGED` -> `U*`
/// behavior.
fn route_late_event(event: &LocalAsyncToolEvent) -> bool {
    if event.event_type != LocalAsyncToolEventType::Merged {
        return false;
    }
    let Some(group_id) = event.merge_group_id.as_deref() else {
        return false;
    };
    let payload = &event.payload;
    let tool_name = payload
        .get("toolName")
        .and_then(Value::as_str)
        .unwrap_or("tool");
    let user_query = payload.get("userQuery").and_then(Value::as_str);
    let Some(merged) = payload
        .get("mergedResult")
        .and_then(|value| value.get("merged"))
        .and_then(Value::as_array)
    else {
        return false;
    };
    let mut outputs: Vec<(String, String)> = Vec::new();
    for entry in merged {
        let Some(call_id) = entry.get("callId").and_then(Value::as_str) else {
            continue;
        };
        // LocalDaTool encodes `<model tool-call id>#<unique suffix>` so the
        // ledger id is unique even when a provider reuses `call_0`. The merge
        // rail patches the transcript row by the model-facing id.
        let host_call_id = call_id
            .split_once('#')
            .map(|(host, _)| host)
            .unwrap_or(call_id);
        if let Some(text) = merged_entry_text(entry.get("result").unwrap_or(&Value::Null)) {
            outputs.push((host_call_id.to_string(), text));
        }
    }
    if outputs.is_empty() {
        return false;
    }
    match DuplexTurnRegistry::global().route_late_async_result(
        &event.session_id,
        group_id,
        tool_name,
        user_query,
        &outputs,
    ) {
        LateAsyncRoute::MergeQueued => {
            log::info!(
                "[duplex-turn] local-async merged result queued for successor \
                 session={} group={} calls={}",
                event.session_id,
                group_id,
                outputs.len()
            );
            true
        }
        LateAsyncRoute::Suppressed => {
            log::info!(
                "[duplex-turn] local-async merged result suppressed \
                 session={} group={}",
                event.session_id,
                group_id
            );
            true
        }
        LateAsyncRoute::NotRouted => false,
    }
}

fn merged_entry_text(result: &Value) -> Option<String> {
    if let Some(output) = result.get("output").and_then(Value::as_str) {
        return Some(output.to_string());
    }
    if let Some(error) = result.get("error") {
        let code = error.get("code").and_then(Value::as_str).unwrap_or("");
        let message = error.get("message").and_then(Value::as_str).unwrap_or("");
        let text = format!("[失败] {code} {message}").trim().to_string();
        return Some(text);
    }
    if let Some(status) = result.get("status").and_then(Value::as_str) {
        return Some(format!("[{status}]"));
    }
    if result.is_null() {
        return None;
    }
    Some(result.to_string())
}

fn event_to_json(event: &LocalAsyncToolEvent) -> Value {
    json!({
        "apiVersion": API_VERSION,
        "type": event_type_str(event.event_type),
        "taskId": event.task_id.clone(),
        "sessionId": event.session_id.clone(),
        "mergeGroupId": event.merge_group_id.clone(),
        "windowId": event.window_id.clone(),
        "leaderCallId": event.leader_call_id.clone(),
        "payload": event.payload.clone(),
        "tsMs": event.ts_ms,
    })
}

// ---------------------------------------------------------------------------
// Registration
// ---------------------------------------------------------------------------

/// Register `JniLocalAsyncToolRuntime` natives — called from `JNI_OnLoad`.
pub fn register_local_async_tool_methods(env: &mut JNIEnv) {
    let methods = [
        jni::NativeMethod {
            name: jni::strings::JNIString::from("nativeStart"),
            sig: jni::strings::JNIString::from("(Ljava/lang/String;)Ljava/lang/String;"),
            fn_ptr: lat_native_start as *mut std::ffi::c_void,
        },
        jni::NativeMethod {
            name: jni::strings::JNIString::from("nativeMarkRunning"),
            sig: jni::strings::JNIString::from("(Ljava/lang/String;)Ljava/lang/String;"),
            fn_ptr: lat_native_mark_running as *mut std::ffi::c_void,
        },
        jni::NativeMethod {
            name: jni::strings::JNIString::from("nativeComplete"),
            sig: jni::strings::JNIString::from("(Ljava/lang/String;)Ljava/lang/String;"),
            fn_ptr: lat_native_complete as *mut std::ffi::c_void,
        },
        jni::NativeMethod {
            name: jni::strings::JNIString::from("nativeFail"),
            sig: jni::strings::JNIString::from("(Ljava/lang/String;)Ljava/lang/String;"),
            fn_ptr: lat_native_fail as *mut std::ffi::c_void,
        },
        jni::NativeMethod {
            name: jni::strings::JNIString::from("nativeProgress"),
            sig: jni::strings::JNIString::from("(Ljava/lang/String;)V"),
            fn_ptr: lat_native_progress as *mut std::ffi::c_void,
        },
        jni::NativeMethod {
            name: jni::strings::JNIString::from("nativeCancel"),
            sig: jni::strings::JNIString::from("(Ljava/lang/String;)Z"),
            fn_ptr: lat_native_cancel as *mut std::ffi::c_void,
        },
        jni::NativeMethod {
            name: jni::strings::JNIString::from("nativeIsCancelled"),
            sig: jni::strings::JNIString::from("(Ljava/lang/String;)Z"),
            fn_ptr: lat_native_is_cancelled as *mut std::ffi::c_void,
        },
        jni::NativeMethod {
            name: jni::strings::JNIString::from("nativeCancelBySession"),
            sig: jni::strings::JNIString::from("(Ljava/lang/String;)I"),
            fn_ptr: lat_native_cancel_by_session as *mut std::ffi::c_void,
        },
        jni::NativeMethod {
            name: jni::strings::JNIString::from("nativeCancelByCallId"),
            sig: jni::strings::JNIString::from("(Ljava/lang/String;Ljava/lang/String;)Z"),
            fn_ptr: lat_native_cancel_by_call_id as *mut std::ffi::c_void,
        },
        jni::NativeMethod {
            name: jni::strings::JNIString::from("nativeCancelByGroup"),
            sig: jni::strings::JNIString::from("(Ljava/lang/String;Ljava/lang/String;)I"),
            fn_ptr: lat_native_cancel_by_group as *mut std::ffi::c_void,
        },
        jni::NativeMethod {
            name: jni::strings::JNIString::from("nativeListOpen"),
            sig: jni::strings::JNIString::from("(Ljava/lang/String;)Ljava/lang/String;"),
            fn_ptr: lat_native_list_open as *mut std::ffi::c_void,
        },
        jni::NativeMethod {
            name: jni::strings::JNIString::from("nativeStatus"),
            sig: jni::strings::JNIString::from("(Ljava/lang/String;)Ljava/lang/String;"),
            fn_ptr: lat_native_status as *mut std::ffi::c_void,
        },
        jni::NativeMethod {
            name: jni::strings::JNIString::from("nativeReleaseSession"),
            sig: jni::strings::JNIString::from("(Ljava/lang/String;)V"),
            fn_ptr: lat_native_release_session as *mut std::ffi::c_void,
        },
        jni::NativeMethod {
            name: jni::strings::JNIString::from("nativeSweep"),
            sig: jni::strings::JNIString::from("(J)I"),
            fn_ptr: lat_native_sweep as *mut std::ffi::c_void,
        },
        jni::NativeMethod {
            name: jni::strings::JNIString::from("nativeSetListenerEnabled"),
            sig: jni::strings::JNIString::from("(Z)V"),
            fn_ptr: lat_native_set_listener_enabled as *mut std::ffi::c_void,
        },
    ];

    env.register_native_methods(CLASS_PATH, &methods)
        .unwrap_or_else(|e| {
            log::error!(
                "Failed to register JniLocalAsyncToolRuntime native methods: {}",
                e
            )
        });
}
