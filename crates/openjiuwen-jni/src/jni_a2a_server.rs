//! JNI bridge for the Rust A2A SERVER.
//!
//! Java `JniA2aServer.nativeServe(cardJson, handler, host, port)` builds an
//! `AgentCard` + a [`JavaExecutor`] (impl `AgentExecutor`, holds a `GlobalRef`
//! to the Java `A2aAgentHandler`) and spawns [`serve_with_shutdown`] on
//! `TOKIO_RUNTIME`. `nativeShutdown(id)` signals graceful shutdown (axum
//! `with_graceful_shutdown`) and joins the serve task.
//!
//! `JavaExecutor::execute` calls back into Java via the static bridge
//! `JniA2aServer.dispatchStream(handler, inputsJson, taskId, sessionId,
//! metadataJson)` which returns a `java.util.Iterator<String>` (each element a
//! JSON chunk, e.g. `{"output":"..."}`). A `spawn_blocking` task attaches the
//! JVM thread permanently and pulls `hasNext()/next()`, feeding events through
//! an mpsc channel as `response_chunk` artifacts (append=true) + a terminal
//! `response_result` artifact (accumulated text) + `Task(Completed)`. This
//! mirrors nav/pc's `_chunk`/`_result` convention so the Rust client's
//! `collect_final_text` filter works end-to-end.
//!
//! The LF `ExecutorContext` carries no streaming flag, so - like nav/pc - we
//! always call `handler.stream(...)`; a blocking-only Java handler simply
//! yields a single chunk.

use std::collections::HashMap;
use std::sync::Arc;

use jni::objects::{GlobalRef, JClass, JObject, JString, JValue};
use jni::sys::{jint, jlong};
use jni::JNIEnv;
use lazy_static::lazy_static;
use tokio::sync::{mpsc, oneshot};
use tokio::task::JoinHandle;
use tokio_stream::wrappers::ReceiverStream;

use futures::stream::BoxStream;
use openjiuwen_core::common::exception::{build_error, BaseError, StatusCode};
use openjiuwen_core::extension::a2a::server::{
    build_card_from_json, serve_with_shutdown, A2AError, AgentExecutor, Artifact, ExecutorContext,
    Part, StreamResponse, Task, TaskArtifactUpdateEvent, TaskState, TaskStatus,
};

const CLASS_PATH: &str = "com/openjiuwen/jni/JniA2aServer";

/// One running A2A server: a shutdown signal + the spawned serve task.
struct ServerHandle {
    shutdown_tx: Option<oneshot::Sender<()>>,
    join: JoinHandle<Result<(), BaseError>>,
}

lazy_static! {
    static ref A2A_SERVER_REGISTRY: std::sync::Mutex<HashMap<u64, ServerHandle>> =
        std::sync::Mutex::new(HashMap::new());
    static ref NEXT_ID: Arc<std::sync::atomic::AtomicU64> =
        Arc::new(std::sync::atomic::AtomicU64::new(1));
}

/// Rust `AgentExecutor` backed by a Java `A2aAgentHandler` (held via `GlobalRef`).
pub struct JavaExecutor {
    handler_ref: Arc<GlobalRef>,
}

impl JavaExecutor {
    pub fn new(handler_ref: GlobalRef) -> Self {
        Self {
            handler_ref: Arc::new(handler_ref),
        }
    }
}

impl AgentExecutor for JavaExecutor {
    fn execute(
        &self,
        ctx: ExecutorContext,
    ) -> BoxStream<'static, Result<StreamResponse, A2AError>> {
        let task_id: String = ctx.task_id.clone();
        let context_id: String = ctx.context_id.clone();
        let (inputs_json, metadata_json) = build_inputs_from_ctx(&ctx);
        let handler_ref = self.handler_ref.clone();
        let (tx, rx) = mpsc::channel::<Result<StreamResponse, A2AError>>(32);

