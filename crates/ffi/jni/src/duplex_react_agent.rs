//! JNI bindings for the duplex `DuplexReActAgent` (thin-shell delegation).
//!
//! Mirrors `controller_agent.rs` (the `ControllerAgent` precedent): a registry
//! keyed by agent-id, JSON `JString` marshalling, and
//! `crate::TOKIO_RUNTIME.block_on` for the async agent ops. Java class
//! `com.openjiuwen.jni.JniDuplexReActAgent` declares the native methods
//! registered here from `JNI_OnLoad`.
//!
//! # `&self` hot path vs `&mut` configure
//! The duplex `DuplexReActAgent::new` returns `Arc<Self>` whose strong
//! count stays 1 (the executor/handler hold `Weak` back-refs, downgraded in
//! `init`). The trait `invoke`/`configure` are `&mut self`, but `invoke`'s body
//! only calls `invoke_controller(&self, ...)` (no mutation) - so the JNI hot
//! path calls `invoke_controller`/`stream_via_controller`/`get_config` via `&self`
//! on a **cloned** `Arc` (shared refs only). Background tasks that upgrade the
//! `Weak` back-ref also get `&` - all shared, no aliasing, sound even for
//! delegation agents. Only `configure` genuinely mutates; it takes the `Arc`
//! out of the registry (strong count -> 1), `Arc::get_mut`s it, runs the async
//! `configure`, then re-inserts - safe because `configure` is setup-time (no
//! background task upgrades the weak concurrently).
//!
//! `native_create` builds `ReactRuntimeConfig` via its builder: serde-able
//! fields (`react_config`/`system_prompt`/processors/history/...) come from the
//! config JSON; the strategy-object fields
//! (`InFlightPlaceholderFormatter`/`BackgroundCompletionQueryFormatter`/
//! `SessionHistoryLoader`) are `Arc<dyn Trait>` (not serde-able) and take rust
//! defaults. Faithful for agents that don't customise those formatters
//! (NaviAgent); agents that do (SystemAgent) defer the java->rust formatter
//! bridge to a later phase.

use jni::objects::{JClass, JObject, JString};
use jni::sys::{jint, jstring};
use jni::JNIEnv;

use std::sync::Arc;

use openjiuwen_core::common::exception::BaseError;
use openjiuwen_core::context::ContextEngineConfig;
use openjiuwen_core::controller::ControllerOutputChunk;
use openjiuwen_core::controller::ControllerOutputConverter;
use openjiuwen_core::duplexagent::async_tasks::McpAsyncTaskProgressPayload;
use openjiuwen_core::duplexagent::base::{DuplexControllerApi, DuplexHostAgent};
use openjiuwen_core::duplexagent::StreamFrame;
use openjiuwen_core::duplexagent::DuplexReActAgent;
use openjiuwen_core::duplexagent::react::BackgroundCompletionPolicy;
use openjiuwen_core::duplexagent::react::ReactRuntimeConfig;
use openjiuwen_core::duplexagent::react::ReActTaskExecutor;
use openjiuwen_core::duplexagent::scheduler::PendingFirstDuplexTaskExecutor;
use openjiuwen_core::duplexagent::schema::BackgroundDelegationCompletionPayload;
use openjiuwen_core::duplexagent::schema::RemoteDelegationProgressPayload;
use openjiuwen_core::models::ToolCall;
use openjiuwen_core::tools::ToolCard;
use openjiuwen_core::session::{AgentCard as SessionAgentCard, AgentSessionApi, TaskScopedAgentSessionApi};
use openjiuwen_core::session::create_agent_session;
use openjiuwen_core::agents::AbilityManager;
use openjiuwen_core::agents::AgentCard;
use openjiuwen_core::agents::BaseAgent;
use openjiuwen_core::agents::rail::AgentCallbackEvent;
use openjiuwen_core::agents::rail::{AgentCallbackContext, SessionRef};
use openjiuwen_core::agents::ReActAgentConfig;

use crate::helpers::*;
use crate::jni_callback_duplex_task_executor::JniDuplexTaskExecutorBridge;
use crate::jni_callback_matcher::{read_matcher_identity, JniCallbackMatcher};
use crate::jni_callback_rail::{JniCallbackRail, DUPLEX_DISPATCH_CLASS};
use crate::jni_stream_callback::JniStreamCallback;
use openjiuwen_core::duplexagent::agent_registry::{
    get_duplex_react_agent, register_duplex_react_agent, remove_duplex_react_agent,
};

const CLASS_PATH: &str = "com/openjiuwen/jni/JniDuplexReActAgent";

