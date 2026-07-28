//! JNI bridge for the Rust `StreamingRemoteAgent`.
//!
//! Java `com.openjiuwen.core.runner.drunner.remoteclient.StreamingRemoteAgent`
//! is a thin native-delegation shell: its constructor builds a Java
//! `A2ARemoteClient` (which owns the `agentCardResolver`-based url discovery
//! + the `JniA2aClient` native streaming path) and hands it to Rust via
//! `nativeCreate`; `invoke`/`invokeStreaming`/`cancelRemoteTask`/`stop`
//! delegate here. The actual orchestration (start → invoke/stream → translate
//! errors) lives in
//! [`openjiuwen_core::runner::remoteclient::StreamingRemoteAgent`]; the Java
//! `A2ARemoteClient` is wrapped as a Rust `RemoteClient` via
//! [`crate::jni_a2a_remote_client::JniA2aRemoteClient`].
//!
//! Pattern mirrors `jni_runner.rs`: `register_*_methods` binds native methods
//! to the Java class in `JNI_OnLoad`; each `*_native_*` fn `block_on`s the
//! async Rust method on `TOKIO_RUNTIME`.

use std::sync::Arc;

use jni::objects::{JClass, JObject, JString};
use jni::sys::{jboolean, jlong};
use jni::JNIEnv;

use openjiuwen_core::runner::remoteclient::{
    A2aCapableRemoteAgent, RemoteStreamFrame, StreamingRemoteAgent,
};

use crate::jni_a2a_remote_client::JniA2aRemoteClient;

const CLASS_PATH: &str = "com/openjiuwen/core/runner/drunner/remoteclient/StreamingRemoteAgent";

/// Register native methods on the Java `StreamingRemoteAgent` class.
pub fn register_streaming_remote_agent_methods(env: &mut JNIEnv) {
    let methods = [
        jni::NativeMethod {
            name: jni::strings::JNIString::from("nativeCreate"),
            sig: jni::strings::JNIString::from("(Ljava/lang/Object;Ljava/lang/String;Z)J"),
            fn_ptr: streaming_remote_agent_native_create as *mut std::ffi::c_void,
        },
        jni::NativeMethod {
            name: jni::strings::JNIString::from("nativeInvoke"),
            sig: jni::strings::JNIString::from("(JLjava/lang/String;D)Ljava/lang/String;"),
            fn_ptr: streaming_remote_agent_native_invoke as *mut std::ffi::c_void,
        },
        jni::NativeMethod {
            name: jni::strings::JNIString::from("nativeInvokeStreaming"),
            sig: jni::strings::JNIString::from(
                "(JLjava/lang/String;Ljava/util/function/Consumer;)Ljava/lang/String;",
            ),
            fn_ptr: streaming_remote_agent_native_invoke_streaming as *mut std::ffi::c_void,
        },
        jni::NativeMethod {
            name: jni::strings::JNIString::from("nativeCancel"),
            sig: jni::strings::JNIString::from("(JLjava/lang/String;)Z"),
            fn_ptr: streaming_remote_agent_native_cancel as *mut std::ffi::c_void,
        },
        jni::NativeMethod {
            name: jni::strings::JNIString::from("nativeStop"),
            sig: jni::strings::JNIString::from("(J)V"),
            fn_ptr: streaming_remote_agent_native_stop as *mut std::ffi::c_void,
        },
        jni::NativeMethod {
            name: jni::strings::JNIString::from("nativeDestroy"),
            sig: jni::strings::JNIString::from("(J)V"),
            fn_ptr: streaming_remote_agent_native_destroy as *mut std::ffi::c_void,
        },
    ];

    env.register_native_methods(CLASS_PATH, &methods)
        .unwrap_or_else(|e| log::error!("Failed to register StreamingRemoteAgent native methods: {}", e));
}

#[no_mangle]
pub extern "system" fn streaming_remote_agent_native_create(
    mut env: JNIEnv,
    _class: JClass,
    java_client: JObject,
    agent_id: JString,
    streaming_enabled: jboolean,
) -> jlong {
    // 1. Java A2ARemoteClient → GlobalRef.
    let client_ref = match env.new_global_ref(&java_client) {
        Ok(r) => r,
        Err(e) => {
            log::error!("StreamingRemoteAgent.nativeCreate: new_global_ref failed: {}", e);
            return 0;
        }
    };
    // 2. Wrap as a Rust RemoteClient impl.
    let client: Arc<dyn openjiuwen_core::runner::remoteclient::RemoteClient> =
        Arc::new(JniA2aRemoteClient::new(client_ref));
    // 3. agent_id JString → Rust String.
    let agent_id_str: String = match env.get_string(&agent_id) {
        Ok(s) => s.into(),
        Err(_) => String::new(),
    };
    // 4. Build the Rust StreamingRemoteAgent and box it as a handle.
    let agent = StreamingRemoteAgent::new(
        agent_id_str,
        streaming_enabled == jni::sys::JNI_TRUE,
        client,
    );
    Box::into_raw(Box::new(agent)) as jlong
}

