//! JNI bridge for the Rust `StreamingRemoteAgent`.
//!
//! Java `com.openjiuwen.core.runner.drunner.remoteclient.StreamingRemoteAgent`
//! is a thin shell over the Rust facade, and the bridge keeps JNI to simple
//! data transport:
//!
//! - `nativeCreate` stores the Java `A2ARemoteClient` as a thin DATA source:
//!   per-invoke `resolveEndpointPair()` (the `agentCardResolver` reads
//!   thread-local Java session state, so it must run on the session thread —
//!   see [`build_transport_provider`]) + the transport config template (auth
//!   headers / TLS / card).
//! - `nativeInvoke`/`nativeInvokeStreaming` drive the pure-Rust
//!   `A2aRemoteClient`/`LfA2aClient` — no Java poll/merge/on-event
//!   orchestration. Each frame is pushed back to the Java
//!   `Consumer<Map<String,Object>>` (simple data) via the forwarder.
//! - `nativeCancel` is the fallback behind Java's `cancelRemoteTask` (Java
//!   client first, native on failure); `nativeStop`/`nativeDestroy` complete
//!   the lifecycle (destroy also unregisters the facade from the core
//!   remote-agent registry).
//!
//! The same Rust facade drives the direct-dispatch path in rust core
//! (`remote_a2a_tool_executor`): the registry mirror at `nativeCreate` lets
//! `Ability::Agent` look the agent up without a `JniCallbackTool` round-trip.

use std::collections::HashMap;
use std::sync::Arc;

use jni::objects::{JClass, JObject, JString};
use jni::sys::{jboolean, jlong};
use jni::JNIEnv;
use serde::Deserialize;

use openjiuwen_core::common::exception::{build_error, BaseError, StatusCode};
use openjiuwen_core::runner::drunner::remoteclient::{
    register_remote_agent, unregister_remote_agent, A2aCapableRemoteAgent, A2aRemoteClient,
    A2aTransportProvider, RemoteClientConfig, RemoteStreamFrame, ResolvedTransport,
    StreamingRemoteAgent,
};

const CLASS_PATH: &str = "com/openjiuwen/core/runner/drunner/remoteclient/StreamingRemoteAgent";