pub fn register_duplex_react_agent_methods(env: &mut JNIEnv) {
    crate::jni_stream_callback::install_agent_stream_live_drain();
    let methods = [
        jni::NativeMethod {
            name: jni::strings::JNIString::from("nativeCreate"),
            sig: jni::strings::JNIString::from(
                "(Ljava/lang/String;Ljava/lang/String;Ljava/lang/String;Ljava/lang/String;)Ljava/lang/String;",
            ),
            fn_ptr: duplex_native_create as *mut std::ffi::c_void,
        },
        jni::NativeMethod {
            name: jni::strings::JNIString::from("invoke"),
            sig: jni::strings::JNIString::from(
                "(Ljava/lang/String;Ljava/lang/String;)Ljava/lang/String;",
            ),
            fn_ptr: duplex_native_invoke as *mut std::ffi::c_void,
        },
        jni::NativeMethod {
            name: jni::strings::JNIString::from("stream"),
            sig: jni::strings::JNIString::from(
                "(Ljava/lang/String;Ljava/lang/String;)Ljava/lang/String;",
            ),
            fn_ptr: duplex_native_stream as *mut std::ffi::c_void,
        },
        jni::NativeMethod {
            name: jni::strings::JNIString::from("streamCb"),
            // (inputsJson, conversationId, JniStreamCallback) -> result/error json
            sig: jni::strings::JNIString::from(
                "(Ljava/lang/String;Ljava/lang/String;Lcom/openjiuwen/jni/JniStreamCallback;)Ljava/lang/String;",
            ),
            fn_ptr: duplex_native_stream_cb as *mut std::ffi::c_void,
        },
        jni::NativeMethod {
            name: jni::strings::JNIString::from("configure"),
            sig: jni::strings::JNIString::from("(Ljava/lang/String;)Ljava/lang/String;"),
            fn_ptr: duplex_native_configure as *mut std::ffi::c_void,
        },
        jni::NativeMethod {
            name: jni::strings::JNIString::from("getConfig"),
            sig: jni::strings::JNIString::from("()Ljava/lang/String;"),
            fn_ptr: duplex_native_get_config as *mut std::ffi::c_void,
        },
        jni::NativeMethod {
            name: jni::strings::JNIString::from("addTool"),
            // (toolCardJson) -> ok/error json string
            sig: jni::strings::JNIString::from("(Ljava/lang/String;)Ljava/lang/String;"),
            fn_ptr: duplex_native_add_tool as *mut std::ffi::c_void,
        },
        jni::NativeMethod {
            name: jni::strings::JNIString::from("removeTool"),
            sig: jni::strings::JNIString::from("(Ljava/lang/String;)V"),
            fn_ptr: duplex_native_remove_tool as *mut std::ffi::c_void,
        },
        jni::NativeMethod {
            name: jni::strings::JNIString::from("executeTools"),
            // (requestJson) -> JSON array of ToolExecutionEntry or error envelope
            sig: jni::strings::JNIString::from("(Ljava/lang/String;)Ljava/lang/String;"),
            fn_ptr: duplex_native_execute_tools as *mut std::ffi::c_void,
        },
        jni::NativeMethod {
            name: jni::strings::JNIString::from("publishBackgroundComplete"),
            sig: jni::strings::JNIString::from(
                "(Ljava/lang/String;Ljava/lang/String;)Ljava/lang/String;",
            ),
            fn_ptr: duplex_native_publish_background_complete as *mut std::ffi::c_void,
        },
        jni::NativeMethod {
            name: jni::strings::JNIString::from("publishRemoteProgress"),
            sig: jni::strings::JNIString::from(
                "(Ljava/lang/String;Ljava/lang/String;)Ljava/lang/String;",
            ),
            fn_ptr: duplex_native_publish_remote_progress as *mut std::ffi::c_void,
        },
        jni::NativeMethod {
            name: jni::strings::JNIString::from("publishMcpProgress"),
            sig: jni::strings::JNIString::from(
                "(Ljava/lang/String;Ljava/lang/String;)Ljava/lang/String;",
            ),
            fn_ptr: duplex_native_publish_mcp_progress as *mut std::ffi::c_void,
        },
        jni::NativeMethod {
            name: jni::strings::JNIString::from("registerCallback"),
            // (int eventOrdinal, Object callback, Object agent, int priority)
            sig: jni::strings::JNIString::from(
                "(ILjava/lang/Object;Ljava/lang/Object;I)V",
            ),
            fn_ptr: duplex_native_register_callback as *mut std::ffi::c_void,
        },
        jni::NativeMethod {
            name: jni::strings::JNIString::from("addMatcher"),
            sig: jni::strings::JNIString::from("(Lcom/openjiuwen/jni/JniTaskMatcher;)V"),
            fn_ptr: duplex_native_add_matcher as *mut std::ffi::c_void,
        },
        jni::NativeMethod {
            name: jni::strings::JNIString::from("addTaskExecutor"),
            sig: jni::strings::JNIString::from(
                "(Ljava/lang/String;Lcom/openjiuwen/jni/JniDuplexTaskExecutor;)V",
            ),
            fn_ptr: duplex_native_add_task_executor as *mut std::ffi::c_void,
        },
        jni::NativeMethod {
            name: jni::strings::JNIString::from("bindJavaHost"),
            sig: jni::strings::JNIString::from("(Ljava/lang/Object;)V"),
            fn_ptr: crate::jni_bg_completion_formatter::duplex_native_bind_java_host
                as *mut std::ffi::c_void,
        },
        jni::NativeMethod {
            name: jni::strings::JNIString::from("forwardRemoteProgress"),
            // (agentId, toolName, eventJson) — mid-flight A2A progress event
            // from the Java thin-shell streaming callback into rust core.
            sig: jni::strings::JNIString::from("(Ljava/lang/String;Ljava/lang/String;Ljava/lang/String;)V"),
            fn_ptr: duplex_native_forward_remote_progress as *mut std::ffi::c_void,
        },
        jni::NativeMethod {
            name: jni::strings::JNIString::from("destroy"),
            sig: jni::strings::JNIString::from("()V"),
            fn_ptr: duplex_native_destroy as *mut std::ffi::c_void,
        },
    ];

    env.register_native_methods(CLASS_PATH, &methods)
        .unwrap_or_else(|e| {
            log::error!(
                "Failed to register duplex DuplexReActAgent native methods: {}",
                e
            )
        });
}

pub(crate) fn duplex_get_agent_id_from_obj(env: &mut JNIEnv, obj: &JObject) -> String {
    get_field_string(env, obj, "agentId")
}

