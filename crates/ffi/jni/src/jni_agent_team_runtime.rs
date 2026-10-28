//! JNI bridge for the async team runtime (`JniAgentTeamRuntime`).
//!
//! All behaviour (per-session ledger, state machine, cancellation, late results,
//! merged broadcast) lives in `openjiuwen_core::multi_agent::execution`. This
//! module only marshals JSON strings across the JNI boundary and forwards events
//! to Java.
//!
//! Native methods never call Java back synchronously: team events are published
//! through [`JavaTeamEventSink`], which invokes the static
//! `JniAgentTeamRuntime.dispatchEvent(String)`. The Java side enqueues the event
//! on a single-thread daemon executor, so a slow listener cannot block the Rust
//! caller.
//!
//! `nativeStart` stamps its `sessionId` into `message.conversation_id`: the
//! ledger keys turns by session, and the team derives its own session id from
//! `conversation_id`. Keeping them equal is what lets the runner bridge
//! (`TeamExecutionObserver`) correlate supervisor/worker callbacks with the
//! turn.

use std::sync::atomic::Ordering;
use std::sync::Arc;

use async_trait::async_trait;
use jni::objects::{JClass, JObject, JString, JValue};
use jni::sys::{jboolean, jint, jlong, jstring, JNI_FALSE, JNI_TRUE};
use jni::JNIEnv;
use serde_json::{json, Value};

use openjiuwen_core::common::exception::BaseError;
use openjiuwen_core::multi_agent::execution::{
    TeamCancelReason, TeamEventSink, TeamExecutionEvent, TeamExecutionService,
    TeamExecutionSnapshot, TeamExecutionStatus, TeamRunner, TeamStartRequest,
};

use crate::helpers::{extract_jstring, new_jstring};
use crate::jni_multi_agent::{get_entry, TeamEntry};
use crate::TOKIO_RUNTIME;

const CLASS_PATH: &str = "com/openjiuwen/jni/JniAgentTeamRuntime";
const API_VERSION: i64 = 1;

fn service() -> &'static TeamExecutionService {
    TeamExecutionService::global()
}

// ---------------------------------------------------------------------------
// JSON helpers
// ---------------------------------------------------------------------------

fn respond(env: &mut JNIEnv, value: Value) -> jstring {
    let text = serde_json::to_string(&value).unwrap_or_else(|_| "{\"ok\":false}".to_string());
    new_jstring(env, &text)
}

fn ok_response(fields: Value) -> Value {
    let mut map = match fields {
        Value::Object(map) => map,
        other => {
            let mut map = serde_json::Map::new();
            map.insert("value".to_string(), other);
            map
        }
    };
    map.insert("ok".to_string(), json!(true));
    Value::Object(map)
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

/// Map a core error back to its stable `TEAM_*` code. Core errors carry the
/// code as the message prefix (`"TEAM_BUSY: ..."`).
fn error_from_core(err: &BaseError) -> Value {
    let message = err.message();
    let code = message
        .split_once(':')
        .map(|(code, _)| code.trim())
        .unwrap_or(message);
    error_response(code, message)
}

fn status_str(status: TeamExecutionStatus) -> &'static str {
    match status {
        TeamExecutionStatus::Accepted => "ACCEPTED",
        TeamExecutionStatus::Running => "RUNNING",
        TeamExecutionStatus::Completed => "COMPLETED",
        TeamExecutionStatus::Failed => "FAILED",
        TeamExecutionStatus::Cancelled => "CANCELLED",
        TeamExecutionStatus::Late => "LATE",
    }
}

fn snapshot_json(snapshot: &TeamExecutionSnapshot) -> Value {
    json!({
        "taskId": snapshot.task_id,
        "teamId": snapshot.team_id,
        "sessionId": snapshot.session_id,
        "status": status_str(snapshot.status),
        "startedAtMs": snapshot.started_at_ms,
        "deadlineMs": snapshot.deadline_ms,
    })
}

// ---------------------------------------------------------------------------
// Team runner
// ---------------------------------------------------------------------------

/// Routes a ledger turn into the live team instance owned by `JniMultiAgent`.
struct JniTeamRunner {
    entry: Arc<TeamEntry>,
}

#[async_trait]
impl TeamRunner for JniTeamRunner {
    async fn run(&self, _session_id: &str, message: Value) -> Result<Value, BaseError> {
        // `TeamEntry::invoke` owns the team lock and uses `message`'s
        // conversation_id as the team session id (stamped by nativeStart).
        self.entry.invoke(message).await
    }

    async fn on_cancelled(&self, session_id: &str) {
        self.entry.cleanup_session(session_id).await;
    }
}

fn handle_from(raw: jlong) -> Option<u64> {
    if raw <= 0 {
        None
    } else {
        Some(raw as u64)
    }
}

// ---------------------------------------------------------------------------
// Native methods
// ---------------------------------------------------------------------------

