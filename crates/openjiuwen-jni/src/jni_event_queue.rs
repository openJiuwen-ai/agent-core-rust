//! JNI bridge for the controller event queue (`JniEventQueue`).
//!
//! The pub/sub behaviour (per-topic broadcast channels, subscribe/unsubscribe,
//! synchronous publish with a brief drain wait) lives in Rust at
//! `openjiuwen_core::controller::modules::event_queue` (`EventQueue`). The Java
//! `JniEventQueue` / `EventQueue` is a thin delegation shell: it serialises the
//! `ControllerConfig` / `Event` to JSON, calls the native method with a registry
//! handle, and the Rust side does the dispatch. No behavioural logic lives in
//! Java (core rule: Rust implements behaviour, Java is a thin delegation glue
//! layer).
//!
//! Registry-id model: `nativeCreate` returns a process-unique String id (the
//! Rust side keeps an `Arc<EventQueue>` in a global registry). All subsequent
//! calls take that id. `nativeDispose` drops the entry.
//!
//! Production note: the app subclass `ParallelEventQueue` (in
//! `openjiuwen_extension`) overrides `subscribe`/`unsubscribe`/`publishEvent`
//! and dispatches directly to the Java `EventHandler`, so on the Cockpit path
//! only `nativeCreate` (constructor) and `nativeSetEventHandler` (via
//! `super.setEventHandler`) are actually crossed. The remaining native methods
//! are nonetheless wired to the real Rust `EventQueue` so the base
//! `EventQueue` is fully functional when used directly.

use std::collections::HashMap;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex};

use jni::objects::{JClass, JString};
use jni::sys::jstring;
use jni::JNIEnv;
use serde_json::Value;

use openjiuwen_core::controller::config::ControllerConfig;
use openjiuwen_core::controller::modules::event_queue::EventQueue;
use openjiuwen_core::controller::schema::event::{
    ControllerEvent, Event, EventType, FollowUpEvent, InputEvent, TaskCompletionEvent,
    TaskFailedEvent, TaskInteractionEvent,
};

use crate::helpers::*;

const CLASS_PATH: &str = "com/openjiuwen/jni/JniEventQueue";

/// Monotonic handle counter.
static EQ_COUNTER: AtomicU64 = AtomicU64::new(1);

lazy_static::lazy_static! {
    static ref EQ_REGISTRY: Arc<Mutex<HashMap<String, Arc<EventQueue>>>> =
        Arc::new(Mutex::new(HashMap::new()));
}

fn lookup(handle: &str) -> Option<Arc<EventQueue>> {
    EQ_REGISTRY.lock().unwrap().get(handle).cloned()
}

// ==================== Event type / Event JSON impedance ====================

/// Parse a Java event-type string in any wire form (`"INPUT"` / `"input"` /
/// `"task_completion"` / `"TASK_COMPLETION"`) into the Rust enum.
fn parse_event_type(s: &str) -> Option<EventType> {
    let norm = s.trim().to_lowercase().replace('-', "_");
    match norm.as_str() {
        "input" => Some(EventType::Input),
        "task_interaction" => Some(EventType::TaskInteraction),
        "task_completion" => Some(EventType::TaskCompletion),
        "task_failed" => Some(EventType::TaskFailed),
        "follow_up" => Some(EventType::FollowUp),
        _ => None,
    }
}

/// Normalise a Java-serialised `Event` JSON into Rust's shape. Java sends
/// camelCase field names (`eventType`/`eventId`) with an UPPER enum value
/// (`"INPUT"`); Rust wants snake_case fields (`event_type`/`event_id`) with a
/// snake_case enum value (`"input"`). Both field-name conventions are accepted
/// (the Java side may use a SNAKE_CASE mapper, in which case the fields already
/// arrive snake_case).
fn normalize_event(v: &mut Value) {
    if let Some(obj) = v.as_object_mut() {
        let et = obj.remove("eventType").or_else(|| obj.remove("event_type"));
        if let Some(et) = et {
            let normalized = match et.as_str().and_then(parse_event_type) {
                Some(rt) => Value::String(rt.as_str().to_string()),
                None => et,
            };
            obj.insert("event_type".to_string(), normalized);
        }
        if let Some(eid) = obj.remove("eventId").or_else(|| obj.remove("event_id")) {
            obj.insert("event_id".to_string(), eid);
        }
        // Subclass field names (camelCase -> snake_case). Accepted in either
        // form so both a camelCase and a SNAKE_CASE Java mapper work.
        for (camel, snake) in [
            ("inputData", "input_data"),
            ("taskResult", "task_result"),
            ("errorMessage", "error_message"),
        ] {
            if let Some(val) = obj.remove(camel) {
                obj.insert(snake.to_string(), val);
            }
        }
    }
}