/// Build a duplex `DuplexReActAgent` from `(id, name, description, configJson)`.
/// The config JSON carries the serde-able `ReactRuntimeConfig` fields (see module
/// docs); the rust agent is constructed with rust-default strategy objects.
#[no_mangle]
pub extern "system" fn duplex_native_create(
    mut env: JNIEnv,
    _class: JClass,
    id: JString,
    name: JString,
    description: JString,
    config_json: JString,
) -> jstring {
    let id_str = extract_jstring(&mut env, id);
    let name_str = extract_jstring(&mut env, name);
    let desc_str = extract_jstring(&mut env, description);
    let config_str = extract_jstring(&mut env, config_json);

    let card = AgentCard::new(&id_str, &name_str, &desc_str);

    let config_value: serde_json::Value = if config_str.is_empty() {
        serde_json::Value::Null
    } else {
        serde_json::from_str(&config_str).unwrap_or(serde_json::Value::Null)
    };

    // `react_config` (a `ReActAgentConfig`, serde) carries the model-client
    // config the ReactLoop uses to build its `Model`. Mirrors the
    // `controller_agent.rs` extraction.
    let react_config: ReActAgentConfig = match config_value.get("react_config") {
        Some(v) => match serde_json::from_value::<ReActAgentConfig>(v.clone()) {
            Ok(rc) => rc,
            Err(e) => {
                log::warn!(
                    "duplex_native_create: react_config deserialization FAILED: {}. raw={}",
                    e,
                    v
                );
                ReActAgentConfig::default()
            }
        },
        None => {
            log::warn!("duplex_native_create: no react_config in blob, using default");
            ReActAgentConfig::default()
        }
    };

    let system_prompt = config_value
        .get("system_prompt")
        .and_then(|v| v.as_str())
        .unwrap_or("")
        .to_string();
    let context_processors = config_value
        .get("context_processors")
        .and_then(|v| serde_json::from_value(v.clone()).ok())
        .unwrap_or_default();
    let history_messages = config_value
        .get("history_messages")
        .and_then(|v| serde_json::from_value(v.clone()).ok())
        .unwrap_or_default();
    let llm_streaming = config_value
        .get("llm_streaming")
        .and_then(|v| v.as_bool())
        .or_else(|| {
            config_value
                .pointer("/react/streaming")
                .and_then(|v| v.as_bool())
        })
        .or_else(|| {
            config_value
                .get("react_config")
                .and_then(|r| r.get("streaming"))
                .and_then(|v| v.as_bool())
        })
        .unwrap_or(false);
    log::info!(
        "duplex_native_create: agent_id={} llm_streaming={}",
        id_str,
        llm_streaming
    );
    let bg_prompt = config_value
        .get("background_completion_system_prompt")
        .and_then(|v| v.as_str())
        .map(|s| s.to_string());
    let remote_prompt = config_value
        .get("remote_delegation_progress_system_prompt")
        .and_then(|v| v.as_str())
        .map(|s| s.to_string());
    let agent_id_opt = config_value
        .get("agent_id")
        .and_then(|v| v.as_str())
        .map(|s| s.to_string());

    // Build `ReactRuntimeConfig` via the builder: serde-able fields from the
    // config JSON, rust-default strategy objects (formatters/loader). The
    // builder's `agent_id` setter takes `impl Into<String>` (not Option), so
    // only set it when present.
    let bg_policy = config_value
        .get("background_completion_policy")
        .and_then(BackgroundCompletionPolicy::from_map);
    if let Some(ref policy) = bg_policy {
        log::info!(
            "duplex_native_create: background_completion_policy mode={:?} allows_tools={} max_iter={}",
            policy.tool_exposure_mode(),
            policy.allows_tool_execution(),
            policy.max_iterations()
        );
    } else if config_value.get("background_completion_policy").is_some() {
        log::warn!(
            "duplex_native_create: background_completion_policy present but failed to parse; using DEFAULT (NONE)"
        );
    }

    // Java BackgroundCompletionQueryFormatter (SystemAgent 【后台委派完成】)
    // is bound after create via bindJavaHost; format() looks up the GlobalRef.
    let formatter_agent_id = agent_id_opt
        .clone()
        .filter(|s| !s.trim().is_empty())
        .unwrap_or_else(|| id_str.clone());
    let mut builder = ReactRuntimeConfig::builder()
        .react_config(react_config)
        .system_prompt(system_prompt)
        .context_processors(context_processors)
        .history_messages(history_messages)
        .llm_streaming(llm_streaming)
        .background_completion_system_prompt(bg_prompt)
        .remote_delegation_progress_system_prompt(remote_prompt)
        .background_completion_query_formatter(
            crate::jni_bg_completion_formatter::JniHostBackgroundCompletionQueryFormatter::arc(
                formatter_agent_id.clone(),
            ),
        )
        // Java ReactRuntimeConfig strategy objects (in-flight synthetic TA
        // formatter + session history loader) live on the Java host only; the
        // wrappers resolve them via bindJavaHost at call time and fall back to
        // rust DEFAULT when absent.
        .in_flight_placeholder_formatter(
            crate::jni_runtime_config_bridges::JniInFlightPlaceholderFormatter::arc(
                formatter_agent_id.clone(),
            ),
        )
        .session_history_loader(Arc::new(
            crate::jni_runtime_config_bridges::JniSessionHistoryLoader::new(
                formatter_agent_id.clone(),
            ),
        ));
    if let Some(policy) = bg_policy {
        builder = builder.background_completion_policy(policy);
    }
    if let Some(aid) = agent_id_opt {
        builder = builder.agent_id(aid);
    }
    let runtime_config = builder.build();

    let context_engine_config: Option<ContextEngineConfig> = config_value
        .get("context_engine_config")
        .and_then(|v| serde_json::from_value(v.clone()).ok());

    let agent: Result<Arc<DuplexReActAgent>, BaseError> = crate::TOKIO_RUNTIME.block_on(async {
        DuplexReActAgent::new(card, runtime_config, context_engine_config).await
    });

    match agent {
        Ok(a) => {
            let agent_id = a.card().id().to_string();
            register_duplex_react_agent(&agent_id, a);
            new_jstring(&mut env, &agent_id)
        }
        Err(e) => jni_error_json(&mut env, &e.to_string(), 120200),
    }
}

/// `&self` hot path: clone the `Arc` (shared ref), call `invoke_controller`,
/// convert via `ControllerOutputConverter::to_invoke_result` (mirrors the trait
/// `invoke` body).
#[no_mangle]
pub extern "system" fn duplex_native_invoke(
    mut env: JNIEnv,
    obj: JObject,
    inputs_json: JString,
    conversation_id: JString,
) -> jstring {
    let agent_id = duplex_get_agent_id_from_obj(&mut env, &obj);
    let inputs_str = extract_jstring(&mut env, inputs_json);
    let conv_id_str = extract_optional_jstring(&mut env, conversation_id);

    let agent_arc = match get_duplex_react_agent(&agent_id) {
        Some(a) => a,
        None => return jni_error_json(&mut env, &format!("Agent {} not found", agent_id), 120100),
    };

    let inputs_value: serde_json::Value = serde_json::from_str(&inputs_str)
        .unwrap_or(serde_json::Value::Object(serde_json::Map::new()));

    let result = crate::TOKIO_RUNTIME.block_on(async {
        let session = create_agent_session(conv_id_str.as_deref(), Some(&agent_id));
        let output = agent_arc.invoke_controller(inputs_value, &session).await?;
        Ok(ControllerOutputConverter::to_invoke_result(Some(&output)))
    });

    jni_result_or_error(&mut env, result)
}

/// Collect-all stream (mirrors `controller_agent.rs::ctrl_native_stream`): drains
/// the `ParallelControllerStream` into a `Vec<ControllerOutputChunk>` and returns
/// a JSON array. `&self` hot path via `stream_via_controller`. Incremental SSE
/// (background-thread + `JniStreamCallback`) is a later refinement; this
/// validates the stream path end-to-end.
#[no_mangle]
pub extern "system" fn duplex_native_stream(
    mut env: JNIEnv,
    obj: JObject,
    inputs_json: JString,
    conversation_id: JString,
) -> jstring {
    let agent_id = duplex_get_agent_id_from_obj(&mut env, &obj);
    let inputs_str = extract_jstring(&mut env, inputs_json);
    let conv_id_str = extract_optional_jstring(&mut env, conversation_id);

    let agent_arc = match get_duplex_react_agent(&agent_id) {
        Some(a) => a,
        None => return jni_error_json(&mut env, &format!("Agent {} not found", agent_id), 120100),
    };

    let inputs_value: serde_json::Value = serde_json::from_str(&inputs_str)
        .unwrap_or(serde_json::Value::Object(serde_json::Map::new()));

    let result: Result<serde_json::Value, BaseError> = crate::TOKIO_RUNTIME.block_on(async {
        let session = create_agent_session(conv_id_str.as_deref(), Some(&agent_id));
        // prepare_streaming_session runs inside stream_via_controller on the
        // AgentSessionApi (Session ≠ AgentSessionApi).
        // `stream_via_controller` is the `&self` JNI entry (the inherent
        // `stream` needs `&Arc<Self>`, same shape but the helper is clearer).
        // `stream_modes` is unused by `DuplexController::stream` (the param is
        // `_stream_modes`), so `None` is faithful.
        let mut stream = agent_arc
            .stream_via_controller(inputs_value, &session, None)
            .await?;
        let mut chunks: Vec<ControllerOutputChunk> = Vec::new();
        while let Some(chunk) = stream.next().await? {
            chunks.push(chunk);
        }
        let chunks_json: Vec<serde_json::Value> = chunks
            .iter()
            .map(|c| serde_json::to_value(c).unwrap_or(serde_json::Value::Null))
            .collect();
        Ok(serde_json::Value::Array(chunks_json))
    });

    jni_result_or_error(&mut env, result)
}