        let task_id_for_task = task_id.clone();
        let context_id_for_task = context_id.clone();
        tokio::task::spawn_blocking(move || {
            pull_stream_blocking(
                handler_ref,
                inputs_json,
                task_id_for_task,
                context_id_for_task,
                metadata_json,
                tx,
            );
        });

        Box::pin(ReceiverStream::new(rx))
    }

    fn cancel(
        &self,
        ctx: ExecutorContext,
    ) -> BoxStream<'static, Result<StreamResponse, A2AError>> {
        let task_id = ctx.task_id.clone();
        let context_id = ctx.context_id.clone();
        let handler_ref = self.handler_ref.clone();
        let cancel_task_id = task_id.clone();
        // Best-effort: tell the Java handler to cancel (fire-and-forget), then
        // immediately emit Task(Canceled) so the client's stream terminates.
        tokio::task::spawn_blocking(move || {
            let _ = call_java_cancel(&handler_ref, &cancel_task_id);
        });
        let task = Task {
            id: task_id,
            context_id,
            status: TaskStatus {
                state: TaskState::Canceled,
                message: None,
                timestamp: None,
            },
            artifacts: None,
            history: None,
            metadata: None,
        };
        Box::pin(futures::stream::once(async move {
            Ok(StreamResponse::Task(task))
        }))
    }
}

/// Build the Java-side inputs JSON + metadata JSON from an `ExecutorContext`.
///
/// `inputs` mirrors what `A2ATransformer.to_a2a_request` expects on the client
/// side: `{query, conversation_id, task_id}`. The Java bridge
/// (`dispatchStream`) parses this into a `Map<String,Object>` and an
/// `A2aRequestContext` before calling `handler.stream(inputs, ctx)`.
fn build_inputs_from_ctx(ctx: &ExecutorContext) -> (String, String) {
    let query = ctx
        .message
        .as_ref()
        .and_then(|m| m.parts.iter().find_map(|p| p.as_text().map(|s| s.to_string())))
        .unwrap_or_default();
    let inputs = serde_json::json!({
        "query": query,
        "conversation_id": ctx.context_id,
        "task_id": ctx.task_id,
    });
    let metadata = ctx
        .metadata
        .as_ref()
        .map(|m| serde_json::to_value(m).unwrap_or(serde_json::Value::Null))
        .unwrap_or(serde_json::Value::Null);
    (inputs.to_string(), metadata.to_string())
}

/// Emit a terminal `Task(Failed)` and log the error. Used by
/// [`pull_stream_blocking`] on any JNI/Java failure so the client's stream
/// always terminates (never hangs waiting for a `Task(Completed)`).
fn emit_failed(
    tx: &mpsc::Sender<Result<StreamResponse, A2AError>>,
    task_id: String,
    context_id: String,
    msg: &str,
) {
    log::error!("JavaExecutor: {}", msg);
    let task = Task {
        id: task_id,
        context_id,
        status: TaskStatus {
            state: TaskState::Failed,
            message: None,
            timestamp: None,
        },
        artifacts: None,
        history: None,
        metadata: None,
    };
    let _ = tx.blocking_send(Ok(StreamResponse::Task(task)));
}