// ==================== Native methods ====================

/// `nativeCreate(String configJson) -> String handle`
#[no_mangle]
pub extern "system" fn eq_native_create(
    mut env: JNIEnv,
    _class: JClass,
    config_json: JString,
) -> jstring {
    let cstr = extract_jstring(&mut env, config_json);
    let config: ControllerConfig = if cstr.is_empty() {
        ControllerConfig::default()
    } else {
        serde_json::from_str(&cstr).unwrap_or_default()
    };
    let queue = Arc::new(EventQueue::new(config));
    let n = EQ_COUNTER.fetch_add(1, Ordering::SeqCst);
    let handle = format!("eq_{}", n);
    EQ_REGISTRY.lock().unwrap().insert(handle.clone(), queue);
    new_jstring(&mut env, &handle)
}

/// `nativeDispose(String handle)`
#[no_mangle]
pub extern "system" fn eq_native_dispose(mut env: JNIEnv, _class: JClass, handle: JString) {
    let h = extract_jstring(&mut env, handle);
    EQ_REGISTRY.lock().unwrap().remove(&h);
}

/// `nativeSetEventHandler(String handle, String handlerJson)`
///
/// The production `ParallelEventQueue` subclass dispatches events to the Java
/// `EventHandler` directly (it overrides `publishEvent`), so the Rust
/// `EventQueue`'s handler slot is not driven on the Cockpit path. The Java side
/// passes the handler's class name as `handlerJson`; we record it for
/// diagnostics only. A full Java→Rust→Java callback bridge would be wired here
/// if the base `EventQueue` dispatch path were exercised.
#[no_mangle]
pub extern "system" fn eq_native_set_event_handler(
    mut env: JNIEnv,
    _class: JClass,
    handle: JString,
    handler_json: JString,
) {
    let h = extract_jstring(&mut env, handle);
    let hj = extract_jstring(&mut env, handler_json);
    log::debug!("eq_set_event_handler: handle={} handler_class={}", h, hj);
}

/// `nativeSubscribe(String handle, String agentId, String sessionId)`
#[no_mangle]
pub extern "system" fn eq_native_subscribe(
    mut env: JNIEnv,
    _class: JClass,
    handle: JString,
    agent_id: JString,
    session_id: JString,
) {
    let h = extract_jstring(&mut env, handle);
    let aid = extract_jstring(&mut env, agent_id);
    let sid = extract_jstring(&mut env, session_id);
    let queue = match lookup(&h) {
        Some(q) => q,
        None => return,
    };
    crate::TOKIO_RUNTIME.block_on(async move {
        if let Err(e) = queue.subscribe(&aid, &sid).await {
            log::error!("eq_subscribe: rust subscribe failed: {}", e);
        }
    });
}

/// `nativeUnsubscribe(String handle, String agentId, String sessionId)`
#[no_mangle]
pub extern "system" fn eq_native_unsubscribe(
    mut env: JNIEnv,
    _class: JClass,
    handle: JString,
    agent_id: JString,
    session_id: JString,
) {
    let h = extract_jstring(&mut env, handle);
    let aid = extract_jstring(&mut env, agent_id);
    let sid = extract_jstring(&mut env, session_id);
    let queue = match lookup(&h) {
        Some(q) => q,
        None => return,
    };
    crate::TOKIO_RUNTIME.block_on(async move {
        queue.unsubscribe(&aid, &sid).await;
    });
}