/// True streaming variant of `duplex_native_stream`: invokes
/// `JniStreamCallback.onChunk(type, payloadJson)` for each
/// `ControllerOutputChunk` as `stream_via_controller` yields it, instead of
/// collecting all chunks into a JSON array and returning them at once.
///
/// Drain runs on a **spawned** tokio task; the JNI caller only `recv`s the
/// completion. Avoid `block_on` on the calling thread: when the Java side is a
/// Loom VT (or shares carriers with SSE writers), driving the whole duplex
/// stream via `block_on` can pin/starve Tomcat's async SSE flush after
/// `SseEmitter.send(status)` (~0.5–1s TTFB). `send_controller_chunk` still uses
/// `block_in_place` for JNI attach (same as `send_chunk`).
///
/// The `payloadJson` is the whole `ControllerOutputChunk` serialized (same
/// shape the java `parseStreamChunks`/`hydrateControllerChunk` path expects:
/// `{index, type, payload, last_chunk}`), so the java callback can hydrate
/// it identically to the collect-all path.
#[no_mangle]
pub extern "system" fn duplex_native_stream_cb(
    mut env: JNIEnv,
    obj: JObject,
    inputs_json: JString,
    conversation_id: JString,
    callback: JObject,
) -> jstring {
    let agent_id = duplex_get_agent_id_from_obj(&mut env, &obj);
    let inputs_str = extract_jstring(&mut env, inputs_json);
    let conv_id_str = extract_optional_jstring(&mut env, conversation_id);

    let agent_arc = match get_duplex_react_agent(&agent_id) {
        Some(a) => a,
        None => return jni_error_json(&mut env, &format!("Agent {} not found", agent_id), 120100),
    };

    let global_ref = env.new_global_ref(&callback);
    let cb_ref = match global_ref {
        Ok(g) => g,
        Err(e) => {
            log::error!("Failed to create GlobalRef for stream callback: {}", e);
            return jni_error_json(
                &mut env,
                &format!("Failed to create GlobalRef: {}", e),
                182100,
            );
        }
    };
    let stream_cb = JniStreamCallback::new(cb_ref);
    // Stack-push for agent-stream live drain (barge-safe: older streamCb Drop
    // must not clear a newer active callback).
    let active_stream_cb = crate::jni_stream_callback::ActiveStreamCbGuard::new(stream_cb.clone());
    // Pin this id into the spawned future so emitter reply_id bind does not
    // race with a newer barge Guard (stack.last() would steal turn-1).
    let stream_cb_id = active_stream_cb.id();

    let inputs_value: serde_json::Value = serde_json::from_str(&inputs_str)
        .unwrap_or(serde_json::Value::Object(serde_json::Map::new()));

    let (done_tx, done_rx) = std::sync::mpsc::channel::<Result<serde_json::Value, BaseError>>();
    let agent_id_for_task = agent_id.clone();
    crate::TOKIO_RUNTIME.spawn(async move {
        crate::jni_stream_callback::ACTIVE_STREAM_CB_ID
            .scope(stream_cb_id, async move {
                let outcome: Result<serde_json::Value, BaseError> = async {
                    let session =
                        create_agent_session(conv_id_str.as_deref(), Some(&agent_id_for_task));
                    // Agent-events are enabled inside stream_via_controller on the
                    // AgentSessionApi (see prepare_streaming_session there).
                    // `stream_via_controller` is the `&self` JNI entry (the inherent
                    // `stream` needs `&Arc<Self>`, same shape but the helper is clearer).
                    // `stream_modes` is unused by `DuplexController::stream`, so `None`
                    // is faithful.
                    let mut stream = agent_arc
                        .stream_via_controller(inputs_value, &session, None)
                        .await?;
                    // Drain the async iterator and push each frame straight to Java via
                    // the callback. Unlike the react-agent path (which spawns a task
                    // writing to an mpsc rx), `ParallelControllerStream::next_frame` is
                    // self-contained — it drives production internally, so we just pull.
                    // AgentStreamEvents may also arrive via live drain (active streamCb)
                    // while this loop is parked waiting on the next controller chunk.
                    //
                    // `next_frame` (not `next`) so a non-controller frame stays an
                    // `OutputSchema` across the boundary: java's iterator yields those
                    // untouched, and the demo drops raw `llm_output` frames by
                    // `instanceof OutputSchema`. Flattening them into
                    // `ControllerOutputChunk` made the background-completion round
                    // surface as a spurious `System Agent` SSE bubble.
                    while let Some(frame) = stream.next_frame().await? {
                        let sent = match &frame {
                            StreamFrame::Chunk(chunk) => stream_cb.send_controller_chunk(chunk),
                            StreamFrame::Raw(schema) => stream_cb.send_output_schema(schema),
                        };
                        if let Err(e) = sent {
                            log::warn!("Stream callback error, continuing: {}", e);
                        }
                    }
                    Ok(serde_json::json!({ "result_type": "streamed", "output": "" }))
                }
                .await;
                if done_tx.send(outcome).is_err() {
                    log::warn!("duplex streamCb: caller dropped completion channel");
                }
            })
            .await;
    });

    let result = match done_rx.recv() {
        Ok(r) => r,
        Err(_) => Err(openjiuwen_core::common::exception::build_error(
            openjiuwen_core::common::exception::StatusCode::AgentControllerRuntimeError,
            "duplex streamCb task exited without result",
        )),
    };

    // Keep Guard alive until the stream future finishes (recv above).
    drop(active_stream_cb);

    jni_result_or_error(&mut env, result)
}