/// Blocking pull loop: attach the JVM, call `dispatchStream`, drain the Java
/// iterator, emit `response_chunk` artifacts + terminal `response_result` +
/// `Task(Completed)`. Runs on a `spawn_blocking` thread so it doesn't stall a
/// tokio worker while the Java handler blocks (e.g. on an LLM).
fn pull_stream_blocking(
    handler_ref: Arc<GlobalRef>,
    inputs_json: String,
    task_id: String,
    context_id: String,
    metadata_json: String,
    tx: mpsc::Sender<Result<StreamResponse, A2AError>>,
) {
    let vm_ptr = crate::JVM_RAW.load(std::sync::atomic::Ordering::SeqCst);
    if vm_ptr.is_null() {
        emit_failed(&tx, task_id, context_id, "JVM not initialized (JavaExecutor)");
        return;
    }
    let vm = match unsafe { jni::JavaVM::from_raw(vm_ptr) } {
        Ok(v) => v,
        Err(e) => {
            emit_failed(&tx, task_id, context_id, &format!("reconstruct JavaVM: {e}"));
            return;
        }
    };
    let mut env = match vm.attach_current_thread_permanently() {
        Ok(e) => e,
        Err(e) => {
            emit_failed(&tx, task_id, context_id, &format!("attach JVM: {e}"));
            return;
        }
    };

    // JniA2aServer.dispatchStream(handler, inputsJson, taskId, sessionId,
    //   metadataJson) -> java.util.Iterator<String> (each next() is a JSON chunk).
    let class = match env.find_class(CLASS_PATH) {
        Ok(c) => c,
        Err(e) => {
            emit_failed(&tx, task_id, context_id, &format!("find_class: {e}"));
            return;
        }
    };
    let j_inputs = match env.new_string(&inputs_json) {
        Ok(s) => s,
        Err(e) => {
            emit_failed(&tx, task_id, context_id, &format!("new_string inputs: {e}"));
            return;
        }
    };
    let j_taskid = match env.new_string(&task_id) {
        Ok(s) => s,
        Err(e) => {
            emit_failed(&tx, task_id, context_id, &format!("new_string taskId: {e}"));
            return;
        }
    };
    let j_ctxid = match env.new_string(&context_id) {
        Ok(s) => s,
        Err(e) => {
            emit_failed(&tx, task_id, context_id, &format!("new_string ctxId: {e}"));
            return;
        }
    };
    let j_meta = match env.new_string(&metadata_json) {
        Ok(s) => s,
        Err(e) => {
            emit_failed(&tx, task_id, context_id, &format!("new_string metadata: {e}"));
            return;
        }
    };
    let handler = handler_ref.as_obj();
    let iter_obj = match env
        .call_static_method(
            &class,
            "dispatchStream",
            "(Ljava/lang/Object;Ljava/lang/String;Ljava/lang/String;Ljava/lang/String;Ljava/lang/String;)Ljava/util/Iterator;",
            &[
                JValue::Object(handler),
                JValue::Object(&j_inputs.into()),
                JValue::Object(&j_taskid.into()),
                JValue::Object(&j_ctxid.into()),
                JValue::Object(&j_meta.into()),
            ],
        )
        .and_then(|r| r.l())
    {
        Ok(o) => o,
        Err(e) => {
            emit_failed(&tx, task_id, context_id, &format!("dispatchStream: {e}"));
            return;
        }
    };

    let mut accumulated = String::new();
    loop {
        let has_next = match env
            .call_method(&iter_obj, "hasNext", "()Z", &[])
            .and_then(|r| r.z())
        {
            Ok(b) => b,
            Err(e) => {
                emit_failed(&tx, task_id, context_id, &format!("iterator.hasNext: {e}"));
                return;
            }
        };
        if !has_next {
            break;
        }
        let next_obj = match env
            .call_method(&iter_obj, "next", "()Ljava/lang/Object;", &[])
            .and_then(|r| r.l())
        {
            Ok(o) => o,
            Err(e) => {
                emit_failed(&tx, task_id, context_id, &format!("iterator.next: {e}"));
                return;
            }
        };
        // next() returns a String (JSON chunk). Cast to JString and read.
        let jstr: JString = next_obj.into();
        let chunk_json: String = match env.get_string(&jstr) {
            Ok(s) => s.into(),
            Err(e) => {
                emit_failed(&tx, task_id, context_id, &format!("get_string chunk: {e}"));
                return;
            }
        };
        let chunk: serde_json::Value =
            serde_json::from_str(&chunk_json).unwrap_or(serde_json::Value::Null);
        // Java bridge yields {"__error__":"msg"} if handler.stream() threw.
        // Surface as Task(Failed) so the client's stream terminates with the
        // error text instead of a silent empty Completed.
        if let Some(err) = chunk.get("__error__").and_then(|v| v.as_str()) {
            emit_failed(&tx, task_id, context_id, &format!("handler: {err}"));
            return;
        }
        let text = chunk
            .get("output")
            .and_then(|v| v.as_str())
            .or_else(|| chunk.get("response").and_then(|v| v.as_str()))
            .unwrap_or("")
            .to_string();
        if !text.is_empty() {
            accumulated.push_str(&text);
        }
        let chunk_event = StreamResponse::ArtifactUpdate(TaskArtifactUpdateEvent {
            task_id: task_id.clone(),
            context_id: context_id.clone(),
            artifact: Artifact {
                artifact_id: "response_chunk".into(),
                name: None,
                description: None,
                parts: vec![Part::text(text)],
                metadata: None,
                extensions: None,
            },
            append: Some(true),
            last_chunk: Some(false),
            metadata: None,
        });
        // Receiver dropped (stream consumer gone) -> stop pulling.
        if tx.blocking_send(Ok(chunk_event)).is_err() {
            return;
        }
    }

    // Terminal response_result (accumulated text) - what collect_final_text keeps.
    let result_event = StreamResponse::ArtifactUpdate(TaskArtifactUpdateEvent {
        task_id: task_id.clone(),
        context_id: context_id.clone(),
        artifact: Artifact {
            artifact_id: "response_result".into(),
            name: None,
            description: None,
            parts: vec![Part::text(accumulated)],
            metadata: None,
            extensions: None,
        },
        append: Some(false),
        last_chunk: Some(true),
        metadata: None,
    });
    let _ = tx.blocking_send(Ok(result_event));

    // Terminal Task(Completed) - collect_final_text re-scans its artifacts.
    let task = Task {
        id: task_id,
        context_id,
        status: TaskStatus {
            state: TaskState::Completed,
            message: None,
            timestamp: None,
        },
        artifacts: None,
        history: None,
        metadata: None,
    };
    let _ = tx.blocking_send(Ok(StreamResponse::Task(task)));
}

