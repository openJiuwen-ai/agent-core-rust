use jni::objects::{JClass, JObject, JString};
use jni::sys::{jint, jlong, jstring};
use jni::JNIEnv;

use openjiuwen_core::agents::AgentCard;
use openjiuwen_core::agents::BaseAgent;
use openjiuwen_core::agents::ReActAgent;
use openjiuwen_core::agents::ReActAgentConfig;
use openjiuwen_core::common::exception::{build_error, BaseError, StatusCode};
use openjiuwen_core::session::create_agent_session;
use openjiuwen_core::tools::ToolCard;

use crate::helpers::*;
use crate::jni_callback_rail::JniCallbackRail;
use crate::jni_callback_tool::JniCallbackTool;
use crate::jni_stream_callback::JniStreamCallback;
use openjiuwen_core::duplexagent::agent_registry::{
    get_react_agent_instance, register_react_agent, take_react_agent_instance,
};

const CLASS_PATH: &str = "com/openjiuwen/jni/JniReActAgent";

fn config_error(message: &str) -> BaseError {
    build_error(StatusCode::ConfigError, message)
}

fn agent_response(env: &mut JNIEnv, result: Result<serde_json::Value, BaseError>) -> jstring {
    if env.exception_check().unwrap_or(false) {
        let _ = env.exception_clear();
        return jni_error_json(env, "Agent JNI argument conversion failed", 120100);
    }
    let value = result.unwrap_or_else(|error| {
        serde_json::json!({"code":error.code(), "status":error.status().name(),
            "message":error.message(), "result_type":"error"})
    });
    new_jstring(env, &value.to_string())
}

fn parse_invoke_inputs(
    raw: &str,
    conversation: Option<String>,
) -> Result<serde_json::Value, BaseError> {
    let mut inputs: serde_json::Value =
        serde_json::from_str(raw).map_err(|_| config_error("Invalid invoke inputs JSON"))?;
    let fields = inputs
        .as_object_mut()
        .ok_or_else(|| config_error("Invoke inputs must be an object"))?;
    if let Some(conversation) = conversation {
        fields.insert(
            "conversation_id".into(),
            serde_json::Value::String(conversation),
        );
    }
    Ok(inputs)
}

fn drain_and_cleanup_agent(handle: &std::sync::Arc<tokio::sync::Mutex<ReActAgent>>, reason: &str) {
    let result =
        crate::TOKIO_RUNTIME.block_on(async { handle.lock().await.wait_for_rails().await });
    if let Err(error) = result {
        log::error!(
            "ReActAgent rail drain failed during {reason}: {}",
            error.message()
        );
    }
    crate::jni_agent_lifecycle::run_agent_cleanups(handle);
}

