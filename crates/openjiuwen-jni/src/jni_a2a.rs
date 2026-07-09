//! JNI bridge for the Rust A2A client.
//!
//! Java `JniA2aClient` holds a `long handle` into `A2A_REGISTRY`; each method
//! calls the matching native here, which `block_on`s the async Rust method on
//! `TOKIO_RUNTIME`.
//!
//! `nativeCreate` dispatches to [`openjiuwen_core::extension::a2a::build_client`],
//! which builds an `LfA2aClient` (a2a_client_lf-backed). The registry holds
//! `Arc<dyn A2aClient>`.
//!
//! JSON is the boundary format (mirrors jni_mcp): config JSON in (nativeCreate),
//! result JSON out (nativeSendMessage returns `{"output": <text>}`,
//! nativeGetTask returns the raw Task JSON).
//!
//! Java's `A2ACallTool` only needs the merged final text (it calls
//! `invokeStreaming(inputs, null)` and reads `result.get("output")`), so we
//! expose `nativeSendMessage` (runs the stream to completion, filters `*_chunk`
//! artifacts, returns the terminal text) — no JNI streaming iterator needed.

use std::collections::HashMap;
use std::sync::Arc;

use jni::objects::{JClass, JString};
use jni::JNIEnv;
use jni::sys::{jfloat, jstring};
use jni::sys::jlong;
use lazy_static::lazy_static;
use tokio::sync::Mutex;

use openjiuwen_core::extension::a2a::{A2aClient, A2aClientConfig};

const CLASS_PATH: &str = "com/openjiuwen/jni/JniA2aClient";

lazy_static! {
    static ref A2A_REGISTRY: Arc<Mutex<HashMap<u64, Arc<dyn A2aClient>>>> =
        Arc::new(Mutex::new(HashMap::new()));
    static ref NEXT_ID: Arc<std::sync::atomic::AtomicU64> =
        Arc::new(std::sync::atomic::AtomicU64::new(1));
}

/// Insert a client, return its handle.
async fn register(client: Arc<dyn A2aClient>) -> u64 {
    let h = NEXT_ID.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
    A2A_REGISTRY.lock().await.insert(h, client);
    h
}

/// Fetch a client Arc by handle.
async fn get(h: jlong) -> Option<Arc<dyn A2aClient>> {
    A2A_REGISTRY.lock().await.get(&(h as u64)).cloned()
}

/// Remove a client by handle.
async fn remove(h: jlong) -> bool {
    A2A_REGISTRY.lock().await.remove(&(h as u64)).is_some()
}

/// JniA2aClient.nativeCreate(configJson) -> long handle
/// Config JSON: `{"endpoint":"http://...","streaming":true}`. Does NOT connect
/// yet (lazy connect on first call, like the Rust client).
#[no_mangle]
pub extern "system" fn a2a_native_create(
    mut env: JNIEnv,
    _class: JClass,
    config_json: JString,
) -> jlong {
    let cfg_str: String = match env.get_string(&config_json) {
        Ok(s) => s.into(),
        Err(e) => {
            log::error!("JniA2aClient.nativeCreate: get_string failed: {}", e);
            return 0;
        }
    };
    let config: A2aClientConfig = match serde_json::from_str(&cfg_str) {
        Ok(c) => c,
        Err(e) => {
            log::error!("JniA2aClient.nativeCreate: parse config failed: {}", e);
            return 0;
        }
    };
    let client = openjiuwen_core::extension::a2a::build_client(config);
    crate::TOKIO_RUNTIME.block_on(async { register(client).await }) as jlong
}

/// JniA2aClient.nativeSendMessage(handle, requestJson, timeout) -> String
/// requestJson: `{"query":"...","conversation_id":"..."}`.
/// Returns `{"output":"<final text>"}` on success, or a JSON string error
/// (via jni_error_string) on failure — same convention as jni_mcp.
#[no_mangle]
pub extern "system" fn a2a_native_send_message(
    mut env: JNIEnv,
    _class: JClass,
    handle: jlong,
    request_json: JString,
    timeout: jfloat,
) -> jstring {
    let client = match crate::TOKIO_RUNTIME.block_on(async { get(handle).await }) {
        Some(c) => c,
        None => return jni_error_string(&mut env, "A2A client not found"),
    };
    let req_str: String = match env.get_string(&request_json) {
        Ok(s) => s.into(),
        Err(_) => return jni_error_string(&mut env, "requestJson get_string failed"),
    };
    let req: serde_json::Value = if req_str.is_empty() {
        serde_json::Value::Null
    } else {
        match serde_json::from_str(&req_str) {
            Ok(v) => v,
            Err(e) => return jni_error_string(&mut env, &format!("parse request: {e}")),
        }
    };
    let result = crate::TOKIO_RUNTIME.block_on(async {
        client.send_message(&req, timeout as f32).await
    });
    match result {
        Ok(text) => {
            // {"output": text} — matches Java A2aEventResultMerger's output field.
            let json = serde_json::json!({ "output": text }).to_string();
            match env.new_string(&json) {
                Ok(s) => s.into_raw(),
                Err(_) => std::ptr::null_mut(),
            }
        }
        Err(e) => jni_error_string(
            &mut env,
            &format!("sendMessage failed: {}", e.message()),
        ),
    }
}

