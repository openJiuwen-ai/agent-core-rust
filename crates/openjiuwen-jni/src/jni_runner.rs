//! JNI bridge for the Rust `Runner` lifecycle + agent execution (steps 3d-3 / 3d-4).
//!
//! Exposes `com/openjiuwen/jni/JniRunner` native methods:
//! - `nativeStart`/`nativeStop`/`nativeIsStarted`/`nativeRelease` (3d-3): route
//!   the Java `Runner.start/stop/release` facade to the Rust `Runner`.
//! - `nativeRunAgent`/`nativeRunAgentStreaming` (3d-4): route the Java
//!   `Runner.runAgent`/`runAgentStreaming` facade to the Rust agent-execution
//!   sink. An agent id is resolved against the controller-agent registry first
//!   (JniControllerAgent-registered agents), then the react-agent registry
//!   (JniReActAgent-registered agents). For controller agents the
//!   `ControllerOutput` is reduced to a `{output, result_type}` answer map
//!   (mirroring `ControllerOutputUtil.toAnswerMap`) so the Java callers'
//!   `extractText` helpers work unchanged. The Java `Runner` stays a thin glue
//!   layer (core rule: core behavior sinks to Rust).

use jni::JNIEnv;
use jni::objects::{JClass, JString};
use jni::sys::jstring;

use openjiuwen_core::runner::runner::Runner;
use openjiuwen_core::runner::config::RunnerConfig as RustRunnerConfig;
use openjiuwen_core::session::session::create_agent_session;
use openjiuwen_core::single_agent::base::BaseAgent;
use openjiuwen_core::controller::schema::event::InputEvent;
use openjiuwen_core::controller::schema::controller_output::{
    ControllerOutput, ControllerOutputChunk, ControllerOutputPayload,
};
use openjiuwen_core::controller::schema::dataframe::DataFrame;

use crate::helpers::*;
use crate::registry::{get_controller_agent, get_react_agent};

const CLASS_PATH: &str = "com/openjiuwen/jni/JniRunner";

/// Register JniRunner native methods - called from JNI_OnLoad.
pub fn register_runner_methods(env: &mut JNIEnv) {
    let methods = [
        jni::NativeMethod {
            name: jni::strings::JNIString::from("nativeStart"),
            sig: jni::strings::JNIString::from("()V"),
            fn_ptr: runner_native_start as *mut std::ffi::c_void,
        },
        jni::NativeMethod {
            name: jni::strings::JNIString::from("nativeStop"),
            sig: jni::strings::JNIString::from("()V"),
            fn_ptr: runner_native_stop as *mut std::ffi::c_void,
        },
        jni::NativeMethod {
            name: jni::strings::JNIString::from("nativeIsStarted"),
            sig: jni::strings::JNIString::from("()Z"),
            fn_ptr: runner_native_is_started as *mut std::ffi::c_void,
        },
        jni::NativeMethod {
            name: jni::strings::JNIString::from("nativeRelease"),
            sig: jni::strings::JNIString::from("(Ljava/lang/String;)V"),
            fn_ptr: runner_native_release as *mut std::ffi::c_void,
        },
        jni::NativeMethod {
            name: jni::strings::JNIString::from("nativeSetConfig"),
            sig: jni::strings::JNIString::from("(Ljava/lang/String;)V"),
            fn_ptr: runner_native_set_config as *mut std::ffi::c_void,
        },
        jni::NativeMethod {
            name: jni::strings::JNIString::from("nativeRunAgent"),
            sig: jni::strings::JNIString::from(
                "(Ljava/lang/String;Ljava/lang/String;Ljava/lang/String;)Ljava/lang/String;",
            ),
            fn_ptr: runner_native_run_agent as *mut std::ffi::c_void,
        },
        jni::NativeMethod {
            name: jni::strings::JNIString::from("nativeRunAgentStreaming"),
            sig: jni::strings::JNIString::from(
                "(Ljava/lang/String;Ljava/lang/String;Ljava/lang/String;)Ljava/lang/String;",
            ),
            fn_ptr: runner_native_run_agent_streaming as *mut std::ffi::c_void,
        },
        jni::NativeMethod {
            name: jni::strings::JNIString::from("nativeGenerateWorkflowKey"),
            sig: jni::strings::JNIString::from(
                "(Ljava/lang/String;Ljava/lang/String;)Ljava/lang/String;",
            ),
            fn_ptr: runner_native_generate_workflow_key as *mut std::ffi::c_void,
        },
    ];

    env.register_native_methods(CLASS_PATH, &methods)
        .unwrap_or_else(|e| log::error!("Failed to register JniRunner native methods: {}", e));
}

#[no_mangle]
pub extern "system" fn runner_native_start(_env: JNIEnv, _class: JClass) {
    Runner::start();
}

#[no_mangle]
pub extern "system" fn runner_native_stop(_env: JNIEnv, _class: JClass) {
    Runner::stop();
}