/// `&self` configure: get the `Arc` from the registry (shared ref, no take)
/// and call `configure_shared`. 2c-β-2: the previous take→`Arc::get_mut`→
/// re-insert path was blocked by the `init()`-stashed `Weak` back-refs (same
/// impedance as `register_rail` — `Arc::get_mut` returns `None` while any
/// `Weak` points at the `Arc`, regardless of `strong_count`), so `configure`
/// always errored "concurrent strong reference". `configure_shared` writes
/// the merged config under the agent's `Arc<RwLock<…>>` field (internal
/// mutability), then propagates to the controller (`set_config` /
/// `wire_ua_atomicity`, both `&self`) — no `Arc::get_mut`, no take, no
/// re-insert, safe even with an in-flight invoke holding a shared `Arc` clone
/// (config writes are serialized by the `RwLock`).
#[no_mangle]
pub extern "system" fn duplex_native_configure(
    mut env: JNIEnv,
    obj: JObject,
    config_json: JString,
) -> jstring {
    let agent_id = duplex_get_agent_id_from_obj(&mut env, &obj);
    let config_str = extract_jstring(&mut env, config_json);

    let agent_arc = match get_duplex_react_agent(&agent_id) {
        Some(a) => a,
        None => return jni_error_json(&mut env, &format!("Agent {} not found", agent_id), 120100),
    };

    let config_value: serde_json::Value = if config_str.is_empty() {
        serde_json::Value::Object(serde_json::Map::new())
    } else {
        serde_json::from_str(&config_str)
            .unwrap_or(serde_json::Value::Object(serde_json::Map::new()))
    };

    // java `configure(Object)` accepts a `ControllerConfig` (java-only typed
    // replace) or a `Map` (merge). Rust `configure_shared(Value)` always
    // merges an object via `merge_controller_config` (snake_case keys).
    let result =
        crate::TOKIO_RUNTIME.block_on(async { agent_arc.configure_shared(config_value).await });

    match result {
        Ok(()) => jni_ok_json(&mut env, &serde_json::json!({ "configured": true })),
        Err(e) => jni_result_or_error(&mut env, Err(e)),
    }
}

/// `&self` hot path: clone the `Arc`, return `get_config()` as JSON.
#[no_mangle]
pub extern "system" fn duplex_native_get_config(mut env: JNIEnv, obj: JObject) -> jstring {
    let agent_id = duplex_get_agent_id_from_obj(&mut env, &obj);
    let agent_arc = match get_duplex_react_agent(&agent_id) {
        Some(a) => a,
        None => return jni_error_json(&mut env, &format!("Agent {} not found", agent_id), 120100),
    };

    let config = agent_arc.get_config();
    jni_ok_json(&mut env, &config)
}

/// `&self` add-tool-schema: get the `Arc` from the registry (shared ref, no
/// take) and call `add_tool_shared`. 2c-β-4: the duplex ReactLoop queries the
/// rust `duplex_ability_manager.list_tool_info()` for the LLM, but the java
/// demo registers tools on the java `DuplexAbilityManager` (a separate
/// instance) — so the LLM saw an empty tool list and never tool_called. The
/// java side now double-writes (BridgingDuplexAbilityManager.addSingle calls
/// super + this) so the card schema lands on the rust shared inbox too.
/// `add_tool_shared` writes under the manager's internal `Mutex` (no
/// `Arc::get_mut`, no take — same 路 W-narrow as register_rail_shared /
/// configure_shared). Tool *instances* stay on the java `Runner.resourceMgr()`;
/// dispatch bridge is a later cut — this only forwards the schema.
#[no_mangle]
pub extern "system" fn duplex_native_add_tool(
    mut env: JNIEnv,
    obj: JObject,
    tool_card_json: JString,
) -> jstring {
    let agent_id = duplex_get_agent_id_from_obj(&mut env, &obj);
    let tc_str = extract_jstring(&mut env, tool_card_json);

    let agent_arc = match get_duplex_react_agent(&agent_id) {
        Some(a) => a,
        None => return jni_error_json(&mut env, &format!("Agent {} not found", agent_id), 120100),
    };

    let tc_value: serde_json::Value =
        serde_json::from_str(&tc_str).unwrap_or(serde_json::Value::Object(serde_json::Map::new()));
    let tool_name = tc_value.get("name").and_then(|n| n.as_str()).unwrap_or("");
    let tool_id = tc_value
        .get("id")
        .and_then(|i| i.as_str())
        .unwrap_or(tool_name);
    let tool_desc = tc_value
        .get("description")
        .and_then(|d| d.as_str())
        .unwrap_or("");
    let params = tc_value
        .get("input_params")
        .cloned()
        .unwrap_or(serde_json::Value::Object(serde_json::Map::new()));
    let timeout_ms = tc_value.get("timeout_ms").and_then(|v| v.as_u64());
    let card = ToolCard::new(tool_id, tool_name, tool_desc).with_params(params);
    let card = match timeout_ms {
        Some(ms) => card.with_timeout_ms(ms),
        None => card,
    };

    let result = crate::TOKIO_RUNTIME.block_on(async { agent_arc.add_tool_shared(card).await });

    match result {
        Ok(()) => jni_ok_json(&mut env, &serde_json::json!({ "added": tool_name })),
        Err(e) => jni_result_or_error(&mut env, Err(e)),
    }
}

/// Remove a late-registered tool card (by name) from the duplex agent's shared
/// inbox, so `list_tool_info` stops advertising it. Counterpart of
/// [`duplex_native_add_tool`]; used when a rail carrying the card is
/// unregistered.
///
/// <p>Executable instances are not touched: they live in the process-global
/// `Runner::global()` (Java `Runner.resourceMgr()`), which this per-agent inbox
/// never owned.</p>
#[no_mangle]
pub extern "system" fn duplex_native_remove_tool(
    mut env: JNIEnv,
    obj: JObject,
    tool_name: JString,
) {
    let agent_id = duplex_get_agent_id_from_obj(&mut env, &obj);
    let name = extract_jstring(&mut env, tool_name);
    let agent_arc = match get_duplex_react_agent(&agent_id) {
        Some(a) => a,
        None => {
            log::warn!("removeTool: duplex agent {} not found in registry", agent_id);
            return;
        }
    };
    let removed = agent_arc.remove_tool_shared(&name);
    log::debug!("removeTool: duplex agent {} tool '{}' removed={}", agent_id, name, removed);
}

