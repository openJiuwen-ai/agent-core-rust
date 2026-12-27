//! 端侧单智能体的前台轮次和事件回调。
use async_trait::async_trait;
use jni::objects::{JClass, JObject, JString, JValue};
use jni::JNIEnv;
use openjiuwen_core::duplexagent::turns::{
    DuplexTurnEventSink, DuplexTurnRegistry, DuplexTurnStartRequest, SingleAgentTurnExecutor,
};
use serde_json::{json, Value};
use std::sync::{
    atomic::{AtomicBool, Ordering},
    Arc, OnceLock,
};

use crate::duplex_react_agent::get_duplex_react_agent;
use crate::helpers::{extract_jstring, find_class, new_jstring};
use crate::TOKIO_RUNTIME;
use openjiuwen_core::common::exception::BaseError;

const CLASS_PATH: &str = "com/openjiuwen/jni/JniDuplexTurnRuntime";
use jni::sys::{jboolean, jstring, JNI_FALSE, JNI_TRUE};
fn respond(env: &mut JNIEnv, value: Value) -> jstring {
    let text = serde_json::to_string(&value).unwrap_or_else(|_| "{\"ok\":false}".to_string());
    new_jstring(env, &text)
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
#[no_mangle]
pub extern "system" fn duplex_turn_native_cancel(
    mut env: JNIEnv,
    _class: JClass,
    turn_id: JString,
) -> jboolean {
    let turn_id = extract_jstring(&mut env, turn_id);
    let registry = DuplexTurnRegistry::global();

    let _guard = TOKIO_RUNTIME.enter();
    if registry.cancel_turn(&turn_id) {
        JNI_TRUE
    } else {
        JNI_FALSE
    }
}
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
#[no_mangle]
pub extern "system" fn duplex_turn_native_start_agent(
    mut env: JNIEnv,
    _class: JClass,
    agent_id: JString,
    session_id: JString,
    message_json: JString,
    turn_id: JString,
) -> jstring {
    let agent_id = extract_jstring(&mut env, agent_id);
    let session_id = extract_jstring(&mut env, session_id);
    if agent_id.trim().is_empty() || session_id.trim().is_empty() {
        return respond(
            &mut env,
            error_response("TURN_INVALID_REQUEST", "agentId and sessionId are required"),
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
    let requested_turn_id = extract_jstring(&mut env, turn_id);
    let requested_turn_id = requested_turn_id.trim();
    let Some(agent) = get_duplex_react_agent(&agent_id) else {
        return respond(
            &mut env,
            error_response(
                "TURN_INVALID_REQUEST",
                format!("unknown agentId: {agent_id}"),
            ),
        );
    };

    let executor = Arc::new(SingleAgentTurnExecutor::new(agent));
    let mut request = DuplexTurnStartRequest::new(session_id, message);
    request.turn_id = (!requested_turn_id.is_empty()).then(|| requested_turn_id.to_owned());
    let _guard = TOKIO_RUNTIME.enter();
    match DuplexTurnRegistry::global().start_turn(executor, request) {
        Ok(id) => respond(&mut env, json!({"ok":true,"turnId":id,"status":"ACCEPTED"})),
        Err(error) => respond(&mut env, error_from_core(&error)),
    }
}
struct JavaTurnEventSink {
    java_enabled: AtomicBool,
}

static TURN_SINK: OnceLock<Arc<JavaTurnEventSink>> = OnceLock::new();

fn turn_sink() -> &'static Arc<JavaTurnEventSink> {
    TURN_SINK.get_or_init(|| {
        let sink = Arc::new(JavaTurnEventSink {
            java_enabled: AtomicBool::new(false),
        });
        DuplexTurnRegistry::global().set_event_sink(Some(sink.clone()));
        sink
    })
}

#[async_trait]
impl DuplexTurnEventSink for JavaTurnEventSink {
    async fn emit(&self, event: Value) {
        if self.java_enabled.load(Ordering::SeqCst) {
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

    let mut env = match vm.attach_current_thread() {
        Ok(env) => env,
        Err(error) => {
            log::warn!("[duplex-turn] failed to attach JVM thread: {}", error);
            return;
        }
    };
    let sent = env.with_local_frame(8, |env| -> jni::errors::Result<()> {
        let class = find_class(env, CLASS_PATH)?;
        let event = JObject::from(env.new_string(&payload)?);
        env.call_static_method(
            class,
            "dispatchEvent",
            "(Ljava/lang/String;)V",
            &[JValue::Object(&event)],
        )?;
        Ok(())
    });
    if let Err(error) = sent {
        let _ = env.exception_clear();
        log::warn!("[duplex-turn] dispatchEvent failed: {}", error);
    }
}

/// 只在端侧双工档位注册前台轮次入口。
pub fn register_duplex_turn_methods(env: &mut JNIEnv) {
    let _ = turn_sink();
    let methods = [
        jni::NativeMethod {
            name: jni::strings::JNIString::from("nativeCancelTurn"),
            sig: jni::strings::JNIString::from("(Ljava/lang/String;)Z"),
            fn_ptr: duplex_turn_native_cancel as *mut std::ffi::c_void,
        },
        jni::NativeMethod {
            name: jni::strings::JNIString::from("nativeSetListenerEnabled"),
            sig: jni::strings::JNIString::from("(Z)V"),
            fn_ptr: duplex_turn_native_set_listener_enabled as *mut std::ffi::c_void,
        },
        jni::NativeMethod {
            name: jni::strings::JNIString::from("nativeStartAgentTurn"),
            sig: jni::strings::JNIString::from(
                "(Ljava/lang/String;Ljava/lang/String;Ljava/lang/String;Ljava/lang/String;)Ljava/lang/String;",
            ),
            fn_ptr: duplex_turn_native_start_agent as *mut std::ffi::c_void,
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