#[no_mangle]
pub extern "system" fn runner_native_is_started(_env: JNIEnv, _class: JClass) -> jni::sys::jboolean {
    if Runner::is_started() {
        jni::sys::JNI_TRUE
    } else {
        jni::sys::JNI_FALSE
    }
}

#[no_mangle]
pub extern "system" fn runner_native_release(mut env: JNIEnv, _class: JClass, session_id: JString) {
    let sid = extract_jstring(&mut env, session_id);
    if sid.is_empty() {
        return;
    }
    // release is async; block on the global tokio runtime. Idempotent - an
    // unknown session is a no-op on the Rust side.
    crate::TOKIO_RUNTIME.block_on(async {
        Runner::release(&sid).await;
    });
}

/// Set the global runner config (mirrors `Runner.setConfig`). The Java side
/// serializes `RunnerConfig` with a SNAKE_CASE naming strategy so the field
/// names line up with Rust's serde defaults; unknown / mismatched fields fall
/// back to Rust defaults (the checkpointer / kv / vector SPI maps are consumed
/// by the 3d-5 sinks).
#[no_mangle]
pub extern "system" fn runner_native_set_config(mut env: JNIEnv, _class: JClass, config_json: JString) {
    let config_str = extract_jstring(&mut env, config_json);
    if config_str.is_empty() {
        return;
    }
    match serde_json::from_str::<RustRunnerConfig>(&config_str) {
        Ok(config) => Runner::set_config(config),
        Err(e) => log::warn!(
            "nativeSetConfig: failed to parse config JSON, Rust side keeps defaults: {}",
            e
        ),
    }
}

/// Reduce a `ControllerOutput` JSON value to a `{output, result_type}` answer
/// map. Mirrors `ControllerOutputUtil.toAnswerMap`: walk the `task_completion`
/// chunk payloads, prefer a Json DataFrame whose `data` object carries an
/// `output` key, else the first non-blank Text DataFrame. Falls back to
/// `{output: "", result_type: "answer"}`.
fn extract_controller_answer(output_json: &serde_json::Value) -> serde_json::Value {
    let output: ControllerOutput = match serde_json::from_value(output_json.clone()) {
        Ok(o) => o,
        Err(_) => return serde_json::json!({"output": "", "result_type": "answer"}),
    };
    // Mirrors java `getDataAsChunks()`: only the chunk-list variant carries
    // answer payloads; a map-variant output falls through to the default.
    if let Some(chunks) = output.data_as_chunks() {
        for chunk in chunks {
            if let Some(v) = extract_answer_from_payload(&chunk.payload) {
                return v;
            }
        }
    }
    serde_json::json!({"output": "", "result_type": "answer"})
}

/// Per-chunk variant of `extract_controller_answer`; returns `Null` when the
/// chunk carries no answer so the streaming path can filter it out.
fn extract_controller_chunk_answer(chunk: &ControllerOutputChunk) -> serde_json::Value {
    extract_answer_from_payload(&chunk.payload).unwrap_or(serde_json::Value::Null)
}

/// Extract a `{output, result_type}` answer from a controller payload. Only
/// `task_completion` payloads carry the final answer; other payload types
/// (processing / task_interaction / task_failed / all_tasks_processed) are
/// skipped so they don't shadow the real answer.
fn extract_answer_from_payload(payload: &ControllerOutputPayload) -> Option<serde_json::Value> {
    if payload.type_ != "task_completion" {
        return None;
    }
    for df in &payload.data {
        match df {
            DataFrame::Json { data } => {
                if let Some(obj) = data.as_object() {
                    if let Some(out) = obj.get("output") {
                        return Some(serde_json::json!({
                            "output": out,
                            "result_type": obj
                                .get("result_type")
                                .cloned()
                                .unwrap_or(serde_json::json!("answer")),
                        }));
                    }
                }
            }
            DataFrame::Text { text } => {
                if !text.trim().is_empty() {
                    return Some(serde_json::json!({"output": text, "result_type": "answer"}));
                }
            }
            _ => {}
        }
    }
    None
}