pub fn register_react_agent_methods(env: &mut JNIEnv) {
    let methods = [
        jni::NativeMethod {
            name: jni::strings::JNIString::from("nativeCreate"),
            sig: jni::strings::JNIString::from("(Ljava/lang/String;Ljava/lang/String;Ljava/lang/String;)Ljava/lang/String;"),
            fn_ptr: native_create as *mut std::ffi::c_void,
        },
        jni::NativeMethod {
            name: jni::strings::JNIString::from("configure"),
            sig: jni::strings::JNIString::from("(Ljava/lang/String;)V"),
            fn_ptr: native_configure as *mut std::ffi::c_void,
        },
        jni::NativeMethod {
            name: jni::strings::JNIString::from("invoke"),
            sig: jni::strings::JNIString::from("(Ljava/lang/String;Ljava/lang/String;)Ljava/lang/String;"),
            fn_ptr: native_invoke as *mut std::ffi::c_void,
        },
        jni::NativeMethod {
            name: jni::strings::JNIString::from("stream"),
            sig: jni::strings::JNIString::from("(Ljava/lang/String;Ljava/lang/String;)Ljava/lang/String;"),
            fn_ptr: native_stream as *mut std::ffi::c_void,
        },
        jni::NativeMethod {
            name: jni::strings::JNIString::from("streamCb"),
            sig: jni::strings::JNIString::from("(Ljava/lang/String;Ljava/lang/String;Lcom/openjiuwen/jni/JniStreamCallback;)Ljava/lang/String;"),
            fn_ptr: native_stream_cb as *mut std::ffi::c_void,
        },
        jni::NativeMethod {
            name: jni::strings::JNIString::from("getCard"),
            sig: jni::strings::JNIString::from("()Ljava/lang/String;"),
            fn_ptr: native_get_card as *mut std::ffi::c_void,
        },
        jni::NativeMethod {
            name: jni::strings::JNIString::from("registerCallback"),
            // Returns the registered rail's data-pointer key (0 on failure), so
            // Java can later call unregisterCallback(key). See P1 in the plan:
            // registerRail bridges hooks then relies on this key to undo them.
            sig: jni::strings::JNIString::from("(ILjava/lang/Object;I)J"),
            fn_ptr: native_register_callback as *mut std::ffi::c_void,
        },
        jni::NativeMethod {
            name: jni::strings::JNIString::from("unregisterCallback"),
            sig: jni::strings::JNIString::from("(J)V"),
            fn_ptr: native_unregister_callback as *mut std::ffi::c_void,
        },
        jni::NativeMethod {
            name: jni::strings::JNIString::from("waitForRails"),
            sig: jni::strings::JNIString::from("()V"),
            fn_ptr: native_wait_for_rails as *mut std::ffi::c_void,
        },
        jni::NativeMethod {
            name: jni::strings::JNIString::from("destroy"),
            sig: jni::strings::JNIString::from("()V"),
            fn_ptr: native_destroy as *mut std::ffi::c_void,
        },
        jni::NativeMethod {
            name: jni::strings::JNIString::from("addTool"),
            sig: jni::strings::JNIString::from("(Ljava/lang/String;)Ljava/lang/String;"),
            fn_ptr: native_add_tool as *mut std::ffi::c_void,
        },
        jni::NativeMethod {
            name: jni::strings::JNIString::from("removeTool"),
            sig: jni::strings::JNIString::from("(Ljava/lang/String;)V"),
            fn_ptr: native_remove_tool as *mut std::ffi::c_void,
        },
        jni::NativeMethod {
            name: jni::strings::JNIString::from("addCallbackTool"),
            sig: jni::strings::JNIString::from("(Lcom/openjiuwen/jni/JniToolCallback;Ljava/lang/String;)Ljava/lang/String;"),
            fn_ptr: native_add_callback_tool as *mut std::ffi::c_void,
        },
    ];

    env.register_native_methods(CLASS_PATH, &methods)
        .unwrap_or_else(|e| log::error!("Failed to register ReActAgent native methods: {}", e));
}

pub(crate) fn get_agent_id_from_obj(env: &mut JNIEnv, obj: &JObject) -> String {
    get_field_string(env, obj, "agentId")
}

pub(crate) fn get_agent_instance_id_from_obj(env: &mut JNIEnv, obj: &JObject) -> String {
    get_field_string(env, obj, "instanceId")
}

fn get_react_agent_from_obj(
    env: &mut JNIEnv,
    obj: &JObject,
) -> Option<std::sync::Arc<tokio::sync::Mutex<ReActAgent>>> {
    let instance_id = get_agent_instance_id_from_obj(env, obj);
    get_react_agent_instance(&instance_id)
}

#[no_mangle]
pub extern "system" fn native_create(
    mut env: JNIEnv,
    _class: JClass,
    id: JString,
    name: JString,
    description: JString,
) -> jstring {
    let id_str = extract_jstring(&mut env, id);
    let name_str = extract_jstring(&mut env, name);
    let desc_str = extract_jstring(&mut env, description);

    let card = AgentCard::new(&id_str, &name_str, &desc_str);
    let agent = ReActAgent::new(card);
    let agent_id = agent.card().id().to_string();
    match register_react_agent(&agent_id, agent) {
        Ok((instance_id, _)) => new_jstring(&mut env, &instance_id),
        Err(()) => {
            let _ = env.throw_new(
                "java/lang/IllegalStateException",
                format!("ReActAgent id is already registered: {agent_id}"),
            );
            new_jstring(&mut env, "")
        }
    }
}

