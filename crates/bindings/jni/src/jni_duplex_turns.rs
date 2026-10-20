//! JNI bridge for the duplex turn runtime (`JniDuplexTurnRuntime`, P5).
//!
//! All turn lifecycle/state lives in
//! `openjiuwen_core::runner::duplex_turns::DuplexTurnRegistry`. This module
//! supplies the executor that runs a turn through the live team handle and
//! marshals `TURN_*` events to Java.
//!
//! Unlike the react async runtime (`JniAgentTeamRuntime`), duplex turns share
//! the live team through a read lock (`HierarchicalTeam::invoke_shared`), so
//! several turns may be in flight for one session. Each turn gets its own
//! `session#turnId` team session, stamped into `message.conversation_id`; the
//! turn id is also stamped as `team.turnId` so P2P worker metadata can carry
//! it (P3/P4).

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, OnceLock};

use async_trait::async_trait;
use jni::objects::{JClass, JObject, JString, JValue};
use jni::sys::{jboolean, jint, jlong, jstring, JNI_FALSE, JNI_TRUE};
use jni::JNIEnv;
use serde_json::{json, Value};

use openjiuwen_core::common::exception::BaseError;
use openjiuwen_core::multi_agent::teams::AgentRuntime;
use openjiuwen_core::runner::duplex_team::{
    cancel_duplex_workers_for_turn, forward_progress_event_to_team_events,
    send_input_to_duplex_agent, set_global_progress_sink, DuplexProgressSink,
};
use openjiuwen_core::runner::duplex_turns::{
    forward_turn_event_to_team_events, DuplexTurnContext, DuplexTurnEventSink, DuplexTurnExecutor,
    DuplexTurnRegistry, DuplexTurnSnapshot, DuplexTurnStartRequest, TEAM_TURN_ID_KEY,
};

use crate::helpers::{extract_jstring, find_class, new_jstring};
use crate::jni_multi_agent::{get_entry, DuplexSupervisorHandle, TeamEntry};
use crate::TOKIO_RUNTIME;

const CLASS_PATH: &str = "com/openjiuwen/jni/JniDuplexTurnRuntime";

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

fn error_from_core(error: &BaseError) -> Value {
    let message = error.message();
    let code = message
        .split_once(':')
        .map(|(code, _)| code.trim())
        .unwrap_or(message);
    error_response(code, message)
}

fn snapshot_json(snapshot: &DuplexTurnSnapshot) -> Value {
    serde_json::to_value(snapshot).unwrap_or(Value::Null)
}

fn handle_from(raw: jlong) -> Option<u64> {
    if raw <= 0 {
        None
    } else {
        Some(raw as u64)
    }
}

// ---------------------------------------------------------------------------
// Turn executor
// ---------------------------------------------------------------------------

/// Runs one duplex turn through the live team handle. Read-locks the team so
/// concurrent turns share it; react teams are rejected before this point.
struct JniDuplexTurnExecutor {
    entry: Arc<TeamEntry>,
    supervisor: DuplexSupervisorHandle,
    timeout: Option<f64>,
}

#[async_trait]
impl DuplexTurnExecutor for JniDuplexTurnExecutor {
    async fn run_turn(&self, context: DuplexTurnContext) -> Result<Value, BaseError> {
        let mut message = context.message;
        if let Some(object) = message.as_object_mut() {
            object.insert(
                "conversation_id".to_string(),
                Value::String(context.turn_session_id.clone()),
            );
            object.insert(
                TEAM_TURN_ID_KEY.to_string(),
                Value::String(context.turn_id.clone()),
            );
        }
        self.entry.invoke_shared(message, self.timeout).await
    }

    async fn send_input(
        &self,
        context: &DuplexTurnContext,
        message: Value,
    ) -> Result<(), BaseError> {
        let mut message = message;
        if let Some(object) = message.as_object_mut() {
            object.insert(
                TEAM_TURN_ID_KEY.to_string(),
                Value::String(context.turn_id.clone()),
            );
        }
        send_input_to_duplex_agent(
            &self.supervisor.agent,
            &self.supervisor.agent_id,
            &context.turn_session_id,
            Some(&context.turn_id),
            message,
        )
        .await
    }