/// `nativeStart(long teamHandle, String sessionId, String messageJson) -> String`
#[no_mangle]
pub extern "system" fn agent_team_native_start(
    mut env: JNIEnv,
    _class: JClass,
    team_handle: jlong,
    session_id: JString,
    message_json: JString,
) -> jstring {
    let session_id = extract_jstring(&mut env, session_id);
    if session_id.trim().is_empty() {
        return respond(
            &mut env,
            error_response("TEAM_INVALID_REQUEST", "sessionId is required"),
        );
    }

    let raw = extract_jstring(&mut env, message_json);
    let mut message: Value = match serde_json::from_str(&raw) {
        Ok(message) => message,
        Err(error) => {
            return respond(
                &mut env,
                error_response(
                    "TEAM_INVALID_REQUEST",
                    format!("messageJson is invalid: {error}"),
                ),
            )
        }
    };
    let Some(body) = message.as_object_mut() else {
        return respond(
            &mut env,
            error_response("TEAM_INVALID_REQUEST", "messageJson must be a JSON object"),
        );
    };

    let Some(team_handle) = handle_from(team_handle) else {
        return respond(
            &mut env,
            error_response("TEAM_INVALID_REQUEST", "unknown team handle"),
        );
    };
    let Some(entry) = get_entry(team_handle) else {
        return respond(
            &mut env,
            error_response("TEAM_INVALID_REQUEST", "unknown team handle"),
        );
    };

    // The ledger session and the team session must be the same: the executor
    // bridge looks turns up by `session.get_session_id()`.
    body.insert(
        "conversation_id".to_string(),
        Value::String(session_id.clone()),
    );

    let request =
        TeamStartRequest::new(entry.team_id(), session_id, entry.supervisor_id(), message);
    match service().start(Arc::new(JniTeamRunner { entry }), request) {
        Ok(handle) => {
            let task_id = handle.task_id.clone();
            TOKIO_RUNTIME.spawn(async move {
                service().run_task(&task_id).await;
            });
            respond(
                &mut env,
                ok_response(json!({
                    "taskId": handle.task_id,
                    "status": status_str(handle.status),
                })),
            )
        }
        Err(error) => respond(&mut env, error_from_core(&error)),
    }
}

/// `nativeCancel(String taskId) -> boolean`
///
/// Returns `false` for an already-terminal or unknown task (first cancel wins).
#[no_mangle]
pub extern "system" fn agent_team_native_cancel(
    mut env: JNIEnv,
    _class: JClass,
    task_id: JString,
) -> jboolean {
    let task_id = extract_jstring(&mut env, task_id);
    match service().cancel(&task_id, TeamCancelReason::Explicit) {
        Ok(cancelled) => {
            if cancelled {
                JNI_TRUE
            } else {
                JNI_FALSE
            }
        }
        Err(_) => JNI_FALSE,
    }
}

/// `nativeStatus(String taskId) -> String`
#[no_mangle]
pub extern "system" fn agent_team_native_status(
    mut env: JNIEnv,
    _class: JClass,
    task_id: JString,
) -> jstring {
    let task_id = extract_jstring(&mut env, task_id);
    match service().status(&task_id) {
        Some(status) => respond(
            &mut env,
            ok_response(json!({
                "taskId": task_id,
                "status": status_str(status),
            })),
        ),
        None => respond(
            &mut env,
            error_response("LAT_TEAM_NOT_FOUND", format!("unknown taskId: {task_id}")),
        ),
    }
}

/// `nativeListOpen(String sessionId) -> String`
#[no_mangle]
pub extern "system" fn agent_team_native_list_open(
    mut env: JNIEnv,
    _class: JClass,
    session_id: JString,
) -> jstring {
    let session_id = extract_jstring(&mut env, session_id);
    let tasks: Vec<Value> = service()
        .list_open(&session_id)
        .iter()
        .map(snapshot_json)
        .collect();
    respond(&mut env, ok_response(json!({ "tasks": tasks })))
}

/// `nativeReleaseSession(String sessionId) -> void`
#[no_mangle]
pub extern "system" fn agent_team_native_release_session(
    mut env: JNIEnv,
    _class: JClass,
    session_id: JString,
) {
    let session_id = extract_jstring(&mut env, session_id);
    if let Err(error) = service().release_session(&session_id) {
        log::warn!(
            "[agent-team] releaseSession failed sessionId={} error={}",
            session_id,
            error.message()
        );
    }
}

/// `nativeSweep(long nowMs) -> int` — converge deadlines/TTL. Java schedules
/// this periodically so deadlines are enforced even when a team run blocks.
#[no_mangle]
pub extern "system" fn agent_team_native_sweep(
    _env: JNIEnv,
    _class: JClass,
    now_ms: jlong,
) -> jint {
    service().sweep(now_ms).min(jint::MAX as usize) as jint
}