/// Thin-shell Phase-4: leftover Java callers of {@code AbilityManager.execute}
/// (legacy ReactLoop / DirectExecute) forward here so execution uses the rust
/// {@code DuplexAbilityManager} → {@code JniCallbackTool} path. Rust-live
/// invoke/stream already calls rust execute in-process and does not need this.
#[no_mangle]
pub extern "system" fn duplex_native_execute_tools(
    mut env: JNIEnv,
    obj: JObject,
    request_json: JString,
) -> jstring {
    let agent_id = duplex_get_agent_id_from_obj(&mut env, &obj);
    let request_str = extract_jstring(&mut env, request_json);

    let agent_arc = match get_duplex_react_agent(&agent_id) {
        Some(a) => a,
        None => return jni_error_json(&mut env, &format!("Agent {} not found", agent_id), 120100),
    };

    let request: serde_json::Value = match serde_json::from_str(&request_str) {
        Ok(v) => v,
        Err(e) => {
            return jni_error_json(
                &mut env,
                &format!("invalid executeTools request JSON: {}", e),
                120102,
            );
        }
    };

    let tool_calls: Vec<ToolCall> = match request.get("tool_calls") {
        Some(v) => match serde_json::from_value(v.clone()) {
            Ok(calls) => calls,
            Err(e) => {
                return jni_error_json(&mut env, &format!("invalid tool_calls: {}", e), 120102);
            }
        },
        None => {
            return jni_error_json(&mut env, "tool_calls is required", 120102);
        }
    };

    let session_id = request
        .get("session_id")
        .and_then(|v| v.as_str())
        .unwrap_or("")
        .trim();
    let tag = request.get("tag").and_then(|v| v.as_str());

    let agent_session = if !session_id.is_empty() {
        Some(duplex_session_for_publish(&agent_arc, session_id))
    } else {
        None
    };

    log::info!(
        "[duplex-runtime] runtime=rust op=executeTools agentId={} tool_calls={} session_id={}",
        agent_id,
        tool_calls.len(),
        session_id
    );

    let entries = crate::TOKIO_RUNTIME.block_on(async {
        let ctx = AgentCallbackContext {
            agent: Some(agent_arc.as_ref()),
            session: agent_session
                .as_ref()
                .map(|s| s.get_inner() as &dyn SessionRef),
            ..Default::default()
        };
        AbilityManager::execute(
            agent_arc.duplex_ability_manager(),
            &ctx,
            &tool_calls,
            None,
            tag,
        )
        .await
    });

    let payload: Vec<serde_json::Value> = entries
        .into_iter()
        .map(|entry| {
            serde_json::json!({
                "result": entry.result,
                "tool_message": entry.tool_message,
            })
        })
        .collect();
    jni_ok_json(&mut env, &serde_json::Value::Array(payload))
}

fn duplex_session_for_publish(
    agent: &DuplexReActAgent,
    session_id: &str,
) -> std::sync::Arc<TaskScopedAgentSessionApi> {
    let session_card = SessionAgentCard::Base(agent.get_card().base.clone());
    let session = AgentSessionApi::new(Some(session_id), None, session_card);
    std::sync::Arc::new(TaskScopedAgentSessionApi::from_inner(std::sync::Arc::new(
        session,
    )))
}

/// Thin-shell: Java rails/publishers enqueue synthetic events onto the rust
/// duplex controller (live EQ for invoke/stream), not the Java controller.
#[no_mangle]
pub extern "system" fn duplex_native_publish_background_complete(
    mut env: JNIEnv,
    obj: JObject,
    session_id: JString,
    payload_json: JString,
) -> jstring {
    let agent_id = duplex_get_agent_id_from_obj(&mut env, &obj);
    let session_id_str = extract_jstring(&mut env, session_id);
    let payload_str = extract_jstring(&mut env, payload_json);

    let agent_arc = match get_duplex_react_agent(&agent_id) {
        Some(a) => a,
        None => return jni_error_json(&mut env, &format!("Agent {} not found", agent_id), 120100),
    };
    if session_id_str.trim().is_empty() {
        return jni_error_json(&mut env, "sessionId is required", 120101);
    }

    let payload: BackgroundDelegationCompletionPayload = match serde_json::from_str(&payload_str) {
        Ok(p) => p,
        Err(e) => {
            return jni_error_json(
                &mut env,
                &format!("invalid BackgroundDelegationCompletionPayload: {}", e),
                120102,
            );
        }
    };

    let session = duplex_session_for_publish(&agent_arc, &session_id_str);
    agent_arc
        .controller()
        .publish_background_delegation_complete(&session, &payload, None);
    jni_ok_json(
        &mut env,
        &serde_json::json!({ "published": true, "kind": "background_complete" }),
    )
}

#[no_mangle]
pub extern "system" fn duplex_native_publish_remote_progress(
    mut env: JNIEnv,
    obj: JObject,
    session_id: JString,
    payload_json: JString,
) -> jstring {
    let agent_id = duplex_get_agent_id_from_obj(&mut env, &obj);
    let session_id_str = extract_jstring(&mut env, session_id);
    let payload_str = extract_jstring(&mut env, payload_json);

    let agent_arc = match get_duplex_react_agent(&agent_id) {
        Some(a) => a,
        None => return jni_error_json(&mut env, &format!("Agent {} not found", agent_id), 120100),
    };
    if session_id_str.trim().is_empty() {
        return jni_error_json(&mut env, "sessionId is required", 120101);
    }

    let payload: RemoteDelegationProgressPayload = match serde_json::from_str(&payload_str) {
        Ok(p) => p,
        Err(e) => {
            return jni_error_json(
                &mut env,
                &format!("invalid RemoteDelegationProgressPayload: {}", e),
                120102,
            );
        }
    };

    let session = duplex_session_for_publish(&agent_arc, &session_id_str);
    agent_arc
        .controller()
        .publish_remote_delegation_progress(&session, &payload, None);
    jni_ok_json(
        &mut env,
        &serde_json::json!({ "published": true, "kind": "remote_progress" }),
    )
}

#[no_mangle]
pub extern "system" fn duplex_native_publish_mcp_progress(
    mut env: JNIEnv,
    obj: JObject,
    session_id: JString,
    payload_json: JString,
) -> jstring {
    let agent_id = duplex_get_agent_id_from_obj(&mut env, &obj);
    let session_id_str = extract_jstring(&mut env, session_id);
    let payload_str = extract_jstring(&mut env, payload_json);

    let agent_arc = match get_duplex_react_agent(&agent_id) {
        Some(a) => a,
        None => return jni_error_json(&mut env, &format!("Agent {} not found", agent_id), 120100),
    };
    if session_id_str.trim().is_empty() {
        return jni_error_json(&mut env, "sessionId is required", 120101);
    }

    let map: serde_json::Map<String, serde_json::Value> = match serde_json::from_str(&payload_str) {
        Ok(serde_json::Value::Object(m)) => m,
        Ok(_) => {
            return jni_error_json(
                &mut env,
                "mcp progress payload must be a JSON object",
                120102,
            );
        }
        Err(e) => {
            return jni_error_json(
                &mut env,
                &format!("invalid mcp progress JSON: {}", e),
                120102,
            );
        }
    };
    let Some(payload) = McpAsyncTaskProgressPayload::from_progress_map(&map) else {
        return jni_error_json(&mut env, "mcp progress payload missing stage", 120102);
    };

    let session = duplex_session_for_publish(&agent_arc, &session_id_str);
    agent_arc
        .controller()
        .publish_mcp_async_task_progress(&session, &payload, None);
    jni_ok_json(
        &mut env,
        &serde_json::json!({ "published": true, "kind": "mcp_progress" }),
    )
}