    async fn cancel_turn(&self, context: &DuplexTurnContext) {
        let cancelled = cancel_duplex_workers_for_turn(&context.turn_id).await;
        log::info!(
            "[duplex-turn] cancelled {} worker(s) for turn {}",
            cancelled,
            context.turn_id
        );
    }
}

// ---------------------------------------------------------------------------
// Native methods
// ---------------------------------------------------------------------------

/// `nativeStartTurn(long teamHandle, String sessionId, String messageJson)`.
#[no_mangle]
pub extern "system" fn duplex_turn_native_start(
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
            error_response("TURN_INVALID_REQUEST", "sessionId is required"),
        );
    }
    let raw = extract_jstring(&mut env, message_json);
    let message: Value = match serde_json::from_str(&raw) {
        Ok(message) => message,
        Err(error) => {
            return respond(
                &mut env,
                error_response(
                    "TURN_INVALID_REQUEST",
                    format!("messageJson is invalid: {error}"),
                ),
            )
        }
    };
    if !message.is_object() {
        return respond(
            &mut env,
            error_response("TURN_INVALID_REQUEST", "messageJson must be a JSON object"),
        );
    }
    let Some(handle) = handle_from(team_handle) else {
        return respond(
            &mut env,
            error_response("TURN_INVALID_REQUEST", "unknown team handle"),
        );
    };
    let Some(entry) = get_entry(handle) else {
        return respond(
            &mut env,
            error_response("TURN_INVALID_REQUEST", "unknown team handle"),
        );
    };
    if entry.agent_runtime() != AgentRuntime::Duplex {
        return respond(
            &mut env,
            error_response(
                "TEAM_DUPLEX_DISABLED",
                "team was not created with agentRuntime=duplex",
            ),
        );
    }
    let Some(supervisor) = entry.duplex_supervisor() else {
        return respond(
            &mut env,
            error_response(
                "TEAM_DUPLEX_DISABLED",
                "team has no duplex_supervisor member",
            ),
        );
    };

    let executor = Arc::new(JniDuplexTurnExecutor {
        entry: Arc::clone(&entry),
        supervisor,
        timeout: None,
    });
    let request = DuplexTurnStartRequest {
        session_id,
        message,
        turn_id: None,
        config: Some(entry.duplex_config()),
    };
    let registry = DuplexTurnRegistry::global();
    match TOKIO_RUNTIME.block_on(async move { registry.start_turn(executor, request) }) {
        Ok(snapshot) => respond(&mut env, ok_response(snapshot_json(&snapshot))),
        Err(error) => respond(&mut env, error_from_core(&error)),
    }
}

/// `nativeSendInput(String turnId, String messageJson)`.
#[no_mangle]
pub extern "system" fn duplex_turn_native_send_input(
    mut env: JNIEnv,
    _class: JClass,
    turn_id: JString,
    message_json: JString,
) -> jstring {
    let turn_id = extract_jstring(&mut env, turn_id);
    let raw = extract_jstring(&mut env, message_json);
    let message: Value = match serde_json::from_str(&raw) {
        Ok(message) => message,
        Err(error) => {
            return respond(
                &mut env,
                error_response(
                    "TURN_INVALID_REQUEST",
                    format!("messageJson is invalid: {error}"),
                ),
            )
        }
    };
    if !message.is_object() {
        return respond(
            &mut env,
            error_response("TURN_INVALID_REQUEST", "messageJson must be a JSON object"),
        );
    }
    let registry = DuplexTurnRegistry::global();
    match TOKIO_RUNTIME.block_on(async move { registry.send_input(&turn_id, message).await }) {
        Ok(()) => respond(&mut env, ok_response(json!({}))),
        Err(error) => respond(&mut env, error_from_core(&error)),
    }
}

