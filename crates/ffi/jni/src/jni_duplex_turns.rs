//! 端侧单智能体的前台轮次和事件回调。
use async_trait::async_trait;
use jni::objects::{JClass, JObject, JString, JValue};
use jni::JNIEnv;
use openjiuwen_core::duplexagent::turns::{
    DuplexTurnEventSink, DuplexTurnRegistry, DuplexTurnStartRequest, SingleAgentTurnExecutor,
};
use serde_json::{json, Value};
use std::sync::{
    atomic::{AtomicI64, Ordering},
    Arc, Mutex, OnceLock,
};

use crate::duplex_react_agent::get_duplex_react_agent;
use crate::helpers::{extract_jstring, find_class, new_jstring};
use crate::TOKIO_RUNTIME;
use openjiuwen_core::common::exception::BaseError;

const CLASS_PATH: &str = "com/openjiuwen/jni/JniDuplexTurnRuntime";
use jni::sys::{jboolean, jlong, jstring, JNI_FALSE, JNI_TRUE};
use std::collections::HashMap;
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
fn hosts() -> &'static Mutex<HashMap<i64, Arc<DuplexTurnRegistry>>> {
    static HOSTS: OnceLock<Mutex<HashMap<i64, Arc<DuplexTurnRegistry>>>> = OnceLock::new();
    HOSTS.get_or_init(|| {
        let fallback = DuplexTurnRegistry::global();
        fallback.set_event_sink(Some(Arc::new(JavaTurnEventSink(0))));
        Mutex::new(HashMap::from([(0, fallback)]))
    })
}
fn host(id: i64) -> Option<Arc<DuplexTurnRegistry>> {
    hosts()
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .get(&id)
        .cloned()
}
extern "system" fn open_host(_: JNIEnv, _: JClass) -> jlong {
    static NEXT: AtomicI64 = AtomicI64::new(1);
    let id = NEXT.fetch_add(1, Ordering::Relaxed);
    let registry = Arc::new(DuplexTurnRegistry::default());
    registry.set_event_sink(Some(Arc::new(JavaTurnEventSink(id))));
    hosts()
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .insert(id, registry);
    id
}
extern "system" fn close_host(_: JNIEnv, _: JClass, id: jlong) {
    if id == 0 {
        return;
    }
    let registry = hosts()
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .remove(&id);
    if let Some(registry) = registry {
        registry.close();
    }
}
extern "system" fn cancel(mut env: JNIEnv, _: JClass, owner: jlong, turn_id: JString) -> jboolean {
    let Some(registry) = host(owner) else {
        return JNI_FALSE;
    };
    let turn_id = extract_jstring(&mut env, turn_id);
    let _guard = TOKIO_RUNTIME.enter();
    if registry.cancel_turn(&turn_id) {
        JNI_TRUE
    } else {
        JNI_FALSE
    }
}
extern "system" fn start(
    mut env: JNIEnv,
    _class: JClass,
    owner: jlong,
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
    let Some(registry) = host(owner) else {
        return respond(&mut env, error_response("TURN_INACTIVE", "host closed"));
    };
    match registry.start_turn(executor, request) {
        Ok(id) => respond(&mut env, json!({"ok":true,"turnId":id,"status":"ACCEPTED"})),
        Err(error) => respond(&mut env, error_from_core(&error)),
    }
}
struct JavaTurnEventSink(i64);

#[async_trait]
impl DuplexTurnEventSink for JavaTurnEventSink {
    async fn emit(&self, event: Value) {
        dispatch_to_java(self.0, &event);
    }
}
fn dispatch_to_java(owner: i64, event: &Value) {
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
            "dispatch",
            "(JLjava/lang/String;)V",
            &[JValue::Long(owner), JValue::Object(&event)],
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
    let methods = [
        jni::NativeMethod {
            name: "open".into(), sig: "()J".into(), fn_ptr: open_host as *mut _,
        },
        jni::NativeMethod {
            name: "release".into(), sig: "(J)V".into(), fn_ptr: close_host as *mut _,
        },
        jni::NativeMethod {
            name: "cancel".into(), sig: "(JLjava/lang/String;)Z".into(), fn_ptr: cancel as *mut _,
        },
        jni::NativeMethod {
            name: "start".into(),
            sig: "(JLjava/lang/String;Ljava/lang/String;Ljava/lang/String;Ljava/lang/String;)Ljava/lang/String;".into(),
            fn_ptr: start as *mut _,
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