#[no_mangle]
pub extern "system" fn native_configure(mut env: JNIEnv, obj: JObject, config_json: JString) {
    let instance_id = get_agent_instance_id_from_obj(&mut env, &obj);
    let config_str = extract_jstring(&mut env, config_json);

    let agent_arc = get_react_agent_instance(&instance_id);
    if agent_arc.is_none() {
        log::error!("ReActAgent instance {} not found in registry", instance_id);
        return;
    }

    let result = crate::TOKIO_RUNTIME.block_on(async {
        let agent_arc = agent_arc.unwrap();
        let mut agent = agent_arc.lock().await;
        let value: serde_json::Value = serde_json::from_str(&config_str)
            .map_err(|_| config_error("Invalid ReActAgent config JSON"))?;
        let config: ReActAgentConfig = serde_json::from_value(value)
            .map_err(|_| config_error("Invalid ReActAgent configuration fields"))?;
        agent.configure(config);
        Ok::<_, BaseError>(())
    });
    if let Err(error) = result {
        log::error!("Failed to configure ReActAgent: {}", error.message());
    }
}

#[no_mangle]
pub extern "system" fn native_invoke(
    mut env: JNIEnv,
    obj: JObject,
    inputs_json: JString,
    conversation_id: JString,
) -> jstring {
    let agent_id = get_agent_id_from_obj(&mut env, &obj);
    let inputs_str = extract_jstring(&mut env, inputs_json);
    let conv_id_str = extract_optional_jstring(&mut env, conversation_id);

    let agent_arc = get_react_agent_from_obj(&mut env, &obj);
    if agent_arc.is_none() {
        return jni_error_json(&mut env, &format!("Agent {} not found", agent_id), 120100);
    }

    let inputs = match parse_invoke_inputs(&inputs_str, conv_id_str) {
        Ok(inputs) => inputs,
        Err(error) => return agent_response(&mut env, Err(error)),
    };

    let result = crate::TOKIO_RUNTIME.block_on(async {
        let agent_arc = agent_arc.unwrap();
        let mut agent = agent_arc.lock().await;

        // Preserve request identity for the native invocation and its rails.
        agent.invoke(inputs, None).await
    });

    agent_response(&mut env, result)
}

#[no_mangle]
pub extern "system" fn native_stream(
    mut env: JNIEnv,
    obj: JObject,
    inputs_json: JString,
    conversation_id: JString,
) -> jstring {
    let agent_id = get_agent_id_from_obj(&mut env, &obj);
    let inputs_str = extract_jstring(&mut env, inputs_json);
    let conv_id_str = extract_optional_jstring(&mut env, conversation_id);

    let agent_arc = get_react_agent_from_obj(&mut env, &obj);
    if agent_arc.is_none() {
        return jni_error_json(&mut env, &format!("Agent {} not found", agent_id), 120100);
    }

    let inputs_value = match parse_invoke_inputs(&inputs_str, conv_id_str) {
        Ok(inputs) => inputs,
        Err(error) => return agent_response(&mut env, Err(error)),
    };
    let conv_id_str = inputs_value
        .get("conversation_id")
        .and_then(|value| value.as_str())
        .map(str::to_owned);
    let query = inputs_value
        .get("query")
        .and_then(|q| q.as_str())
        .unwrap_or("")
        .to_string();

    let result = crate::TOKIO_RUNTIME.block_on(async {
        let agent_arc = agent_arc.unwrap();
        let mut session = create_agent_session(conv_id_str.as_deref(), Some(&agent_id));

        let rx = session.take_stream_rx().unwrap_or_else(|| {
            let (_, rx) = tokio::sync::mpsc::channel(1);
            rx
        });

        let query_clone = query.clone();
        let agent_arc_clone = agent_arc.clone();
        let mut invocation = openjiuwen_core::agents::rail::InvocationContext::default();
        invocation.query_payload = Some(inputs_value);

        let agent_task = tokio::spawn(async move {
            let mut agent = agent_arc_clone.lock().await;
            let _ = agent
                .react_loop_stream_with_context(&mut session, &query_clone, invocation)
                .await;
        });

        use futures::StreamExt;
        let chunks: Vec<serde_json::Value> = tokio_stream::wrappers::ReceiverStream::new(rx)
            .map(|schema| {
                serde_json::json!({
                    "type": schema.type_,
                    "payload": schema.payload,
                })
            })
            .collect()
            .await;

        agent_task.await.map_err(|e| {
            openjiuwen_core::common::exception::build_error(
                openjiuwen_core::common::exception::StatusCode::AgentControllerRuntimeError,
                e.to_string(),
            )
        })?;

        Ok(serde_json::Value::Array(chunks))
    });

    agent_response(&mut env, result)
}