/// `nativeSetListenerEnabled(boolean enabled) -> void`
#[no_mangle]
pub extern "system" fn agent_team_native_set_listener_enabled(
    _env: JNIEnv,
    _class: JClass,
    enabled: jboolean,
) {
    let sink: Option<Arc<dyn TeamEventSink>> = if enabled != JNI_FALSE {
        Some(Arc::new(JavaTeamEventSink))
    } else {
        None
    };
    service().set_event_sink(sink);
}

// ---------------------------------------------------------------------------
// Event delivery (Rust -> Java)
// ---------------------------------------------------------------------------

struct JavaTeamEventSink;

impl TeamEventSink for JavaTeamEventSink {
    fn publish(&self, event: TeamExecutionEvent) {
        let payload = event_to_json(&event).to_string();
        let vm_ptr = crate::JVM_RAW.load(Ordering::SeqCst);
        if vm_ptr.is_null() {
            return;
        }
        let vm = match unsafe { jni::JavaVM::from_raw(vm_ptr) } {
            Ok(vm) => vm,
            Err(error) => {
                log::warn!("[agent-team] failed to reconstruct JavaVM: {}", error);
                return;
            }
        };
        let mut env = match vm.attach_current_thread_permanently() {
            Ok(env) => env,
            Err(error) => {
                log::warn!("[agent-team] failed to attach JVM thread: {}", error);
                return;
            }
        };
        let class = match crate::helpers::find_class(&mut env, CLASS_PATH) {
            Ok(class) => class,
            Err(error) => {
                let _ = env.exception_clear();
                log::warn!("[agent-team] class {} not found: {}", CLASS_PATH, error);
                return;
            }
        };
        let event_jstr = match env.new_string(&payload) {
            Ok(value) => value,
            Err(error) => {
                log::warn!("[agent-team] failed to create event string: {}", error);
                return;
            }
        };
        let event_obj = JObject::from(event_jstr);
        if let Err(error) = env.call_static_method(
            class,
            "dispatchEvent",
            "(Ljava/lang/String;)V",
            &[JValue::Object(&event_obj)],
        ) {
            let _ = env.exception_clear();
            log::warn!("[agent-team] dispatchEvent failed: {}", error);
        }
    }
}

fn event_to_json(event: &TeamExecutionEvent) -> Value {
    json!({
        "apiVersion": API_VERSION,
        "type": event.event_type.as_str(),
        "taskId": event.task_id,
        "teamId": event.team_id,
        "sessionId": event.session_id,
        "agentId": event.agent_id,
        "role": event.role,
        "payload": event.payload,
        "tsMs": event.ts_ms,
    })
}

// ---------------------------------------------------------------------------
// Registration
// ---------------------------------------------------------------------------

/// Register `JniAgentTeamRuntime` natives — called from `JNI_OnLoad`.
pub fn register_agent_team_runtime_methods(env: &mut JNIEnv) {
    let methods = [
        jni::NativeMethod {
            name: jni::strings::JNIString::from("nativeStart"),
            sig: jni::strings::JNIString::from(
                "(JLjava/lang/String;Ljava/lang/String;)Ljava/lang/String;",
            ),
            fn_ptr: agent_team_native_start as *mut std::ffi::c_void,
        },
        jni::NativeMethod {
            name: jni::strings::JNIString::from("nativeCancel"),
            sig: jni::strings::JNIString::from("(Ljava/lang/String;)Z"),
            fn_ptr: agent_team_native_cancel as *mut std::ffi::c_void,
        },
        jni::NativeMethod {
            name: jni::strings::JNIString::from("nativeStatus"),
            sig: jni::strings::JNIString::from("(Ljava/lang/String;)Ljava/lang/String;"),
            fn_ptr: agent_team_native_status as *mut std::ffi::c_void,
        },
        jni::NativeMethod {
            name: jni::strings::JNIString::from("nativeListOpen"),
            sig: jni::strings::JNIString::from("(Ljava/lang/String;)Ljava/lang/String;"),
            fn_ptr: agent_team_native_list_open as *mut std::ffi::c_void,
        },
        jni::NativeMethod {
            name: jni::strings::JNIString::from("nativeReleaseSession"),
            sig: jni::strings::JNIString::from("(Ljava/lang/String;)V"),
            fn_ptr: agent_team_native_release_session as *mut std::ffi::c_void,
        },
        jni::NativeMethod {
            name: jni::strings::JNIString::from("nativeSweep"),
            sig: jni::strings::JNIString::from("(J)I"),
            fn_ptr: agent_team_native_sweep as *mut std::ffi::c_void,
        },
        jni::NativeMethod {
            name: jni::strings::JNIString::from("nativeSetListenerEnabled"),
            sig: jni::strings::JNIString::from("(Z)V"),
            fn_ptr: agent_team_native_set_listener_enabled as *mut std::ffi::c_void,
        },
    ];

    env.register_native_methods(CLASS_PATH, &methods)
        .unwrap_or_else(|error| {
            log::error!(
                "Failed to register JniAgentTeamRuntime native methods: {}",
                error
            )
        });
}