#[no_mangle]
pub extern "system" fn streaming_remote_agent_native_invoke(
    mut env: JNIEnv,
    _class: JClass,
    handle: jlong,
    inputs_json: JString,
    timeout: jni::sys::jdouble,
) -> jni::sys::jstring {
    let agent = match deref_agent(handle) {
        Some(a) => a,
        None => return crate::helpers::jni_error_json(&mut env, "StreamingRemoteAgent handle null", 0),
    };
    let inputs_str: String = match env.get_string(&inputs_json) {
        Ok(s) => s.into(),
        Err(_) => String::new(),
    };
    let inputs: std::collections::HashMap<String, serde_json::Value> = if inputs_str.is_empty() {
        std::collections::HashMap::new()
    } else {
        match serde_json::from_str(&inputs_str) {
            Ok(v) => v,
            Err(e) => {
                return crate::helpers::jni_error_json(&mut env, &format!("parse inputs: {e}"), 0)
            }
        }
    };
    let _ = timeout; // timeout forwarded via trait's f64; StreamingRemoteAgent uses 0.0 (default).
    let result = crate::TOKIO_RUNTIME.block_on(async { agent.invoke(inputs).await });
    result_json_or_error(&mut env, result)
}

#[no_mangle]
pub extern "system" fn streaming_remote_agent_native_invoke_streaming(
    mut env: JNIEnv,
    _class: JClass,
    handle: jlong,
    inputs_json: JString,
    on_event: JObject,
) -> jni::sys::jstring {
    let agent = match deref_agent(handle) {
        Some(a) => a,
        None => return crate::helpers::jni_error_json(&mut env, "StreamingRemoteAgent handle null", 0),
    };
    // Hold a GlobalRef to the Java Consumer so tokio worker threads can call
    // back into `onEvent.accept(Map)`. Pattern mirrors JniStreamCallback.
    let consumer_ref = match env.new_global_ref(&on_event) {
        Ok(r) => r,
        Err(e) => {
            return crate::helpers::jni_error_json(
                &mut env,
                &format!("new_global_ref onEvent: {e}"),
                0,
            )
        }
    };
    let consumer_arc = Arc::new(consumer_ref);

    let inputs_str: String = match env.get_string(&inputs_json) {
        Ok(s) => s.into(),
        Err(_) => String::new(),
    };
    let inputs: std::collections::HashMap<String, serde_json::Value> = if inputs_str.is_empty() {
        std::collections::HashMap::new()
    } else {
        match serde_json::from_str(&inputs_str) {
            Ok(v) => v,
            Err(e) => {
                return crate::helpers::jni_error_json(&mut env, &format!("parse inputs: {e}"), 0)
            }
        }
    };

    // mpsc channel: StreamingRemoteAgent pushes RemoteStreamFrame; a forwarder
    // task drains it and calls Java Consumer.accept(map). Both the agent call
    // and the forwarder live inside the same `block_on` so we can `await` the
    // forwarder before returning - otherwise the terminal frame races the
    // native return and the A2A COMPLETED event can be dropped (cf.
    // a2a-completed-event-loss).
    let result = crate::TOKIO_RUNTIME.block_on(async move {
        let (tx, mut rx) = futures::channel::mpsc::channel::<RemoteStreamFrame>(64);
        let consumer_for_fwd = consumer_arc.clone();
        let forwarder = tokio::spawn(async move {
            use futures::StreamExt;
            while let Some(frame) = rx.next().await {
                if let Err(e) = forward_frame_to_java_consumer(consumer_for_fwd.clone(), &frame) {
                    log::warn!("StreamingRemoteAgent: forward frame to Java Consumer failed: {}", e);
                    break;
                }
            }
        });
        let r = agent.invoke_streaming(inputs, tx).await;
        // `tx` was consumed by invoke_streaming; once it returns the channel
        // closes and the forwarder drains its remaining frames. Await it so
        // every frame (incl. the terminal one) reaches the Java Consumer.
        let _ = forwarder.await;
        r
    });
    result_json_or_error(&mut env, result)
}

#[no_mangle]
pub extern "system" fn streaming_remote_agent_native_cancel(
    mut env: JNIEnv,
    _class: JClass,
    handle: jlong,
    task_id: JString,
) -> jboolean {
    let agent = match deref_agent(handle) {
        Some(a) => a,
        None => return jni::sys::JNI_FALSE,
    };
    let task_id_str: String = match env.get_string(&task_id) {
        Ok(s) => s.into(),
        Err(_) => String::new(),
    };
    match crate::TOKIO_RUNTIME.block_on(async { agent.cancel_remote_task(&task_id_str).await }) {
        Ok(()) => jni::sys::JNI_TRUE,
        Err(e) => {
            log::warn!("StreamingRemoteAgent.nativeCancel: {}", e.message());
            jni::sys::JNI_FALSE
        }
    }
}