/// True streaming variant: invokes `JniStreamCallback.onChunk(type, payloadJson)`
/// for each OutputSchema chunk as the ReAct loop produces it, then returns the
/// final result JSON when the loop completes. Unlike `native_stream`, chunks
/// are delivered incrementally (token-by-token / step-by-step), not collected.
#[no_mangle]
pub extern "system" fn native_stream_cb(
    mut env: JNIEnv,
    obj: JObject,
    inputs_json: JString,
    conversation_id: JString,
    callback: JObject,
) -> jstring {
    let agent_id = get_agent_id_from_obj(&mut env, &obj);
    let inputs_str = extract_jstring(&mut env, inputs_json);
    let conv_id_str = extract_optional_jstring(&mut env, conversation_id);

    let agent_arc = get_react_agent_from_obj(&mut env, &obj);
    if agent_arc.is_none() {
        return jni_error_json(&mut env, &format!("Agent {} not found", agent_id), 120100);
    }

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

    let inputs_value = match parse_invoke_inputs(&inputs_str, conv_id_str) {
        Ok(inputs) => inputs,
        Err(error) => return agent_response(&mut env, Err(error)),
    };
    let conv_id_str = inputs_value
        .get("conversation_id")
        .and_then(|value| value.as_str())
        .map(str::to_owned);
    let query = inputs_value
        .get("query")
        .and_then(|q| q.as_str())
        .unwrap_or("")
        .to_string();

    let result = crate::TOKIO_RUNTIME.block_on(async {
        let agent_arc = agent_arc.unwrap();
        let mut session = create_agent_session(conv_id_str.as_deref(), Some(&agent_id));

        let rx = session.take_stream_rx().unwrap_or_else(|| {
            let (_, rx) = tokio::sync::mpsc::channel(1);
            rx
        });

        let query_clone = query.clone();
        let agent_arc_clone = agent_arc.clone();
        let mut invocation = openjiuwen_core::agents::rail::InvocationContext::default();
        invocation.query_payload = Some(inputs_value);

        // Run the ReAct loop on a worker task; it writes OutputSchema chunks
        // into the session's stream channel as they arrive (LLM tokens, tool
        // calls/results, reasoning, usage, final answer).
        let agent_task = tokio::spawn(async move {
            let mut agent = agent_arc_clone.lock().await;
            let _ = agent
                .react_loop_stream_with_context(&mut session, &query_clone, invocation)
                .await;
        });

        // Consume the channel on this thread and push each chunk straight to
        // Java via the callback. block_in_place inside send_chunk keeps the
        // JNI call off the async runtime's core. The loop exits when the
        // agent task drops the sender (loop completes).
        use futures::StreamExt;
        let mut stream = tokio_stream::wrappers::ReceiverStream::new(rx);
        while let Some(schema) = stream.next().await {
            if let Err(e) = stream_cb.send_chunk(&schema) {
                log::warn!("Stream callback error, continuing: {}", e);
            }
        }

        agent_task.await.map_err(|e| {
            openjiuwen_core::common::exception::build_error(
                openjiuwen_core::common::exception::StatusCode::AgentControllerRuntimeError,
                e.to_string(),
            )
        })?;

        Ok(serde_json::json!({ "result_type": "streamed", "output": "" }))
    });

    agent_response(&mut env, result)
}

#[no_mangle]
pub extern "system" fn native_get_card(mut env: JNIEnv, obj: JObject) -> jstring {
    let agent_arc = get_react_agent_from_obj(&mut env, &obj);

    if agent_arc.is_none() {
        return new_jstring(&mut env, "{}");
    }

    let agent_arc = agent_arc.unwrap();
    let agent = agent_arc.blocking_lock();
    let card = agent.card();

    let card_json = serde_json::json!({
        "id": card.id(),
        "name": card.name(),
        "description": card.description(),
    });

    jni_ok_json(&mut env, &card_json)
}