/// JniA2aClient.nativeGetTask(handle, taskId, timeout) -> String (JSON Task)
#[no_mangle]
pub extern "system" fn a2a_native_get_task(
    mut env: JNIEnv,
    _class: JClass,
    handle: jlong,
    task_id: JString,
    timeout: jfloat,
) -> jstring {
    let client = match crate::TOKIO_RUNTIME.block_on(async { get(handle).await }) {
        Some(c) => c,
        None => return jni_error_string(&mut env, "A2A client not found"),
    };
    let tid: String = match env.get_string(&task_id) {
        Ok(s) => s.into(),
        Err(_) => return jni_error_string(&mut env, "taskId get_string failed"),
    };
    let result = crate::TOKIO_RUNTIME.block_on(async {
        client.get_task(&tid, timeout as f32).await
    });
    match result {
        Ok(task) => {
            let json = serde_json::to_string(&task).unwrap_or_else(|_| "null".to_string());
            match env.new_string(&json) {
                Ok(s) => s.into_raw(),
                Err(_) => std::ptr::null_mut(),
            }
        }
        Err(e) => jni_error_string(&mut env, &format!("getTask failed: {}", e.message())),
    }
}

/// JniA2aClient.nativeDestroy(handle) -> void
#[no_mangle]
pub extern "system" fn a2a_native_destroy(
    mut _env: JNIEnv,
    _class: JClass,
    handle: jlong,
) {
    if let Some(client) = crate::TOKIO_RUNTIME.block_on(async { get(handle).await }) {
        let _ = crate::TOKIO_RUNTIME.block_on(async { client.destroy().await });
    }
    let _ = crate::TOKIO_RUNTIME.block_on(async { remove(handle).await });
}

/// Register JniA2aClient native methods — called from JNI_OnLoad.
pub fn register_a2a_methods(env: &mut JNIEnv) {
    let methods = [
        jni::NativeMethod {
            name: jni::strings::JNIString::from("nativeCreate"),
            sig: jni::strings::JNIString::from("(Ljava/lang/String;)J"),
            fn_ptr: a2a_native_create as *mut std::ffi::c_void,
        },
        jni::NativeMethod {
            name: jni::strings::JNIString::from("nativeSendMessage"),
            sig: jni::strings::JNIString::from("(JLjava/lang/String;F)Ljava/lang/String;"),
            fn_ptr: a2a_native_send_message as *mut std::ffi::c_void,
        },
        jni::NativeMethod {
            name: jni::strings::JNIString::from("nativeGetTask"),
            sig: jni::strings::JNIString::from("(JLjava/lang/String;F)Ljava/lang/String;"),
            fn_ptr: a2a_native_get_task as *mut std::ffi::c_void,
        },
        jni::NativeMethod {
            name: jni::strings::JNIString::from("nativeDestroy"),
            sig: jni::strings::JNIString::from("(J)V"),
            fn_ptr: a2a_native_destroy as *mut std::ffi::c_void,
        },
    ];

    env.register_native_methods(CLASS_PATH, &methods)
        .unwrap_or_else(|e| log::error!("Failed to register JniA2aClient native methods: {}", e));
}

fn jni_error_string(env: &mut JNIEnv, msg: &str) -> jstring {
    // Return the error message as a JSON string so the Java side parses it
    // uniformly (it expects a JSON value). Matches jni_mcp convention.
    let json = serde_json::to_string(msg).unwrap_or_else(|_| "\"\"".to_string());
    match env.new_string(&json) {
        Ok(s) => s.into_raw(),
        Err(_) => std::ptr::null_mut(),
    }
}
