//! JNI-backed `RemoteClient` — wraps a Java `A2ARemoteClient` object as a Rust
//! [`RemoteClient`] impl.
//!
//! Pattern mirrors [`JniCallbackTool`] (impl [`Tool`]) and
//! [`JniKvStoreCheckpointer`] (impl [`Checkpointer`]): store a `GlobalRef` to
//! the Java object, and on each trait method `block_in_place` + attach to the
//! JVM (via `JVM_RAW`) + `call_method` back into Java.
//!
//! Why this exists: the Java `StreamingRemoteAgent` facade is being sunk to
//! Rust ([`openjiuwen_core::runner::remoteclient::StreamingRemoteAgent`]).
//! That Rust struct holds an `Arc<dyn RemoteClient>`. The Java `A2ARemoteClient`
//! owns the `agentCardResolver`-based dynamic url discovery + the
//! `JniA2aClient` native streaming poll loop — logic that must stay on the
//! Java side (the resolver is a demo-supplied Java object whose runtime state
//! Rust cannot reach). So the JNI host wraps that Java `A2ARemoteClient` in
//! this struct and hands it to the Rust `StreamingRemoteAgent`.
//!
//! Boundary: `RemoteClient::invoke`/`stream` take `HashMap<String,
//! serde_json::Value>` (Rust). This struct converts that to a Java
//! `java.util.Map<String,Object>` (recursively) before calling
//! `A2ARemoteClient.invoke`/`invokeStreaming`/`stream`, and converts the Java
//! result back to `HashMap`/`Vec<RemoteStreamFrame>`.

use std::sync::Arc;

use async_trait::async_trait;
use futures::StreamExt;
use jni::objects::{JObject, JString, JValue};
use jni::JNIEnv;