/// Register a Java `Consumer<AgentCallbackContext>` as a Rust `AgentRail`.
///
/// Java calls `jniAgent.registerCallback(eventOrdinal, callback, priority)`
/// where `eventOrdinal` is the Java enum ordinal. Keep this mapping explicit:
/// Java currently exposes 10 events (0..9), while Rust also has the internal
/// `InvokeCompleted` internal lifecycle event. Java cannot register it;
/// unknown ordinals are rejected below. Valid
/// callbacks are wrapped in a `JniCallbackRail` and registered generically.
#[no_mangle]
pub extern "system" fn native_register_callback(
    mut env: JNIEnv,
    obj: JObject,
    event_ordinal: jint,
    callback: JObject,
    priority: jint,
) -> jlong {
    use openjiuwen_core::agents::rail::AgentCallbackEvent;

    let instance_id = get_agent_instance_id_from_obj(&mut env, &obj);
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
            log::warn!("registerCallback: unknown event ordinal {}", event_ordinal);
            return 0;
        }
    };

    let global_ref = env.new_global_ref(&callback);
    let cb_ref = match global_ref {
        Ok(g) => g,
        Err(e) => {
            log::error!("registerCallback: failed to create GlobalRef: {}", e);
            return 0;
        }
    };

    let rail = JniCallbackRail::new(
        cb_ref,
        event,
        priority,
        crate::jni_callback_rail::SINGLEAGENT_DISPATCH_CLASS,
        None,
    );

    let agent_arc = get_react_agent_instance(&instance_id);
    if agent_arc.is_none() {
        log::warn!(
            "registerCallback: agent instance {} not found in registry",
            instance_id
        );
        return 0;
    }
    let agent_arc = agent_arc.unwrap();

    // register_rail is async; block on the tokio runtime (same pattern as
    // native_invoke). The rail is boxed and pushed into the agent's rails vec.
    //
    // Compute the data-pointer identity *before* the Box moves into the
    // manager: `unregister_rail_by_key` matches on exactly this value, and
    // moving a Box does not change the heap allocation it points at.
    let rail_box: Box<dyn openjiuwen_core::agents::rail::AgentRail> = Box::new(rail);
    let key = (&*rail_box as &dyn openjiuwen_core::agents::rail::AgentRail
        as *const dyn openjiuwen_core::agents::rail::AgentRail as *const ()) as usize;

    let result = crate::TOKIO_RUNTIME.block_on(async {
        let mut agent = agent_arc.lock().await;
        agent.register_rail(rail_box).await
    });
    match result {
        Ok(()) => key as jlong,
        Err(e) => {
            log::warn!("registerCallback: register_rail failed: {}", e);
            0
        }
    }
}

/// Unregister a callback registered via [`native_register_callback`], by the
/// key that call returned. Mirrors Java `BaseAgent.unregisterRail(rail)`:
/// removes the rail from the manager, runs `uninit`, and drops its tools /
/// prompt sections. A key of 0 (registration failed) is ignored.
#[no_mangle]
pub extern "system" fn native_unregister_callback(mut env: JNIEnv, obj: JObject, key: jlong) {
    if key <= 0 {
        return;
    }
    let instance_id = get_agent_instance_id_from_obj(&mut env, &obj);
    let agent_arc = match get_react_agent_instance(&instance_id) {
        Some(arc) => arc,
        None => {
            log::warn!(
                "unregisterCallback: agent instance {} not found in registry",
                instance_id
            );
            return;
        }
    };
    let _ = crate::TOKIO_RUNTIME.block_on(async {
        let mut agent = agent_arc.lock().await;
        agent.unregister_rail_by_key(key as usize).await
    });
}

#[no_mangle]
pub extern "system" fn native_wait_for_rails(mut env: JNIEnv, obj: JObject) {
    let instance_id = get_agent_instance_id_from_obj(&mut env, &obj);
    let Some(agent_arc) = get_react_agent_instance(&instance_id) else {
        let _ = env.throw_new(
            "java/lang/IllegalStateException",
            format!("Agent instance {instance_id} not found"),
        );
        return;
    };

    let result =
        crate::TOKIO_RUNTIME.block_on(async { agent_arc.lock().await.wait_for_rails().await });
    if let Err(error) = result {
        let _ = env.throw_new(
            "java/lang/IllegalStateException",
            format!("Failed to wait for ReActAgent rails: {}", error.message()),
        );
    }
}