/// Forward a mid-flight A2A progress event from the Java thin-shell streaming
/// callback into rust core (`remote_a2a_progress_speak_bridge::forward`).
///
/// The host agent is resolved from the registry; session / emitter / engine
/// are not available on this JNI path, so speak / text-delta / context-commit
/// degrade to their `None` branches (async sink publish + lifecycle tracking
/// still run). Mirrors Java `RemoteA2aToolExecutor.execute`'s event callback
/// calling `RemoteA2aProgressSpeakBridge.forward`.
#[no_mangle]
pub extern "system" fn duplex_native_forward_remote_progress(
    mut env: JNIEnv,
    _class: JClass,
    agent_id: JString,
    tool_name: JString,
    event_json: JString,
) {
    let agent_id = extract_jstring(&mut env, agent_id);
    let tool_name_str = extract_jstring(&mut env, tool_name);
    let event_str = extract_jstring(&mut env, event_json);
    let Some(agent_arc) = get_duplex_react_agent(&agent_id) else {
        return;
    };
    let event: serde_json::Value = match serde_json::from_str(&event_str) {
        Ok(v) => v,
        Err(_) => return,
    };
    if event.is_null() {
        return;
    }
    crate::TOKIO_RUNTIME.block_on(async move {
        let host: &dyn openjiuwen_core::duplexagent::base::DuplexHostAgent = agent_arc.as_ref();
        openjiuwen_core::duplexagent::delegation::remote_a2a_progress_speak_bridge::forward(
            &event,
            Some(host),
            None,
            None,
            &tool_name_str,
            None,
        )
        .await;
    });
}

#[no_mangle]
pub extern "system" fn duplex_native_add_matcher(mut env: JNIEnv, obj: JObject, matcher: JObject) {
    let agent_id = duplex_get_agent_id_from_obj(&mut env, &obj);
    let Some(agent_arc) = get_duplex_react_agent(&agent_id) else {
        log::error!("duplex addMatcher: agent {} not found", agent_id);
        return;
    };
    if matcher.is_null() {
        log::warn!("duplex addMatcher: null matcher");
        return;
    }
    let Some((matcher_id, priority)) = read_matcher_identity(&mut env, &matcher) else {
        log::warn!("duplex addMatcher: failed to read matcher identity");
        return;
    };
    let Ok(global_ref) = env.new_global_ref(&matcher) else {
        log::error!("duplex addMatcher: GlobalRef failed");
        return;
    };
    let bridge = Arc::new(JniCallbackMatcher::new(
        matcher_id.clone(),
        priority,
        global_ref,
    ));
    agent_arc
        .controller()
        .add_matcher_with_priority(bridge, priority);
    log::info!(
        "[duplex-runtime] runtime=rust op=addMatcher agentId={} matcherId={} priority={}",
        agent_id,
        matcher_id,
        priority
    );
}

#[no_mangle]
pub extern "system" fn duplex_native_add_task_executor(
    mut env: JNIEnv,
    obj: JObject,
    task_type: JString,
    executor: JObject,
) {
    let agent_id = duplex_get_agent_id_from_obj(&mut env, &obj);
    let tt_str = extract_jstring(&mut env, task_type);
    let Some(agent_arc) = get_duplex_react_agent(&agent_id) else {
        log::error!("duplex addTaskExecutor: agent {} not found", agent_id);
        return;
    };
    if executor.is_null() || tt_str.is_empty() {
        log::warn!("duplex addTaskExecutor: null executor or empty taskType");
        return;
    }
    let Ok(global_ref) = env.new_global_ref(&executor) else {
        log::error!("duplex addTaskExecutor: GlobalRef failed");
        return;
    };
    let task_manager = agent_arc.controller().task_manager();
    let bridge = Arc::new(JniDuplexTaskExecutorBridge::new(global_ref, task_manager));
    let executor: Arc<
        dyn openjiuwen_core::duplexagent::scheduler::DuplexTaskExecutor,
    > = if tt_str == ReActTaskExecutor::TASK_TYPE {
        let native = agent_arc.make_react_task_executor();
        Arc::new(PendingFirstDuplexTaskExecutor::new(native, bridge))
    } else {
        bridge
    };
    crate::TOKIO_RUNTIME.block_on(async {
        agent_arc
            .controller()
            .add_task_executor(&tt_str, executor)
            .await;
    });
    log::info!(
        "[duplex-runtime] runtime=rust op=addTaskExecutor agentId={} taskType={}",
        agent_id,
        tt_str
    );
}

#[no_mangle]
pub extern "system" fn duplex_native_destroy(mut env: JNIEnv, obj: JObject) {
    let agent_id = duplex_get_agent_id_from_obj(&mut env, &obj);
    crate::jni_bg_completion_formatter::unbind_java_host(&agent_id);
    remove_duplex_react_agent(&agent_id);
}