use openjiuwen_core::common::exception::{build_error, BaseError, StatusCode};
use openjiuwen_core::runner::remoteclient::{
    ProtocolEnum, RemoteClient, RemoteInvokeResult, RemoteStreamFrame,
};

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
/// threads (e.g. the tokio worker that drains `invokeStreaming` frames).
/// `f` must return owned Rust data, not a `JObject`.
pub(crate) fn run_in_local_frame<R>(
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

/// Wraps a Java `A2ARemoteClient` as a Rust `RemoteClient`.
pub struct JniA2aRemoteClient {
    client_ref: Arc<jni::objects::GlobalRef>,
}

impl JniA2aRemoteClient {
    /// Build from a `GlobalRef` to a Java `A2ARemoteClient` instance.
    pub fn new(client_ref: jni::objects::GlobalRef) -> Self {
        Self {
            client_ref: Arc::new(client_ref),
        }
    }

    /// Attach to the JVM on the current (tokio worker) thread and run a
    /// closure with a `JNIEnv` inside a local reference frame. All `JObject`s
    /// created during the call are freed when the frame pops, so the closure
    /// can borrow `env` repeatedly (jni 0.21 otherwise rejects multiple
    /// simultaneous `JObject` borrows). The closure must return owned Rust
    /// data (`R`), not a `JObject`. Mirrors `JniStreamCallback::send_chunk` /
    /// `JniCallbackTool::invoke` plus a local frame.
    fn with_env_frame<R>(
        &self,
        f: impl FnOnce(&mut JNIEnv, &jni::objects::GlobalRef) -> Result<R, BaseError>,
    ) -> Result<R, BaseError> {
        tokio::task::block_in_place(|| {
            let vm_ptr = crate::JVM_RAW.load(std::sync::atomic::Ordering::SeqCst);
            if vm_ptr.is_null() {
                return Err(build_error(
                    StatusCode::RemoteAgentExecutionError,
                    "JVM not initialized for JniA2aRemoteClient",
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
            let client_ref = self.client_ref.as_ref();
            // Run inside a local frame so helper-created JObjects are scoped to
            // the call (jni 0.21 otherwise rejects multiple simultaneous
            // JObject borrows of `env`).
            run_in_local_frame(&mut env, |env| f(env, client_ref))
        })
    }
}

#[async_trait]
impl RemoteClient for JniA2aRemoteClient {
    fn protocol(&self) -> ProtocolEnum {
        ProtocolEnum::A2a
    }

    async fn start(&self) -> Result<(), BaseError> {
        self.with_env_frame(|env, r| call_void_method(env, r, "start", "()V"))
    }

    async fn stop(&self) -> Result<(), BaseError> {
        self.with_env_frame(|env, r| call_void_method(env, r, "stop", "()V"))
    }

    fn is_started(&self) -> bool {
        self.with_env_frame(|env, r| match env.call_method(r, "isStarted", "()Z", &[]) {
            Ok(jv) => Ok(jv.z().unwrap_or(false)),
            Err(_) => Ok(false),
        })
        .unwrap_or(false)
    }

    fn is_stopped(&self) -> bool {
        !self.is_started()
    }

    async fn invoke(
        &self,
        inputs: std::collections::HashMap<String, serde_json::Value>,
        timeout: f64,
    ) -> Result<RemoteInvokeResult, BaseError> {
        self.with_env_frame(|env, r| {
            let j_map = serde_to_java_map(env, &inputs)?;
            let j_timeout = new_java_double(env, timeout)?;
            let res = env.call_method(
                r,
                "invoke",
                "(Ljava/util/Map;Ljava/lang/Double;)Ljava/util/Map;",
                &[JValue::Object(&j_map), JValue::Object(&j_timeout)],
            );
            let returned = res.map_err(|e| {
                build_error(
                    StatusCode::RemoteAgentExecutionError,
                    format!("Java A2ARemoteClient.invoke failed: {e}"),
                )
            })?;
            let obj = returned.l().map_err(|e| {
                build_error(
                    StatusCode::RemoteAgentResponseProcessError,
                    format!("invoke result not an object: {e}"),
                )
            })?;
            java_object_to_invoke_result(env, &obj)
        })
    }

    async fn stream(
        &self,
        inputs: std::collections::HashMap<String, serde_json::Value>,
        timeout: f64,
    ) -> Result<Vec<RemoteStreamFrame>, BaseError> {
        self.with_env_frame(|env, r| {
            let j_map = serde_to_java_map(env, &inputs)?;
            let j_timeout = new_java_double(env, timeout)?;
            let res = env.call_method(
                r,
                "stream",
                "(Ljava/util/Map;Ljava/lang/Double;)Ljava/util/Iterator;",
                &[JValue::Object(&j_map), JValue::Object(&j_timeout)],
            );
            let iter_obj = res.map_err(|e| {
                build_error(
                    StatusCode::RemoteAgentExecutionError,
                    format!("Java A2ARemoteClient.stream failed: {e}"),
                )
            })?;
            let iter = iter_obj.l().map_err(|e| {
                build_error(
                    StatusCode::RemoteAgentResponseProcessError,
                    format!("stream result not an iterator: {e}"),
                )
            })?;
            collect_iterator_to_frames(env, &iter)
        })
    }

    async fn cancel_task(&self, task_id: &str) -> Result<bool, BaseError> {
        self.with_env_frame(|env, r| {
            let j_task = env.new_string(task_id).map_err(|e| {
                build_error(
                    StatusCode::RemoteAgentExecutionError,
                    format!("new_string task_id: {e}"),
                )
            })?;
            match env.call_method(
                r,
                "cancelTask",
                "(Ljava/lang/String;)Z",
                &[JValue::Object(&j_task.into())],
            ) {
                Ok(jv) => Ok(jv.z().unwrap_or(false)),
                Err(e) => Err(build_error(
                    StatusCode::RemoteAgentExecutionError,
                    format!("Java A2ARemoteClient.cancelTask failed: {e}"),
                )),
            }
        })
    }
}

// ---------------------------------------------------------------------------
// Java ↔ Rust value conversion helpers
// ---------------------------------------------------------------------------

fn call_void_method(
    env: &mut JNIEnv,
    obj: &jni::objects::GlobalRef,
    name: &str,
    sig: &str,
) -> Result<(), BaseError> {
    env.call_method(obj, name, sig, &[])
        .map(|_| ())
        .map_err(|e| {
            build_error(
                StatusCode::RemoteAgentExecutionError,
                format!("Java {name} failed: {e}"),
            )
        })
}

/// `env.is_instance_of` as a free function so each call is an independent
/// short-lived `&mut env` reborrow (a closure capturing `&mut env` would hold
/// the borrow across the whole match and lock out subsequent `call_method`s).
fn check_is_instance(env: &mut JNIEnv, obj: &JObject, name: &str) -> bool {
    env.is_instance_of(obj, name).unwrap_or(false)
}

/// Build a `java.lang.Double` from an `f64`. Returns a `JObject` (local ref,
/// scoped to the caller's local frame).
///
/// Lifetime note: the signature is `<'local>(env: &mut JNIEnv<'local>) ->
/// JObject<'local>` (NOT `&'a mut JNIEnv<'a>`). Binding the `&mut` borrow to
/// `JNIEnv`'s own lifetime parameter makes `'local` invariant, which rejects
/// the sequential reborrow sequence `new_object -> new_object -> call_method`
/// that this conversion requires. Leaving the `&mut` borrow elided keeps
/// `'local` covariant so the compiler can shorten it per-call - the same
/// pattern `jni_checkpointer::with_jni_env` uses.
fn new_java_double<'local>(env: &mut JNIEnv<'local>, v: f64) -> Result<JObject<'local>, BaseError> {
    env.new_object("java/lang/Double", "(D)V", &[JValue::Double(v)])
        .map_err(|e| {
            build_error(
                StatusCode::RemoteAgentResponseProcessError,
                format!("new java/lang/Double: {e}"),
            )
        })
}

/// Build a `java.util.HashMap<String,Object>` from a Rust
/// `HashMap<String, serde_json::Value>`. Each value is recursively converted
/// via [`serde_value_to_java_object`]. Pub(crate) so the streaming-forwarder
/// in `jni_streaming_remote_agent` can reuse it to build the Java
/// `Consumer<Map>` payloads.
pub(crate) fn serde_to_java_map<'local>(
    env: &mut JNIEnv<'local>,
    map: &std::collections::HashMap<String, serde_json::Value>,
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
            &[JValue::Object(&j_key), JValue::Object(&j_val)],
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
                &[JValue::Bool(if *b { 1 } else { 0 })],
            )
            .map_err(|e| {
                build_error(
                    StatusCode::RemoteAgentResponseProcessError,
                    format!("new Boolean: {e}"),
                )
            }),
        serde_json::Value::Number(n) => {
            if let Some(i) = n.as_i64() {
                env.new_object("java/lang/Long", "(J)V", &[JValue::Long(i)])
                    .map_err(|e| {
                        build_error(
                            StatusCode::RemoteAgentResponseProcessError,
                            format!("new Long: {e}"),
                        )
                    })
            } else if let Some(f) = n.as_f64() {
                env.new_object("java/lang/Double", "(D)V", &[JValue::Double(f)])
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
                    &[JValue::Object(&j_item)],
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
                    &[JValue::Object(&j_key), JValue::Object(&j_val)],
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

/// Convert a Java `Map<String,Object>` (the result of `invoke`/`invokeStreaming`)
/// into a Rust `HashMap<String, serde_json::Value>`.
fn java_object_to_invoke_result(
    env: &mut JNIEnv,
    obj: &JObject,
) -> Result<RemoteInvokeResult, BaseError> {
    let mut out = RemoteInvokeResult::new();
    if obj.is_null() {
        return Ok(out);
    }
    // entrySet() → Set<Map.Entry> → iterate
    let entry_set = env
        .call_method(obj, "entrySet", "()Ljava/util/Set;", &[])
        .map_err(|e| {
            build_error(
                StatusCode::RemoteAgentResponseProcessError,
                format!("Map.entrySet: {e}"),
            )
        })?;
    let entry_set_obj = entry_set.l().map_err(|e| {
        build_error(
            StatusCode::RemoteAgentResponseProcessError,
            format!("entrySet not object: {e}"),
        )
    })?;
    let iter = env
        .call_method(&entry_set_obj, "iterator", "()Ljava/util/Iterator;", &[])
        .map_err(|e| {
            build_error(
                StatusCode::RemoteAgentResponseProcessError,
                format!("Set.iterator: {e}"),
            )
        })?;
    let iter_obj = iter.l().map_err(|e| {
        build_error(
            StatusCode::RemoteAgentResponseProcessError,
            format!("iterator not object: {e}"),
        )
    })?;

    loop {
        let has_next = env
            .call_method(&iter_obj, "hasNext", "()Z", &[])
            .map_err(|e| {
                build_error(
                    StatusCode::RemoteAgentResponseProcessError,
                    format!("Iterator.hasNext: {e}"),
                )
            })?;
        if !has_next.z().unwrap_or(false) {
            break;
        }
        let next = env
            .call_method(&iter_obj, "next", "()Ljava/lang/Object;", &[])
            .map_err(|e| {
                build_error(
                    StatusCode::RemoteAgentResponseProcessError,
                    format!("Iterator.next: {e}"),
                )
            })?;
        let entry = next.l().map_err(|e| {
            build_error(
                StatusCode::RemoteAgentResponseProcessError,
                format!("next not object: {e}"),
            )
        })?;
        let j_key = env
            .call_method(&entry, "getKey", "()Ljava/lang/Object;", &[])
            .map_err(|e| {
                build_error(
                    StatusCode::RemoteAgentResponseProcessError,
                    format!("Entry.getKey: {e}"),
                )
            })?;
        let j_val = env
            .call_method(&entry, "getValue", "()Ljava/lang/Object;", &[])
            .map_err(|e| {
                build_error(
                    StatusCode::RemoteAgentResponseProcessError,
                    format!("Entry.getValue: {e}"),
                )
            })?;

        let key_str = jstring_to_string(env, &j_key.l().unwrap_or_default().into());
        let val = java_object_to_serde_value(env, &j_val.l().unwrap_or_default().into());
        out.insert(key_str, val);
    }
    Ok(out)
}

/// Drain a Java `Iterator<Object>` (the result of `stream`) into a
/// `Vec<RemoteStreamFrame>`. Each element is a `Map<String,Object>` (an A2A
/// event) → becomes a `RemoteStreamFrame { payload, done }`. The last element
/// is marked `done=true`; `done=false` otherwise (mirrors the Java
/// `StreamingRemoteAgent.wrapStream` + the Rust `A2aRemoteClient::stream`
/// final-frame convention).
fn collect_iterator_to_frames(
    env: &mut JNIEnv,
    iter: &JObject,
) -> Result<Vec<RemoteStreamFrame>, BaseError> {
    let mut frames = Vec::new();
    loop {
        let has_next = env.call_method(iter, "hasNext", "()Z", &[]).map_err(|e| {
            build_error(
                StatusCode::RemoteAgentResponseProcessError,
                format!("Iterator.hasNext: {e}"),
            )
        })?;
        if !has_next.z().unwrap_or(false) {
            break;
        }
        let next = env
            .call_method(iter, "next", "()Ljava/lang/Object;", &[])
            .map_err(|e| {
                build_error(
                    StatusCode::RemoteAgentResponseProcessError,
                    format!("Iterator.next: {e}"),
                )
            })?;
        let elem = next.l().map_err(|e| {
            build_error(
                StatusCode::RemoteAgentResponseProcessError,
                format!("next not object: {e}"),
            )
        })?;
        let payload = java_object_to_serde_value(env, &elem);
        frames.push(RemoteStreamFrame {
            payload: Some(payload),
            done: Some(false),
            error: None,
        });
    }
    if let Some(last) = frames.last_mut() {
        last.done = Some(true);
    } else {
        // Empty stream → single synthetic done frame (mirrors A2aRemoteClient::stream).
        frames.push(RemoteStreamFrame {
            payload: None,
            done: Some(true),
            error: None,
        });
    }
    Ok(frames)
}

/// Recursively convert a Java object (`String`/`Boolean`/`Long`/`Double`/
/// `Map`/`List`) into `serde_json::Value`.
fn java_object_to_serde_value(env: &mut JNIEnv, obj: &JObject) -> serde_json::Value {
    if obj.is_null() {
        return serde_json::Value::Null;
    }
    // `is_instance_of` is called as a free function (not a closure capturing
    // `&mut env`) so each call is a short-lived reborrow that releases before
    // the next `call_method` - a closure holding `&mut env` for the whole
    // match would lock `env` and reject every subsequent call.
    if check_is_instance(env, obj, "java/lang/String") {
        let s = jstring_to_string(env, obj);
        return serde_json::Value::String(s);
    }
    if check_is_instance(env, obj, "java/lang/Boolean") {
        let b = env
            .call_method(obj, "booleanValue", "()Z", &[])
            .map(|v| v.z().unwrap_or(false))
            .unwrap_or(false);
        return serde_json::Value::Bool(b);
    }
    if check_is_instance(env, obj, "java/lang/Long") {
        let l = env
            .call_method(obj, "longValue", "()J", &[])
            .map(|v| v.j().unwrap_or(0))
            .unwrap_or(0);
        return serde_json::json!(l);
    }
    if check_is_instance(env, obj, "java/lang/Double") {
        let d = env
            .call_method(obj, "doubleValue", "()D", &[])
            .map(|v| v.d().unwrap_or(0.0))
            .unwrap_or(0.0);
        return serde_json::json!(d);
    }
    if check_is_instance(env, obj, "java/util/Map") {
        let mut out = serde_json::Map::new();
        let entry_set = env
            .call_method(obj, "entrySet", "()Ljava/util/Set;", &[])
            .ok()
            .and_then(|v| v.l().ok());
        if let Some(entry_set_obj) = entry_set {
            let iter = env
                .call_method(&entry_set_obj, "iterator", "()Ljava/util/Iterator;", &[])
                .ok()
                .and_then(|v| v.l().ok());
            if let Some(iter_obj) = iter {
                loop {
                    let has_next = env
                        .call_method(&iter_obj, "hasNext", "()Z", &[])
                        .map(|v| v.z().unwrap_or(false))
                        .unwrap_or(false);
                    if !has_next {
                        break;
                    }
                    let next = env
                        .call_method(&iter_obj, "next", "()Ljava/lang/Object;", &[])
                        .ok()
                        .and_then(|v| v.l().ok());
                    if let Some(entry) = next {
                        let j_key = env
                            .call_method(&entry, "getKey", "()Ljava/lang/Object;", &[])
                            .ok()
                            .and_then(|v| v.l().ok())
                            .unwrap_or_default();
                        let j_val = env
                            .call_method(&entry, "getValue", "()Ljava/lang/Object;", &[])
                            .ok()
                            .and_then(|v| v.l().ok())
                            .unwrap_or_default();
                        let key_str = jstring_to_string(env, &j_key);
                        let val = java_object_to_serde_value(env, &j_val);
                        out.insert(key_str, val);
                    }
                }
            }
        }
        return serde_json::Value::Object(out);
    }
    if check_is_instance(env, obj, "java/util/List") {
        let mut arr = Vec::new();
        let iter = env
            .call_method(obj, "iterator", "()Ljava/util/Iterator;", &[])
            .ok()
            .and_then(|v| v.l().ok());
        if let Some(iter_obj) = iter {
            loop {
                let has_next = env
                    .call_method(&iter_obj, "hasNext", "()Z", &[])
                    .map(|v| v.z().unwrap_or(false))
                    .unwrap_or(false);
                if !has_next {
                    break;
                }
                let next = env
                    .call_method(&iter_obj, "next", "()Ljava/lang/Object;", &[])
                    .ok()
                    .and_then(|v| v.l().ok())
                    .unwrap_or_default();
                arr.push(java_object_to_serde_value(env, &next));
            }
        }
        return serde_json::Value::Array(arr);
    }
    // Fallback: toString().
    let s = env
        .call_method(obj, "toString", "()Ljava/lang/String;", &[])
        .ok()
        .and_then(|v| v.l().ok())
        .map(|o| jstring_to_string(env, &o))
        .unwrap_or_default();
    serde_json::Value::String(s)
}

/// Convert a Java `String` (or any object whose toString is meaningful) to a
/// Rust `String`.
fn jstring_to_string(env: &mut JNIEnv, obj: &JObject) -> String {
    if obj.is_null() {
        return String::new();
    }
    // If it's a String, extract directly.
    if env.is_instance_of(obj, "java/lang/String").unwrap_or(false) {
        let local: JObject<'_> = env.new_local_ref(obj).unwrap_or(JObject::null());
        let js = JString::from(local);
        return env.get_string(&js).map(|s| s.into()).unwrap_or_default();
    }
    // Otherwise call toString().
    match env.call_method(obj, "toString", "()Ljava/lang/String;", &[]) {
        Ok(v) => match v.l() {
            Ok(o) => {
                let js = JString::from(o);
                env.get_string(&js).map(|s| s.into()).unwrap_or_default()
            }
            Err(_) => String::new(),
        },
        Err(_) => String::new(),
    }
}