#[no_mangle]
pub extern "system" fn native_destroy(mut env: JNIEnv, obj: JObject) {
    let instance_id = get_agent_instance_id_from_obj(&mut env, &obj);
    if let Some(handle) = take_react_agent_instance(&instance_id) {
        drain_and_cleanup_agent(&handle, "destroy");
    }
}

#[no_mangle]
pub extern "system" fn native_add_tool(
    mut env: JNIEnv,
    obj: JObject,
    tool_card_json: JString,
) -> jstring {
    let instance_id = get_agent_instance_id_from_obj(&mut env, &obj);
    let tc_str = extract_jstring(&mut env, tool_card_json);

    let agent_arc = get_react_agent_instance(&instance_id);
    if agent_arc.is_none() {
        return jni_error_json(
            &mut env,
            &format!("Agent instance {} not found", instance_id),
            120100,
        );
    }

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

    let agent_arc = agent_arc.unwrap();
    let mut agent = agent_arc.blocking_lock();
    let result = agent.ability_manager_mut().add(card);

    new_jstring(&mut env, &format!("added_{}", result.name))
}

/// Remove a tool by name from the Rust agent's ability manager.
///
/// Counterpart of [`native_add_tool`], used when a rail that carried the tool
/// is unregistered: the Java side drops the card from its own ability manager
/// and this drops the Rust copy so the LLM no longer sees it.
#[no_mangle]
pub extern "system" fn native_remove_tool(mut env: JNIEnv, obj: JObject, tool_name: JString) {
    let instance_id = get_agent_instance_id_from_obj(&mut env, &obj);
    let name = extract_jstring(&mut env, tool_name);
    let agent_arc = match get_react_agent_instance(&instance_id) {
        Some(arc) => arc,
        None => {
            log::warn!(
                "removeTool: agent instance {} not found in registry",
                instance_id
            );
            return;
        }
    };
    let mut agent = agent_arc.blocking_lock();
    agent.ability_manager_mut().remove(&name);
}

#[no_mangle]
pub extern "system" fn native_add_callback_tool(
    mut env: JNIEnv,
    obj: JObject,
    callback: JObject,
    tool_card_json: JString,
) -> jstring {
    let instance_id = get_agent_instance_id_from_obj(&mut env, &obj);
    let tc_str = extract_jstring(&mut env, tool_card_json);

    let agent_arc = get_react_agent_instance(&instance_id);
    if agent_arc.is_none() {
        return jni_error_json(
            &mut env,
            &format!("Agent instance {} not found", instance_id),
            120100,
        );
    }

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

    let global_ref = env.new_global_ref(&callback);
    match global_ref {
        Ok(gref) => {
            let cb_tool = JniCallbackTool::new(card, gref);

            let agent_arc = agent_arc.unwrap();
            let mut agent = agent_arc.blocking_lock();
            agent
                .ability_manager_mut()
                .add_tool(std::sync::Arc::new(cb_tool));

            new_jstring(&mut env, &format!("added_callback_{}", tool_name))
        }
        Err(e) => {
            log::error!("Failed to create GlobalRef for callback: {}", e);
            jni_error_json(
                &mut env,
                &format!("Failed to create GlobalRef: {}", e),
                182100,
            )
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn invoke_inputs_preserve_rail_metadata_and_fallback_conversation_id() {
        let value = parse_invoke_inputs(
            r#"{"query":"hello","metadata":{"tenant":"alice"},"conversation_id":"from-input"}"#,
            None,
        )
        .unwrap();
        assert_eq!(value["metadata"]["tenant"], "alice");
        assert_eq!(value["conversation_id"], "from-input");

        let value = parse_invoke_inputs(
            r#"{"query":"weather","metadata":{"tenant":"alice"},"conversation_id":"from-input"}"#,
            Some("from-argument".into()),
        )
        .unwrap();
        assert_eq!(value["metadata"]["tenant"], "alice");
        assert_eq!(value["conversation_id"], "from-argument");
    }
}