/// `nativeCancelTurn(String turnId) -> boolean`.
#[no_mangle]
pub extern "system" fn duplex_turn_native_cancel(
    mut env: JNIEnv,
    _class: JClass,
    turn_id: JString,
) -> jboolean {
    let turn_id = extract_jstring(&mut env, turn_id);
    let registry = DuplexTurnRegistry::global();
    let lookup = turn_id.clone();
    match TOKIO_RUNTIME.block_on(async move { registry.cancel_turn(&lookup).await }) {
        Ok(true) => JNI_TRUE,
        Ok(false) => JNI_FALSE,
        Err(error) => {
            log::warn!("[duplex-turn] cancel {turn_id} failed: {}", error.message());
            JNI_FALSE
        }
    }
}

/// `nativeTurnStatus(String turnId) -> String`.
#[no_mangle]
pub extern "system" fn duplex_turn_native_status(
    mut env: JNIEnv,
    _class: JClass,
    turn_id: JString,
) -> jstring {
    let turn_id = extract_jstring(&mut env, turn_id);
    match DuplexTurnRegistry::global().turn_status(&turn_id) {
        Some(snapshot) => respond(&mut env, ok_response(snapshot_json(&snapshot))),
        None => respond(
            &mut env,
            error_response("TURN_NOT_FOUND", format!("unknown turnId: {turn_id}")),
        ),
    }
}

/// `nativeListTurns(String sessionId) -> String`.
#[no_mangle]
pub extern "system" fn duplex_turn_native_list(
    mut env: JNIEnv,
    _class: JClass,
    session_id: JString,
) -> jstring {
    let session_id = extract_jstring(&mut env, session_id);
    let turns: Vec<Value> = DuplexTurnRegistry::global()
        .list_turns(Some(&session_id))
        .iter()
        .map(snapshot_json)
        .collect();
    respond(&mut env, ok_response(json!({ "turns": turns })))
}

/// `nativeTurnSweep() -> int`. The registry sweeps against its own clock.
#[no_mangle]
pub extern "system" fn duplex_turn_native_sweep(_env: JNIEnv, _class: JClass) -> jint {
    DuplexTurnRegistry::global().sweep().min(jint::MAX as usize) as jint
}

/// `nativeSetListenerEnabled(boolean enabled)`.
#[no_mangle]
pub extern "system" fn duplex_turn_native_set_listener_enabled(
    _env: JNIEnv,
    _class: JClass,
    enabled: jboolean,
) {
    turn_sink()
        .java_enabled
        .store(enabled != JNI_FALSE, Ordering::SeqCst);
}

// ---------------------------------------------------------------------------
// Event delivery (Rust -> Java)
// ---------------------------------------------------------------------------

struct JavaTurnEventSink {
    java_enabled: AtomicBool,
}

static TURN_SINK: OnceLock<Arc<JavaTurnEventSink>> = OnceLock::new();

fn turn_sink() -> &'static Arc<JavaTurnEventSink> {
    TURN_SINK.get_or_init(|| {
        let sink = Arc::new(JavaTurnEventSink {
            java_enabled: AtomicBool::new(false),
        });
        // Route turn events through this sink (it also forwards to the team
        // callback framework, mirroring the core bridge sink).
        DuplexTurnRegistry::global().set_event_sink(Some(sink.clone()));
        sink
    })
}

#[async_trait]
impl DuplexTurnEventSink for JavaTurnEventSink {
    async fn emit(&self, event: Value) {
        // Keep the team callback framework in the loop.
        forward_turn_event_to_team_events(&event).await;
        if self.java_enabled.load(Ordering::SeqCst) {
            dispatch_to_java(&event);
        }
    }
}

/// Progress sink installed for all duplex workers: keep the team callback
/// framework path and mirror `AGENT_PROGRESS` to the Java listener.
struct JavaProgressSink;

#[async_trait]
impl DuplexProgressSink for JavaProgressSink {
    async fn emit(&self, event: Value) {
        forward_progress_event_to_team_events(&event).await;
        if turn_sink().java_enabled.load(Ordering::SeqCst) {
            dispatch_to_java(&event);
        }
    }
}