/// Best-effort call into Java `handler.cancel(taskId)` via the static bridge
/// `JniA2aServer.dispatchCancel(handler, taskId)`.
fn call_java_cancel(handler_ref: &Arc<GlobalRef>, task_id: &str) -> Result<(), BaseError> {
    let vm_ptr = crate::JVM_RAW.load(std::sync::atomic::Ordering::SeqCst);
    if vm_ptr.is_null() {
        return Err(build_error(
            StatusCode::SysOperationError,
            "JVM not initialized (JavaExecutor.cancel)",
        ));
    }
    let vm = unsafe { jni::JavaVM::from_raw(vm_ptr) }
        .map_err(|e| build_error(StatusCode::SysOperationError, format!("reconstruct JavaVM: {e}")))?;
    let mut env = vm
        .attach_current_thread_permanently()
        .map_err(|e| build_error(StatusCode::SysOperationError, format!("attach JVM: {e}")))?;
    let class = env
        .find_class(CLASS_PATH)
        .map_err(|e| build_error(StatusCode::SysOperationError, format!("find_class: {e}")))?;
    let j_taskid = env
        .new_string(task_id)
        .map_err(|e| build_error(StatusCode::SysOperationError, format!("new_string: {e}")))?;
    let handler = handler_ref.as_obj();
    env.call_static_method(
        &class,
        "dispatchCancel",
        "(Ljava/lang/Object;Ljava/lang/String;)V",
        &[JValue::Object(handler), JValue::Object(&j_taskid.into())],
    )
    .map_err(|e| build_error(StatusCode::SysOperationError, format!("dispatchCancel: {e}")))?;
    Ok(())
}