/// `nativePublishEvent(String handle, String agentId, String sessionId, String eventJson)`
#[no_mangle]
pub extern "system" fn eq_native_publish_event(
    mut env: JNIEnv,
    _class: JClass,
    handle: JString,
    agent_id: JString,
    session_id: JString,
    event_json: JString,
) {
    let h = extract_jstring(&mut env, handle);
    let aid = extract_jstring(&mut env, agent_id);
    let sid = extract_jstring(&mut env, session_id);
    let ejson = extract_jstring(&mut env, event_json);
    let queue = match lookup(&h) {
        Some(q) => q,
        None => return,
    };
    let mut val: Value = if ejson.is_empty() {
        return;
    } else {
        match serde_json::from_str(&ejson) {
            Ok(v) => v,
            Err(e) => {
                log::error!("eq_publish_event: parse event json failed: {}", e);
                return;
            }
        }
    };
    normalize_event(&mut val);
    // Deserialize into the concrete ControllerEvent variant based on
    // event_type (more robust than `#[serde(untagged)]` elimination, and
    // surfaces malformed events instead of silently mistyping them).
    let et_str = val.get("event_type").and_then(|v| v.as_str());
    let event_result: Result<ControllerEvent, serde_json::Error> =
        match et_str.and_then(parse_event_type) {
            Some(EventType::Input) => {
                serde_json::from_value::<InputEvent>(val).map(ControllerEvent::Input)
            }
            Some(EventType::TaskInteraction) => serde_json::from_value::<TaskInteractionEvent>(val)
                .map(ControllerEvent::TaskInteraction),
            Some(EventType::TaskCompletion) => serde_json::from_value::<TaskCompletionEvent>(val)
                .map(ControllerEvent::TaskCompletion),
            Some(EventType::TaskFailed) => {
                serde_json::from_value::<TaskFailedEvent>(val).map(ControllerEvent::TaskFailed)
            }
            Some(EventType::FollowUp) => {
                serde_json::from_value::<FollowUpEvent>(val).map(ControllerEvent::FollowUp)
            }
            None => {
                log::error!("eq_publish_event: unknown/missing event_type");
                return;
            }
        };
    let event: ControllerEvent = match event_result {
        Ok(e) => e,
        Err(e) => {
            log::error!("eq_publish_event: deserialize event failed: {}", e);
            return;
        }
    };
    crate::TOKIO_RUNTIME.block_on(async move {
        if let Err(e) = queue.publish_event(&aid, &sid, event).await {
            log::error!("eq_publish_event: rust publish failed: {}", e);
        }
    });
}

/// Register JniEventQueue native methods - called from JNI_OnLoad.
pub fn register_event_queue_methods(env: &mut JNIEnv) {
    let methods = [
        jni::NativeMethod {
            name: jni::strings::JNIString::from("nativeCreate"),
            sig: jni::strings::JNIString::from("(Ljava/lang/String;)Ljava/lang/String;"),
            fn_ptr: eq_native_create as *mut std::ffi::c_void,
        },
        jni::NativeMethod {
            name: jni::strings::JNIString::from("nativeDispose"),
            sig: jni::strings::JNIString::from("(Ljava/lang/String;)V"),
            fn_ptr: eq_native_dispose as *mut std::ffi::c_void,
        },
        jni::NativeMethod {
            name: jni::strings::JNIString::from("nativeSetEventHandler"),
            sig: jni::strings::JNIString::from("(Ljava/lang/String;Ljava/lang/String;)V"),
            fn_ptr: eq_native_set_event_handler as *mut std::ffi::c_void,
        },
        jni::NativeMethod {
            name: jni::strings::JNIString::from("nativeSubscribe"),
            sig: jni::strings::JNIString::from(
                "(Ljava/lang/String;Ljava/lang/String;Ljava/lang/String;)V",
            ),
            fn_ptr: eq_native_subscribe as *mut std::ffi::c_void,
        },
        jni::NativeMethod {
            name: jni::strings::JNIString::from("nativeUnsubscribe"),
            sig: jni::strings::JNIString::from(
                "(Ljava/lang/String;Ljava/lang/String;Ljava/lang/String;)V",
            ),
            fn_ptr: eq_native_unsubscribe as *mut std::ffi::c_void,
        },
        jni::NativeMethod {
            name: jni::strings::JNIString::from("nativePublishEvent"),
            sig: jni::strings::JNIString::from(
                "(Ljava/lang/String;Ljava/lang/String;Ljava/lang/String;Ljava/lang/String;)V",
            ),
            fn_ptr: eq_native_publish_event as *mut std::ffi::c_void,
        },
    ];

    env.register_native_methods(CLASS_PATH, &methods)
        .unwrap_or_else(|e| log::error!("Failed to register JniEventQueue native methods: {}", e));
}