fn dispatch_to_java(event: &Value) {
    let payload = event.to_string();
    let vm_ptr = crate::JVM_RAW.load(Ordering::SeqCst);
    if vm_ptr.is_null() {
        return;
    }
    let vm = match unsafe { jni::JavaVM::from_raw(vm_ptr) } {
        Ok(vm) => vm,
        Err(error) => {
            log::warn!("[duplex-turn] failed to reconstruct JavaVM: {}", error);
            return;
        }
    };
    let mut env = match vm.attach_current_thread_permanently() {
        Ok(env) => env,
        Err(error) => {
            log::warn!("[duplex-turn] failed to attach JVM thread: {}", error);
            return;
        }
    };
    let class = match find_class(&mut env, CLASS_PATH) {
        Ok(class) => class,
        Err(error) => {
            let _ = env.exception_clear();
            log::warn!("[duplex-turn] class {} not found: {}", CLASS_PATH, error);
            return;
        }
    };
    let event_jstr = match env.new_string(&payload) {
        Ok(value) => value,
        Err(error) => {
            log::warn!("[duplex-turn] failed to create event string: {}", error);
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
        log::warn!("[duplex-turn] dispatchEvent failed: {}", error);
    }
}

// ---------------------------------------------------------------------------
// Registration
// ---------------------------------------------------------------------------

/// Register `JniDuplexTurnRuntime` natives — called from `JNI_OnLoad`.
pub fn register_duplex_turn_methods(env: &mut JNIEnv) {
    // Install the sinks eagerly so TURN_*/AGENT_PROGRESS events reach
    // TeamEvents even before a Java listener is registered.
    let _ = turn_sink();
    set_global_progress_sink(Some(Arc::new(JavaProgressSink)));

    let methods = [
        jni::NativeMethod {
            name: jni::strings::JNIString::from("nativeStartTurn"),
            sig: jni::strings::JNIString::from(
                "(JLjava/lang/String;Ljava/lang/String;)Ljava/lang/String;",
            ),
            fn_ptr: duplex_turn_native_start as *mut std::ffi::c_void,
        },
        jni::NativeMethod {
            name: jni::strings::JNIString::from("nativeSendInput"),
            sig: jni::strings::JNIString::from(
                "(Ljava/lang/String;Ljava/lang/String;)Ljava/lang/String;",
            ),
            fn_ptr: duplex_turn_native_send_input as *mut std::ffi::c_void,
        },
        jni::NativeMethod {
            name: jni::strings::JNIString::from("nativeCancelTurn"),
            sig: jni::strings::JNIString::from("(Ljava/lang/String;)Z"),
            fn_ptr: duplex_turn_native_cancel as *mut std::ffi::c_void,
        },
        jni::NativeMethod {
            name: jni::strings::JNIString::from("nativeTurnStatus"),
            sig: jni::strings::JNIString::from("(Ljava/lang/String;)Ljava/lang/String;"),
            fn_ptr: duplex_turn_native_status as *mut std::ffi::c_void,
        },
        jni::NativeMethod {
            name: jni::strings::JNIString::from("nativeListTurns"),
            sig: jni::strings::JNIString::from("(Ljava/lang/String;)Ljava/lang/String;"),
            fn_ptr: duplex_turn_native_list as *mut std::ffi::c_void,
        },
        jni::NativeMethod {
            name: jni::strings::JNIString::from("nativeTurnSweep"),
            sig: jni::strings::JNIString::from("()I"),
            fn_ptr: duplex_turn_native_sweep as *mut std::ffi::c_void,
        },
        jni::NativeMethod {
            name: jni::strings::JNIString::from("nativeSetListenerEnabled"),
            sig: jni::strings::JNIString::from("(Z)V"),
            fn_ptr: duplex_turn_native_set_listener_enabled as *mut std::ffi::c_void,
        },
    ];

    env.register_native_methods(CLASS_PATH, &methods)
        .unwrap_or_else(|error| {
            log::error!(
                "Failed to register JniDuplexTurnRuntime native methods: {}",
                error
            )
        });
}