/// Register native methods on the Java `StreamingRemoteAgent` class.
pub fn register_streaming_remote_agent_methods(env: &mut JNIEnv) {
    let methods = [
        jni::NativeMethod {
            name: jni::strings::JNIString::from("nativeCreate"),
            sig: jni::strings::JNIString::from(
                "(Ljava/lang/Object;Ljava/lang/String;ZLjava/lang/String;)J",
            ),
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
                "(JLjava/lang/String;Ljava/lang/Object;)Ljava/lang/String;",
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
        .unwrap_or_else(|e| {
            log::error!(
                "Failed to register StreamingRemoteAgent native methods: {}",
                e
            )
        });
}

/// Transport config template shipped from the Java shell at `nativeCreate`
/// (the static parts of `RemoteClientConfig` — the per-invoke endpoint is
/// resolved separately).
#[derive(Debug, Default, Clone, Deserialize)]
struct TransportConfigTemplate {
    #[serde(default)]
    auth_headers: HashMap<String, String>,
    #[serde(default = "default_verify_ssl")]
    verify_ssl: bool,
    #[serde(default)]
    ssl_cert: Option<String>,
    #[serde(default)]
    card: Option<serde_json::Value>,
}

fn default_verify_ssl() -> bool {
    true
}

#[no_mangle]
pub extern "system" fn streaming_remote_agent_native_create(
    mut env: JNIEnv,
    _class: JClass,
    java_client: JObject,
    agent_id: JString,
    streaming_enabled: jboolean,
    transport_config_json: JString,
) -> jlong {
    // 1. GlobalRef to the Java A2ARemoteClient — a thin DATA source only
    //    (per-invoke endpoint resolution); no Java invoke/stream orchestration
    //    is called back.
    let client_ref = match env.new_global_ref(&java_client) {
        Ok(r) => r,
        Err(e) => {
            log::error!(
                "StreamingRemoteAgent.nativeCreate: new_global_ref failed: {}",
                e
            );
            return 0;
        }
    };
    // 2. Transport config template (auth headers / TLS / card).
    let cfg_str: String = env
        .get_string(&transport_config_json)
        .map(|s| s.into())
        .unwrap_or_default();
    let template: TransportConfigTemplate = serde_json::from_str(&cfg_str).unwrap_or_default();
    // 3. agent_id JString → Rust String.
    let agent_id_str: String = env
        .get_string(&agent_id)
        .map(|s| s.into())
        .unwrap_or_default();
    // 4. Build the Rust facade over a per-invoke transport provider.
    let provider = build_transport_provider(client_ref, template, agent_id_str.clone());
    let agent: Arc<dyn A2aCapableRemoteAgent> =
        Arc::new(StreamingRemoteAgent::new_with_transport_provider(
            agent_id_str.clone(),
            streaming_enabled == jni::sys::JNI_TRUE,
            provider,
        ));
    // 5. Mirror the facade into the core remote-agent registry so the
    //    direct-dispatch path (`Ability::Agent`) can drive it from rust core.
    register_remote_agent(&agent_id_str, agent.clone());
    Box::into_raw(Box::new(agent)) as jlong
}

/// Build the per-invoke transport provider: resolve `{jsonRpcUrl, baseUrl}`
/// via the Java `A2ARemoteClient.resolveEndpointPair()` on the CURRENT thread,
/// then build the pure-Rust `A2aRemoteClient` over the resolved endpoint.
///
/// Threading constraint: the Java session thread drives the react loop via
/// `block_on`, and the demo `agentCardResolver` reads thread-local session
/// state — this closure must therefore run on the calling thread, never on a
/// spawned tokio worker.
fn build_transport_provider(
    client_ref: jni::objects::GlobalRef,
    template: TransportConfigTemplate,
    agent_id: String,
) -> A2aTransportProvider {
    Arc::new(move || {
        let (json_rpc_url, base_url) = resolve_endpoint_pair(&client_ref)?;
        if json_rpc_url.trim().is_empty() {
            // Java `hasResolvableUrl == false` → empty merge upstream.
            return Ok(None);
        }
        let mut cfg = RemoteClientConfig::default();
        cfg.id = agent_id.clone();
        cfg.url = json_rpc_url;
        cfg.auth_headers = template.auth_headers.clone();
        cfg.verify_ssl = template.verify_ssl;
        cfg.ssl_cert = template.ssl_cert.clone();
        if let Some(card) = template.card.clone().filter(|v| !v.is_null()) {
            cfg.kwargs.insert("card".to_string(), card);
        }
        let base = if base_url.trim().is_empty() {
            None
        } else {
            Some(base_url)
        };
        let client = A2aRemoteClient::new(cfg)?;
        let client = match &base {
            Some(b) => client.with_base_url(b.clone()),
            None => client,
        };
        Ok(Some(ResolvedTransport {
            client: Arc::new(client),
            base_url: base,
        }))
    })
}

/// Call the Java `A2ARemoteClient.resolveEndpointPair()` → `{jsonRpcUrl,
/// baseUrl}`. Attaches to the JVM on the current thread so the resolver sees
/// the session thread-local.
fn resolve_endpoint_pair(
    client_ref: &jni::objects::GlobalRef,
) -> Result<(String, String), BaseError> {
    tokio::task::block_in_place(|| {
        let vm_ptr = crate::JVM_RAW.load(std::sync::atomic::Ordering::SeqCst);
        if vm_ptr.is_null() {
            return Err(build_error(
                StatusCode::RemoteAgentExecutionError,
                "JVM not initialized for endpoint resolve",
            ));
        }
        let vm = unsafe { jni::JavaVM::from_raw(vm_ptr) }.map_err(|e| {
            build_error(
                StatusCode::RemoteAgentExecutionError,
                format!("reconstruct JavaVM: {e}"),
            )
        })?;
        let mut env = vm.attach_current_thread_permanently().map_err(|e| {
            build_error(
                StatusCode::RemoteAgentExecutionError,
                format!("attach to JVM: {e}"),
            )
        })?;
        run_in_local_frame(&mut env, |env| {
            let res = env
                .call_method(
                    client_ref,
                    "resolveEndpointPair",
                    "()[Ljava/lang/String;",
                    &[],
                )
                .map_err(|e| {
                    build_error(
                        StatusCode::RemoteAgentExecutionError,
                        format!("Java A2ARemoteClient.resolveEndpointPair failed: {e}"),
                    )
                })?;
            let arr_obj = res.l().map_err(|e| {
                build_error(
                    StatusCode::RemoteAgentResponseProcessError,
                    format!("resolveEndpointPair result not an array: {e}"),
                )
            })?;
            let arr = jni::objects::JObjectArray::from(arr_obj);
            let mut parts = Vec::with_capacity(2);
            for idx in 0..2 {
                let el = env.get_object_array_element(&arr, idx).map_err(|e| {
                    build_error(
                        StatusCode::RemoteAgentResponseProcessError,
                        format!("read resolveEndpointPair[{idx}]: {e}"),
                    )
                })?;
                if el.is_null() {
                    parts.push(String::new());
                } else {
                    let js: JString = el.into();
                    parts.push(env.get_string(&js).map(|s| s.into()).unwrap_or_default());
                }
            }
            Ok((parts.remove(0), parts.remove(0)))
        })
    })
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
        None => {
            return crate::helpers::jni_error_json(&mut env, "StreamingRemoteAgent handle null", 0)
        }
    };
    let inputs_str: String = match env.get_string(&inputs_json) {
        Ok(s) => s.into(),
        Err(_) => String::new(),
    };
    let inputs: HashMap<String, serde_json::Value> = if inputs_str.is_empty() {
        HashMap::new()
    } else {
        match serde_json::from_str(&inputs_str) {
            Ok(v) => v,
            Err(e) => {
                return crate::helpers::jni_error_json(&mut env, &format!("parse inputs: {e}"), 0)
            }
        }
    };
    // Mirror Java `invoke(inputs, timeoutSeconds)`: null -> 0.0 (client default).
    let result = crate::TOKIO_RUNTIME.block_on(async { agent.invoke(inputs, timeout).await });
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
        None => {
            return crate::helpers::jni_error_json(&mut env, "StreamingRemoteAgent handle null", 0)
        }
    };
    // Hold a GlobalRef to the Java Consumer so the forwarder can call
    // `onEvent.accept(Map)` while the invoke future is awaited.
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
    let inputs: HashMap<String, serde_json::Value> = if inputs_str.is_empty() {
        HashMap::new()
    } else {
        match serde_json::from_str(&inputs_str) {
            Ok(v) => v,
            Err(e) => {
                return crate::helpers::jni_error_json(&mut env, &format!("parse inputs: {e}"), 0)
            }
        }
    };

    // mpsc channel: StreamingRemoteAgent pushes host-transformed frames; a
    // forwarder task drains them into the Java Consumer.accept(map). Both the
    // agent call and the forwarder live inside the same `block_on` so we can
    // `await` the forwarder before returning - otherwise the terminal frame
    // races the native return and the A2A COMPLETED event can be dropped (cf.
    // a2a-completed-event-loss).
    let result = crate::TOKIO_RUNTIME.block_on(async move {
        let (tx, mut rx) = futures::channel::mpsc::channel::<RemoteStreamFrame>(64);
        let consumer_for_fwd = consumer_arc.clone();
        let forwarder = tokio::spawn(async move {
            use futures::StreamExt;
            while let Some(frame) = rx.next().await {
                if let Err(e) = forward_frame_to_java_consumer(consumer_for_fwd.clone(), &frame) {
                    log::warn!(
                        "StreamingRemoteAgent: forward frame to Java Consumer failed: {}",
                        e
                    );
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
        // Mirrors Java `boolean cancelRemoteTask`: the client's "accepted" flag.
        Ok(accepted) => accepted as jboolean,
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
        let boxed = Box::from_raw(handle as *mut Arc<dyn A2aCapableRemoteAgent>);
        // Drop the registry mirror (the Java `removeAgent` path leaves a stale
        // entry until destroy — acceptable: the demo never removes remote
        // agents mid-run, and a stale entry re-falls-back through Java).
        unregister_remote_agent(boxed.agent_id());
        drop(boxed);
    }
}

// ---------------------------------------------------------------------------
// helpers
// ---------------------------------------------------------------------------

fn deref_agent(handle: jlong) -> Option<&'static (dyn A2aCapableRemoteAgent + 'static)> {
    if handle == 0 {
        return None;
    }
    // Safety: handle came from Box::into_raw in native_create and the agent
    // lives until native_destroy. We only read shared trait methods.
    unsafe {
        let arc_ref: &'static Arc<dyn A2aCapableRemoteAgent> =
            &*(handle as *const Arc<dyn A2aCapableRemoteAgent>);
        Some(Arc::as_ref(arc_ref))
    }
}

/// Serialize a `RemoteInvokeResult` (or an error) as a JSON `jstring` for Java,
/// using a uniform envelope so the Java shell can branch on `result_type`:
///   - ok:    `{"result_type":"ok","data":{...map...}}`
///   - error: `{"result_type":"error","code":N,"message":"..."}`
fn result_json_or_error(
    env: &mut JNIEnv,
    result: Result<HashMap<String, serde_json::Value>, BaseError>,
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
) -> Result<(), BaseError> {
    tokio::task::block_in_place(|| {
        let vm_ptr = crate::JVM_RAW.load(std::sync::atomic::Ordering::SeqCst);
        if vm_ptr.is_null() {
            return Err(build_error(
                StatusCode::RemoteAgentExecutionError,
                "JVM not initialized for stream callback",
            ));
        }
        let vm = unsafe { jni::JavaVM::from_raw(vm_ptr) }.map_err(|e| {
            build_error(
                StatusCode::RemoteAgentExecutionError,
                format!("reconstruct JavaVM: {e}"),
            )
        })?;
        let mut env = vm.attach_current_thread_permanently().map_err(|e| {
            build_error(
                StatusCode::RemoteAgentExecutionError,
                format!("attach to JVM: {e}"),
            )
        })?;
        let consumer = consumer_ref.as_ref();
        // Build the Map + call accept inside a local frame so the per-frame
        // Java objects are freed when the frame pops. Without this, every
        // frame's Map accumulates as a local ref on this permanent thread and
        // leaks across calls.
        run_in_local_frame(&mut env, |env| {
            let payload_map = frame.payload.clone().unwrap_or(serde_json::Value::Null);
            let j_map = match payload_map {
                serde_json::Value::Object(_) | serde_json::Value::Null => {
                    let map: HashMap<String, serde_json::Value> = match payload_map {
                        serde_json::Value::Object(obj) => {
                            obj.iter().map(|(k, v)| (k.clone(), v.clone())).collect()
                        }
                        _ => HashMap::new(),
                    };
                    serde_to_java_map(env, &map)
                }
                other => {
                    // Non-object payload: wrap as {"output": payload} so Java
                    // Consumer sees a Map.
                    let mut m = HashMap::new();
                    m.insert("output".to_string(), other);
                    serde_to_java_map(env, &m)
                }
            }?;
            env.call_method(
                consumer,
                "accept",
                "(Ljava/lang/Object;)V",
                &[jni::objects::JValue::Object(&j_map)],
            )
            .map(|_| ())
            .map_err(|e| {
                build_error(
                    StatusCode::RemoteAgentExecutionError,
                    format!("Java Consumer.accept failed: {e}"),
                )
            })
        })
    })
}

// ---------------------------------------------------------------------------
// Java ↔ Rust data conversion helpers (the thin data pipe)
// ---------------------------------------------------------------------------

/// Frame-level error: either a `jni::Error` (from the local-frame machinery
/// itself) or a business `BaseError` (propagated from the closure). Used as
/// the `E` of `JNIEnv::with_local_frame`, which requires `E: From<jni::Error>`.
/// Carrying `BaseError` through preserves the original status code + params.
enum FrameError {
    Jni(jni::errors::Error),
    Core(BaseError),
}

impl From<jni::errors::Error> for FrameError {
    fn from(e: jni::errors::Error) -> Self {
        FrameError::Jni(e)
    }
}

impl From<BaseError> for FrameError {
    fn from(e: BaseError) -> Self {
        FrameError::Core(e)
    }
}

/// Run `f` inside a JNI local reference frame on an already-attached `env`.
/// Every `JObject` `f` creates is freed when the frame pops, so the caller
/// can reborrow `env` freely (jni 0.21 otherwise rejects multiple simultaneous
/// `JObject` borrows) AND there is no local-ref accumulation on permanent
/// threads (e.g. the tokio worker that drains invokeStreaming frames).
/// `f` must return owned Rust data, not a `JObject`.
fn run_in_local_frame<R>(
    env: &mut JNIEnv,
    f: impl FnOnce(&mut JNIEnv) -> Result<R, BaseError>,
) -> Result<R, BaseError> {
    let frame_result: std::result::Result<R, FrameError> =
        env.with_local_frame(16, |env| f(env).map_err(FrameError::Core));
    match frame_result {
        Ok(r) => Ok(r),
        Err(FrameError::Core(e)) => Err(e),
        Err(FrameError::Jni(e)) => Err(build_error(
            StatusCode::RemoteAgentResponseProcessError,
            format!("jni local frame error: {e}"),
        )),
    }
}

/// Build a `java.util.HashMap<String,Object>` from a Rust
/// `HashMap<String, serde_json::Value>`. Each value is recursively converted
/// via [`serde_value_to_java_object`].
fn serde_to_java_map<'local>(
    env: &mut JNIEnv<'local>,
    map: &HashMap<String, serde_json::Value>,
) -> Result<JObject<'local>, BaseError> {
    let j_map = env
        .new_object("java/util/HashMap", "()V", &[])
        .map_err(|e| {
            build_error(
                StatusCode::RemoteAgentResponseProcessError,
                format!("new HashMap: {e}"),
            )
        })?;
    for (k, v) in map {
        let j_key = env
            .new_string(k)
            .map_err(|e| {
                build_error(
                    StatusCode::RemoteAgentResponseProcessError,
                    format!("new_string key: {e}"),
                )
            })?
            .into();
        let j_val = serde_value_to_java_object(env, v)?;
        env.call_method(
            &j_map,
            "put",
            "(Ljava/lang/Object;Ljava/lang/Object;)Ljava/lang/Object;",
            &[
                jni::objects::JValue::Object(&j_key),
                jni::objects::JValue::Object(&j_val),
            ],
        )
        .map_err(|e| {
            build_error(
                StatusCode::RemoteAgentResponseProcessError,
                format!("HashMap.put: {e}"),
            )
        })?;
    }
    Ok(j_map)
}

/// Recursively convert a `serde_json::Value` into the analogous Java object:
/// - Null → `null` (JObject::null)
/// - Bool → `java.lang.Boolean`
/// - Number (i64/u64/f64) → `java.lang.Long` / `java.lang.Double`
/// - String → `java.lang.String`
/// - Array → `java.util.ArrayList<Object>`
/// - Object → `java.util.HashMap<String,Object>`
fn serde_value_to_java_object<'local>(
    env: &mut JNIEnv<'local>,
    v: &serde_json::Value,
) -> Result<JObject<'local>, BaseError> {
    match v {
        serde_json::Value::Null => Ok(JObject::null()),
        serde_json::Value::Bool(b) => env
            .new_object(
                "java/lang/Boolean",
                "(Z)V",
                &[jni::objects::JValue::Bool(if *b { 1 } else { 0 })],
            )
            .map_err(|e| {
                build_error(
                    StatusCode::RemoteAgentResponseProcessError,
                    format!("new Boolean: {e}"),
                )
            }),
        serde_json::Value::Number(n) => {
            if let Some(i) = n.as_i64() {
                env.new_object("java/lang/Long", "(J)V", &[jni::objects::JValue::Long(i)])
                    .map_err(|e| {
                        build_error(
                            StatusCode::RemoteAgentResponseProcessError,
                            format!("new Long: {e}"),
                        )
                    })
            } else if let Some(f) = n.as_f64() {
                env.new_object(
                    "java/lang/Double",
                    "(D)V",
                    &[jni::objects::JValue::Double(f)],
                )
                .map_err(|e| {
                    build_error(
                        StatusCode::RemoteAgentResponseProcessError,
                        format!("new Double: {e}"),
                    )
                })
            } else {
                // Fallback: stringify.
                env.new_string(v.to_string())
                    .map(|s| s.into())
                    .map_err(|e| {
                        build_error(
                            StatusCode::RemoteAgentResponseProcessError,
                            format!("new_string number fallback: {e}"),
                        )
                    })
            }
        }
        serde_json::Value::String(s) => env.new_string(s).map(|js| js.into()).map_err(|e| {
            build_error(
                StatusCode::RemoteAgentResponseProcessError,
                format!("new_string: {e}"),
            )
        }),
        serde_json::Value::Array(arr) => {
            let list = env
                .new_object("java/util/ArrayList", "()V", &[])
                .map_err(|e| {
                    build_error(
                        StatusCode::RemoteAgentResponseProcessError,
                        format!("new ArrayList: {e}"),
                    )
                })?;
            for item in arr {
                let j_item = serde_value_to_java_object(env, item)?;
                env.call_method(
                    &list,
                    "add",
                    "(Ljava/lang/Object;)Z",
                    &[jni::objects::JValue::Object(&j_item)],
                )
                .map_err(|e| {
                    build_error(
                        StatusCode::RemoteAgentResponseProcessError,
                        format!("ArrayList.add: {e}"),
                    )
                })?;
            }
            Ok(list)
        }
        serde_json::Value::Object(obj) => {
            let j_map = env
                .new_object("java/util/HashMap", "()V", &[])
                .map_err(|e| {
                    build_error(
                        StatusCode::RemoteAgentResponseProcessError,
                        format!("new HashMap: {e}"),
                    )
                })?;
            for (k, val) in obj {
                let j_key = env
                    .new_string(k)
                    .map_err(|e| {
                        build_error(
                            StatusCode::RemoteAgentResponseProcessError,
                            format!("new_string key: {e}"),
                        )
                    })?
                    .into();
                let j_val = serde_value_to_java_object(env, val)?;
                env.call_method(
                    &j_map,
                    "put",
                    "(Ljava/lang/Object;Ljava/lang/Object;)Ljava/lang/Object;",
                    &[
                        jni::objects::JValue::Object(&j_key),
                        jni::objects::JValue::Object(&j_val),
                    ],
                )
                .map_err(|e| {
                    build_error(
                        StatusCode::RemoteAgentResponseProcessError,
                        format!("HashMap.put: {e}"),
                    )
                })?;
            }
            Ok(j_map)
        }
    }
}