#[no_mangle]
pub extern "system" fn runner_native_run_agent(
    mut env: JNIEnv,
    _class: JClass,
    agent_id: JString,
    inputs_json: JString,
    session_id: JString,
) -> jstring {
    let agent_id = extract_jstring(&mut env, agent_id);
    let inputs_str = extract_jstring(&mut env, inputs_json);
    let session_id = extract_optional_jstring(&mut env, session_id);

    let inputs_value: serde_json::Value = serde_json::from_str(&inputs_str)
        .unwrap_or(serde_json::Value::Object(serde_json::Map::new()));

    // Controller-agent registry (JniControllerAgent-registered agents). The
    // ControllerOutput is reduced to a {output, result_type} answer map.
    if let Some(arc) = get_controller_agent(&agent_id) {
        let result = crate::TOKIO_RUNTIME.block_on(async {
            let mut agent = arc.lock().await;
            let session = create_agent_session(session_id.as_deref(), Some(&agent_id));
            let output_json = agent.invoke(inputs_value, Some(session)).await?;
            Ok(extract_controller_answer(&output_json))
        });
        return jni_result_or_error(&mut env, result);
    }

    // React-agent registry (JniReActAgent-registered agents). react_loop_invoke
    // already returns a {output, result_type} value.
    if let Some(arc) = get_react_agent(&agent_id) {
        let query = inputs_value
            .get("query")
            .and_then(|q| q.as_str())
            .unwrap_or("")
            .to_string();
        let result = crate::TOKIO_RUNTIME.block_on(async {
            let mut agent = arc.lock().await;
            let mut session = create_agent_session(session_id.as_deref(), Some(&agent_id));
            agent.react_loop_invoke(&mut session, &query).await
        });
        return jni_result_or_error(&mut env, result);
    }

    jni_error_json(
        &mut env,
        &format!("Agent {} not found in any registry", agent_id),
        120100,
    )
}

#[no_mangle]
pub extern "system" fn runner_native_run_agent_streaming(
    mut env: JNIEnv,
    _class: JClass,
    agent_id: JString,
    inputs_json: JString,
    session_id: JString,
) -> jstring {
    let agent_id = extract_jstring(&mut env, agent_id);
    let inputs_str = extract_jstring(&mut env, inputs_json);
    let session_id = extract_optional_jstring(&mut env, session_id);

    let inputs_value: serde_json::Value = serde_json::from_str(&inputs_str)
        .unwrap_or(serde_json::Value::Object(serde_json::Map::new()));

    // Controller-agent registry: collect stream chunks, reduce each to a
    // {output, result_type} answer map, drop empty ones.
    if let Some(arc) = get_controller_agent(&agent_id) {
        let input_event = if let Some(query) = inputs_value.get("query").and_then(|q| q.as_str()) {
            InputEvent::from_text(query)
        } else {
            InputEvent::from_json(inputs_value)
        };
        let result = crate::TOKIO_RUNTIME.block_on(async {
            let agent = arc.lock().await;
            let session = create_agent_session(session_id.as_deref(), Some(&agent_id));
            let (chunks, _session) = agent.controller().stream(input_event, session).await?;
            let arr: Vec<serde_json::Value> = chunks
                .iter()
                .map(extract_controller_chunk_answer)
                .filter(|v| !v.is_null())
                .collect();
            Ok(serde_json::Value::Array(arr))
        });
        return jni_result_or_error(&mut env, result);
    }

    // React-agent registry: collect the OutputSchema stream into {type, payload}
    // chunk maps (mirrors JniReActAgent.native_stream).
    if let Some(arc) = get_react_agent(&agent_id) {
        let query = inputs_value
            .get("query")
            .and_then(|q| q.as_str())
            .unwrap_or("")
            .to_string();
        let result = crate::TOKIO_RUNTIME.block_on(async {
            let mut session = create_agent_session(session_id.as_deref(), Some(&agent_id));
            let rx = session.take_stream_rx().unwrap_or_else(|| {
                let (_, rx) = tokio::sync::mpsc::channel(1);
                rx
            });
            let q = query.clone();
            let arc_clone = arc.clone();
            let agent_task = tokio::spawn(async move {
                let mut agent = arc_clone.lock().await;
                let _ = agent.react_loop_stream(&mut session, &q).await;
            });
            use futures::StreamExt;
            let chunks: Vec<serde_json::Value> = tokio_stream::wrappers::ReceiverStream::new(rx)
                .map(|schema| serde_json::json!({"type": schema.type_, "payload": schema.payload}))
                .collect()
                .await;
            let _ = agent_task.await;
            Ok(serde_json::Value::Array(chunks))
        });
        return jni_result_or_error(&mut env, result);
    }

    jni_error_json(
        &mut env,
        &format!("Agent {} not found in any registry", agent_id),
        120100,
    )
}

/// Build the workflow cache key (mirrors `Runner.generateWorkflowKey` ->
/// Rust `Runner::generate_workflow_key`). A null/empty `workflow_version`
/// collapses to `None`, yielding `"{workflowId}_"` (matching Java's
/// `workflowId + "_" + (workflowVersion != null ? workflowVersion : "")`).
#[no_mangle]
pub extern "system" fn runner_native_generate_workflow_key(
    mut env: JNIEnv,
    _class: JClass,
    workflow_id: JString,
    workflow_version: JString,
) -> jstring {
    let id = extract_jstring(&mut env, workflow_id);
    let version = extract_optional_jstring(&mut env, workflow_version)
        .filter(|v| !v.is_empty());
    let key = Runner::generate_workflow_key(&id, version.as_deref());
    new_jstring(&mut env, &key)
}