/// Register a Java `Consumer<AgentCallbackContext>` as a Rust `AgentRail`
/// bound to one event, plus the Java `DuplexReActAgent` instance (`agent`)
/// to dispatch back into as `ctx.agent` (so delegation rails reach
/// `getDuplexController().getConfig()` via `ctx.getAgent()`).
///
/// `event_ordinal` is `AgentCallbackEvent.ordinal()` in **Java enum order**
/// (0=BEFORE_INVOKE,1=AFTER_INVOKE,2=BEFORE_TASK_ITERATION,
/// 3=AFTER_TASK_ITERATION,4=BEFORE_MODEL_CALL,5=AFTER_MODEL_CALL,
/// 6=ON_MODEL_EXCEPTION,7=BEFORE_TOOL_CALL,8=AFTER_TOOL_CALL,
/// 9=ON_TOOL_EXCEPTION). The Rust enum's repr order differs, so we map
/// manually (never `as`) — mirrors `react_agent.rs::native_register_callback`.
///
/// The duplex registry stores `Arc<DuplexReActAgent>` (no `Mutex`), so
/// `register_rail(&mut self, ...)` is served by the same take→`Arc::get_mut`→
/// re-insert pattern as `duplex_native_configure` (safe at setup time, before
/// the ReactLoop runs and holds only a `Weak` back-ref).
#[no_mangle]
pub extern "system" fn duplex_native_register_callback(
    mut env: JNIEnv,
    obj: JObject,
    event_ordinal: jint,
    callback: JObject,
    agent: JObject,
    priority: jint,
) {
    let agent_id = duplex_get_agent_id_from_obj(&mut env, &obj);
    let event = match event_ordinal {
        0 => AgentCallbackEvent::BeforeInvoke,
        1 => AgentCallbackEvent::AfterInvoke,
        // Java enum order (singleagent/rail/AgentCallbackEvent.java):
        // BEFORE_TASK_ITERATION=2, AFTER_TASK_ITERATION=3, BEFORE_MODEL_CALL=4,
        // AFTER_MODEL_CALL=5, ON_MODEL_EXCEPTION=6, BEFORE_TOOL_CALL=7,
        // AFTER_TOOL_CALL=8, ON_TOOL_EXCEPTION=9
        2 => AgentCallbackEvent::BeforeTaskIteration,
        3 => AgentCallbackEvent::AfterTaskIteration,
        4 => AgentCallbackEvent::BeforeModelCall,
        5 => AgentCallbackEvent::AfterModelCall,
        6 => AgentCallbackEvent::OnModelException,
        7 => AgentCallbackEvent::BeforeToolCall,
        8 => AgentCallbackEvent::AfterToolCall,
        9 => AgentCallbackEvent::OnToolException,
        _ => {
            log::warn!(
                "duplex registerCallback: unknown event ordinal {}",
                event_ordinal
            );
            return;
        }
    };

    let cb_ref = match env.new_global_ref(&callback) {
        Ok(g) => g,
        Err(e) => {
            log::error!(
                "duplex registerCallback: failed to create callback GlobalRef: {}",
                e
            );
            return;
        }
    };
    let agent_ref = match env.new_global_ref(&agent) {
        Ok(g) => g,
        Err(e) => {
            log::error!(
                "duplex registerCallback: failed to create agent GlobalRef: {}",
                e
            );
            return;
        }
    };

    let rail = JniCallbackRail::new(
        cb_ref,
        event,
        priority,
        DUPLEX_DISPATCH_CLASS,
        Some(agent_ref),
    );

    // 2c-β-1: get (not take) + register_rail_shared (not Arc::get_mut). The
    // duplex registry stores `Arc<DuplexReActAgent>` with no inner Mutex,
    // and `init()` stashed a `Weak` back-ref into the controller's
    // executor/handler (cycle break). `Arc::get_mut` returns `None` while any
    // `Weak` points at the `Arc` (regardless of `strong_count`), so the prior
    // take→get_mut→re-insert path failed with "concurrent strong reference"
    // at every registerCallback. `register_rail_shared(&self, ...)` inits +
    // stores the rail via the callback manager's internal-`Mutex` inbox —
    // reachable with a shared `&self`, no `Arc::get_mut`, no re-insert. The
    // agent stays in the registry throughout (no take/re-insert churn).
    let agent_arc = match get_duplex_react_agent(&agent_id) {
        Some(a) => a,
        None => {
            log::warn!(
                "duplex registerCallback: agent {} not found in registry",
                agent_id
            );
            return;
        }
    };

    let rail_box: Box<dyn openjiuwen_core::agents::rail::AgentRail> = Box::new(rail);
    let result =
        crate::TOKIO_RUNTIME.block_on(async { agent_arc.register_rail_shared(rail_box).await });

    if let Err(e) = result {
        log::warn!("duplex registerCallback: register_rail failed: {}", e);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use openjiuwen_core::duplexagent::agent_registry::{
        get_duplex_react_agent, register_duplex_react_agent,
    };

    fn test_card() -> AgentCard {
        AgentCard::new("duplex-jni-test", "DuplexJniTestAgent", "test host")
    }

    /// Offline `ReactRuntimeConfig` (mirrors `duplex_react_agent.rs`'s
    /// `test_runtime_config`): `configure_model_client` builds a reqwest
    /// client that does NOT touch the network at construction — only when the
    /// ReactLoop later invokes the model. So `DuplexReActAgent::new` + the
    /// registry round-trip is a live, network-free exercise of the thin-shell
    /// rust contract.
    fn test_runtime_config() -> ReactRuntimeConfig {
        let mut rc = ReActAgentConfig::new();
        rc.configure_model_client("OpenAI", "key", "https://x/v1", "m", false);
        ReactRuntimeConfig::new(rc, "system prompt")
    }

    async fn build_and_register_agent(id: &str) -> Arc<DuplexReActAgent> {
        let agent = DuplexReActAgent::new(test_card(), test_runtime_config(), None)
            .await
            .expect("agent builds");
        register_duplex_react_agent(id, Arc::clone(&agent));
        agent
    }

    /// The registry round-trip is the rust half of the thin-shell contract:
    /// `duplex_native_create` registers an `Arc<DuplexReActAgent>` keyed by
    /// agent-id; `duplex_native_invoke`/`stream`/`get_config` look it up. This
    /// verifies the lookup yields the same shared `Arc` the ctor built (the
    /// registry stores the exact `Arc`, not a copy) and the unregister/remove
    /// path clears it. The "single strong owner" invariant (strong_count==1)
    /// belongs to the core layer's `duplex_react_agent.rs` tests — there
    /// the agent is never registered, so no extra strong clones exist; here
    /// the registry itself legitimately holds one, so we don't re-assert it.
    #[tokio::test]
    async fn registry_roundtrip_returns_registered_arc() {
        let agent = build_and_register_agent("duplex-jni-test").await;
        let looked_up =
            get_duplex_react_agent("duplex-jni-test").expect("registered agent is lookable-up");
        // The registry stores the exact Arc instance the ctor built (shared,
        // not copied) — invoke/stream/get_config on the JNI hot path all see
        // the same agent.
        assert!(Arc::ptr_eq(&agent, &looked_up), "get returns the same Arc");
        remove_duplex_react_agent("duplex-jni-test");
        assert!(get_duplex_react_agent("duplex-jni-test").is_none());
    }

    /// `duplex_native_invoke`/`stream`/`configure` all branch on
    /// `get_duplex_react_agent(id) -> None` and return a "not found" error
    /// JSON. Verify that branch's rust contract: a missing id yields None
    /// (never panics), so the JNI entry surfaces `Agent {id} not found` rather
    /// than crashing the agent thread.
    #[tokio::test]
    async fn missing_agent_lookup_is_none() {
        assert!(get_duplex_react_agent("nonexistent-agent-id").is_none());
    }

    /// `duplex_native_configure` (2c-β-2) gets the `Arc` from the registry
    /// (shared ref, no take) and calls `configure_shared` — the previous
    /// take→`Arc::get_mut`→re-insert path was blocked by the `init()`-stashed
    /// `Weak` back-refs (`Arc::get_mut` returns `None` while any `Weak` points
    /// at the `Arc`). Verify the new contract: the id stays lookable-up across
    /// configure (never taken out), and the merged config lands on the agent.
    #[tokio::test]
    async fn configure_shared_keeps_agent_registered_and_applies_config() {
        let agent = build_and_register_agent("duplex-cfg-test").await;
        // Configure via the &self path the JNI caller uses.
        let cfg = serde_json::json!({ "enable_session_ua_atomicity": true });
        agent
            .configure_shared(cfg)
            .await
            .expect("configure_shared succeeds with a shared &self");
        // The agent was never taken out — it stays registered the whole time.
        let still_registered = get_duplex_react_agent("duplex-cfg-test")
            .expect("configure_shared did not take the agent out of the registry");
        assert!(Arc::ptr_eq(&still_registered, &agent));
        // The merged config is reflected in get_config.
        assert_eq!(
            still_registered.get_config()["enable_session_ua_atomicity"],
            serde_json::Value::Bool(true)
        );
        remove_duplex_react_agent("duplex-cfg-test");
    }
}