/// JniA2aServer.nativeServe(cardJson, handler, host, port) -> long handle
///
/// `cardJson`: `{name, description, version?, endpoint, skills?}`.
/// `handler`: a Java `A2aAgentHandler` instance (GlobalRef'd).
/// `host`/`port`: bind address (e.g. "127.0.0.1", 9998).
/// Returns 0 on setup failure (logged), else a server handle for
/// `nativeShutdown`.
#[no_mangle]
pub extern "system" fn a2a_server_native_create(
    mut env: JNIEnv,
    _class: JClass,
    card_json: JString,
    handler: JObject,
    host: JString,
    port: jint,
) -> jlong {
    let card_str: String = match env.get_string(&card_json) {
        Ok(s) => s.into(),
        Err(e) => {
            log::error!("JniA2aServer.nativeServe: get_string card: {}", e);
            return 0;
        }
    };
    let card_val: serde_json::Value = match serde_json::from_str(&card_str) {
        Ok(v) => v,
        Err(e) => {
            log::error!("JniA2aServer.nativeServe: parse card json: {}", e);
            return 0;
        }
    };
    let card = match build_card_from_json(&card_val) {
        Ok(c) => c,
        Err(e) => {
            log::error!("JniA2aServer.nativeServe: build_card: {}", e.message());
            return 0;
        }
    };

    let handler_ref = match env.new_global_ref(&handler) {
        Ok(r) => r,
        Err(e) => {
            log::error!("JniA2aServer.nativeServe: new_global_ref handler: {}", e);
            return 0;
        }
    };
    let executor = JavaExecutor::new(handler_ref);

    let host: String = match env.get_string(&host) {
        Ok(s) => s.into(),
        Err(e) => {
            log::error!("JniA2aServer.nativeServe: get_string host: {}", e);
            return 0;
        }
    };
    let addr_str = format!("{host}:{port}");
    let addr: std::net::SocketAddr = match addr_str.parse() {
        Ok(a) => a,
        Err(e) => {
            log::error!("JniA2aServer.nativeServe: parse addr '{}': {}", addr_str, e);
            return 0;
        }
    };

    let (shutdown_tx, shutdown_rx) = oneshot::channel::<()>();
    let join = crate::TOKIO_RUNTIME.spawn(async move {
        serve_with_shutdown(card, executor, addr, async {
            let _ = shutdown_rx.await;
        })
        .await
    });

    let h = NEXT_ID.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
    if let Ok(mut registry) = A2A_SERVER_REGISTRY.lock() {
        registry.insert(h, ServerHandle {
            shutdown_tx: Some(shutdown_tx),
            join,
        });
    }
    log::info!("JniA2aServer.nativeServe: a2a server handle {} on {}", h, addr_str);
    h as jlong
}

/// JniA2aServer.nativeShutdown(handle) -> void
///
/// Signals graceful shutdown (axum stops accepting, drains), then joins the
/// serve task. Idempotent (no-op if the handle is unknown/already shut down).
#[no_mangle]
pub extern "system" fn a2a_server_native_shutdown(
    _env: JNIEnv,
    _class: JClass,
    handle: jlong,
) {
    let handle_opt = {
        let mut registry = match A2A_SERVER_REGISTRY.lock() {
            Ok(g) => g,
            Err(_) => return,
        };
        registry.remove(&(handle as u64))
    };
    if let Some(mut h) = handle_opt {
        if let Some(tx) = h.shutdown_tx.take() {
            let _ = tx.send(());
        }
        let _ = crate::TOKIO_RUNTIME.block_on(h.join);
        log::info!("JniA2aServer.nativeShutdown: server handle {} stopped", handle);
    }
}

/// Register JniA2aServer native methods - called from JNI_OnLoad.
pub fn register_a2a_server_methods(env: &mut JNIEnv) {
    let methods = [
        jni::NativeMethod {
            name: jni::strings::JNIString::from("nativeServe"),
            sig: jni::strings::JNIString::from(
                "(Ljava/lang/String;Ljava/lang/Object;Ljava/lang/String;I)J",
            ),
            fn_ptr: a2a_server_native_create as *mut std::ffi::c_void,
        },
        jni::NativeMethod {
            name: jni::strings::JNIString::from("nativeShutdown"),
            sig: jni::strings::JNIString::from("(J)V"),
            fn_ptr: a2a_server_native_shutdown as *mut std::ffi::c_void,
        },
    ];

    env.register_native_methods(CLASS_PATH, &methods).unwrap_or_else(|e| {
        log::error!("Failed to register JniA2aServer native methods: {}", e)
    });
}