#[no_mangle]
pub extern "system" fn streaming_remote_agent_native_stop(
    _env: JNIEnv,
    _class: JClass,
    handle: jlong,
) {
    if let Some(agent) = deref_agent(handle) {
        if let Err(e) = crate::TOKIO_RUNTIME.block_on(async { agent.stop().await }) {
            log::warn!("StreamingRemoteAgent.nativeStop: {}", e.message());
        }
    }
}

#[no_mangle]
pub extern "system" fn streaming_remote_agent_native_destroy(
    _env: JNIEnv,
    _class: JClass,
    handle: jlong,
) {
    if handle == 0 {
        return;
    }
    unsafe {
        drop(Box::from_raw(handle as *mut StreamingRemoteAgent));
    }
}

// ---------------------------------------------------------------------------
// helpers
// ---------------------------------------------------------------------------

fn deref_agent(handle: jlong) -> Option<&'static StreamingRemoteAgent> {
    if handle == 0 {
        return None;
    }
    // Safety: handle came from Box::into_raw in native_create and the agent
    // lives until native_destroy. We only read shared trait methods.
    unsafe { (&*(handle as *const StreamingRemoteAgent)).into() }
}

/// Serialize a `RemoteInvokeResult` (or an error) as a JSON `jstring` for Java,
/// using a uniform envelope so the Java shell can branch on `result_type`:
///   - ok:    `{"result_type":"ok","data":{...map...}}`
///   - error: `{"result_type":"error","code":N,"message":"..."}`
fn result_json_or_error(
    env: &mut JNIEnv,
    result: Result<std::collections::HashMap<String, serde_json::Value>, openjiuwen_core::common::exception::BaseError>,
) -> jni::sys::jstring {
    let envelope = match result {
        Ok(map) => serde_json::json!({
            "result_type": "ok",
            "data": serde_json::Value::Object(map.into_iter().collect()),
        }),
        Err(e) => serde_json::json!({
            "result_type": "error",
            "code": e.code(),
            "message": e.message(),
        }),
    };
    crate::helpers::jni_ok_json(env, &envelope)
}

/// Push a single `RemoteStreamFrame` to the Java `Consumer<Map<String,Object>>`.
/// Runs on a tokio worker thread — attaches to the JVM and calls `accept`.
fn forward_frame_to_java_consumer(
    consumer_ref: Arc<jni::objects::GlobalRef>,
    frame: &RemoteStreamFrame,
) -> Result<(), openjiuwen_core::common::exception::BaseError> {
    use openjiuwen_core::common::exception::{BaseError, StatusCode, build_error};
    tokio::task::block_in_place(|| {
        let vm_ptr = crate::JVM_RAW.load(std::sync::atomic::Ordering::SeqCst);
        if vm_ptr.is_null() {
            return Err(build_error(
                StatusCode::RemoteAgentExecutionError,
                "JVM not initialized for stream callback",
            ));
        }
        let vm = unsafe { jni::JavaVM::from_raw(vm_ptr) }
            .map_err(|e| build_error(StatusCode::RemoteAgentExecutionError, format!("reconstruct JavaVM: {e}")))?;
        let mut env = vm
            .attach_current_thread_permanently()
            .map_err(|e| build_error(StatusCode::RemoteAgentExecutionError, format!("attach to JVM: {e}")))?;
        let consumer = consumer_ref.as_ref();
        // Build the Map + call accept inside a local frame so the per-frame
        // Java objects are freed when the frame pops. Without this, every
        // frame's Map accumulates as a local ref on this permanent thread and
        // leaks across calls.
        crate::jni_a2a_remote_client::run_in_local_frame(&mut env, |env| {
            let payload_map = frame.payload.clone().unwrap_or(serde_json::Value::Null);
            let j_map = match payload_map {
                serde_json::Value::Object(_) | serde_json::Value::Null => {
                    let map: std::collections::HashMap<String, serde_json::Value> = match payload_map {
                        serde_json::Value::Object(obj) => obj.iter().map(|(k, v)| (k.clone(), v.clone())).collect(),
                        _ => std::collections::HashMap::new(),
                    };
                    crate::jni_a2a_remote_client::serde_to_java_map(env, &map)
                }
                other => {
                    // Non-object payload: wrap as {"output": payload} so Java Consumer sees a Map.
                    let mut m = std::collections::HashMap::new();
                    m.insert("output".to_string(), other);
                    crate::jni_a2a_remote_client::serde_to_java_map(env, &m)
                }
            }?;
            env.call_method(
                consumer,
                "accept",
                "(Ljava/lang/Object;)V",
                &[jni::objects::JValue::Object(&j_map)],
            )
            .map(|_| ())
            .map_err(|e| build_error(StatusCode::RemoteAgentExecutionError, format!("Java Consumer.accept failed: {e}")))
        })
    })
}
