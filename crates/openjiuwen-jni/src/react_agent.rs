use jni::objects::{JClass, JObject, JString};
use jni::sys::{jint, jlong, jstring};
use jni::JNIEnv;

use openjiuwen_core::tools::ToolCard;
use openjiuwen_core::session::create_agent_session;
use openjiuwen_core::agents::AgentCard;
use openjiuwen_core::agents::BaseAgent;
use openjiuwen_core::agents::ReActAgent;
use openjiuwen_core::agents::ReActAgentConfig;

use crate::helpers::*;
use crate::jni_callback_rail::JniCallbackRail;
use crate::jni_callback_tool::JniCallbackTool;
use crate::jni_stream_callback::JniStreamCallback;
use openjiuwen_core::duplexagent::agent_registry::{
    get_react_agent, register_react_agent, remove_react_agent,
};

const CLASS_PATH: &str = "com/openjiuwen/jni/JniReActAgent";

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

fn get_agent_id_from_obj(env: &mut JNIEnv, obj: &JObject) -> String {
    get_field_string(env, obj, "agentId")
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
    register_react_agent(&agent_id, agent);

    new_jstring(&mut env, &agent_id)
}

#[no_mangle]
pub extern "system" fn native_configure(mut env: JNIEnv, obj: JObject, config_json: JString) {
    let agent_id = get_agent_id_from_obj(&mut env, &obj);
    let config_str = extract_jstring(&mut env, config_json);

    let agent_arc = get_react_agent(&agent_id);
    if agent_arc.is_none() {
        log::error!("Agent {} not found in registry", agent_id);
        return;
    }

    let config_result: Result<ReActAgentConfig, _> = serde_json::from_str(&config_str);
    match config_result {
        Ok(config) => {
            let agent_arc = agent_arc.unwrap();
            let mut agent = agent_arc.blocking_lock();
            agent.configure(config);
        }
        Err(e) => {
            log::error!("Failed to parse config JSON: {}", e);
        }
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

    let agent_arc = get_react_agent(&agent_id);
    if agent_arc.is_none() {
        return jni_error_json(&mut env, &format!("Agent {} not found", agent_id), 120100);
    }

    let inputs_value: serde_json::Value = serde_json::from_str(&inputs_str)
        .unwrap_or(serde_json::Value::Object(serde_json::Map::new()));
    let query = inputs_value
        .get("query")
        .and_then(|q| q.as_str())
        .unwrap_or("")
        .to_string();

    let result = crate::TOKIO_RUNTIME.block_on(async {
        let agent_arc = agent_arc.unwrap();
        let mut agent = agent_arc.lock().await;

        let mut session = create_agent_session(conv_id_str.as_deref(), Some(&agent_id));
        agent.react_loop_invoke(&mut session, &query).await
    });

    jni_result_or_error(&mut env, result)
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

    let agent_arc = get_react_agent(&agent_id);
    if agent_arc.is_none() {
        return jni_error_json(&mut env, &format!("Agent {} not found", agent_id), 120100);
    }

    let inputs_value: serde_json::Value = serde_json::from_str(&inputs_str)
        .unwrap_or(serde_json::Value::Object(serde_json::Map::new()));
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

        let agent_task = tokio::spawn(async move {
            let mut agent = agent_arc_clone.lock().await;
            let _ = agent.react_loop_stream(&mut session, &query_clone).await;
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

    jni_result_or_error(&mut env, result)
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

    let agent_arc = get_react_agent(&agent_id);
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

    let inputs_value: serde_json::Value = serde_json::from_str(&inputs_str)
        .unwrap_or(serde_json::Value::Object(serde_json::Map::new()));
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

        // Run the ReAct loop on a worker task; it writes OutputSchema chunks
        // into the session's stream channel as they arrive (LLM tokens, tool
        // calls/results, reasoning, usage, final answer).
        let agent_task = tokio::spawn(async move {
            let mut agent = agent_arc_clone.lock().await;
            let _ = agent.react_loop_stream(&mut session, &query_clone).await;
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

    jni_result_or_error(&mut env, result)
}

#[no_mangle]
pub extern "system" fn native_get_card(mut env: JNIEnv, obj: JObject) -> jstring {
    let agent_id = get_agent_id_from_obj(&mut env, &obj);
    let agent_arc = get_react_agent(&agent_id);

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
/// where `eventOrdinal` is `AgentCallbackEvent.ordinal()` (0=BEFORE_INVOKE,
/// ..., 7=BEFORE_TOOL_CALL, 8=AFTER_TOOL_CALL, 9=ON_TOOL_EXCEPTION per the
/// Java enum order). We wrap the callback in a `JniCallbackRail` bound to
/// the matching Rust `AgentCallbackEvent` and call `register_rail`.
#[no_mangle]
pub extern "system" fn native_register_callback(
    mut env: JNIEnv,
    obj: JObject,
    event_ordinal: jint,
    callback: JObject,
    priority: jint,
) -> jlong {
    use openjiuwen_core::agents::rail::AgentCallbackEvent;

    let agent_id = get_agent_id_from_obj(&mut env, &obj);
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

    let agent_arc = get_react_agent(&agent_id);
    if agent_arc.is_none() {
        log::warn!("registerCallback: agent {} not found in registry", agent_id);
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
        as *const dyn openjiuwen_core::agents::rail::AgentRail
        as *const ()) as usize;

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
pub extern "system" fn native_unregister_callback(
    mut env: JNIEnv,
    obj: JObject,
    key: jlong,
) {
    if key <= 0 {
        return;
    }
    let agent_id = get_agent_id_from_obj(&mut env, &obj);
    let agent_arc = match get_react_agent(&agent_id) {
        Some(arc) => arc,
        None => {
            log::warn!("unregisterCallback: agent {} not found in registry", agent_id);
            return;
        }
    };
    let _ = crate::TOKIO_RUNTIME.block_on(async {
        let mut agent = agent_arc.lock().await;
        agent.unregister_rail_by_key(key as usize).await
    });
}

#[no_mangle]
pub extern "system" fn native_destroy(mut env: JNIEnv, obj: JObject) {
    let agent_id = get_agent_id_from_obj(&mut env, &obj);
    remove_react_agent(&agent_id);
}

#[no_mangle]
pub extern "system" fn native_add_tool(
    mut env: JNIEnv,
    obj: JObject,
    tool_card_json: JString,
) -> jstring {
    let agent_id = get_agent_id_from_obj(&mut env, &obj);
    let tc_str = extract_jstring(&mut env, tool_card_json);

    let agent_arc = get_react_agent(&agent_id);
    if agent_arc.is_none() {
        return jni_error_json(&mut env, &format!("Agent {} not found", agent_id), 120100);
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
pub extern "system" fn native_remove_tool(
    mut env: JNIEnv,
    obj: JObject,
    tool_name: JString,
) {
    let agent_id = get_agent_id_from_obj(&mut env, &obj);
    let name = extract_jstring(&mut env, tool_name);
    let agent_arc = match get_react_agent(&agent_id) {
        Some(arc) => arc,
        None => {
            log::warn!("removeTool: agent {} not found in registry", agent_id);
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
    let agent_id = get_agent_id_from_obj(&mut env, &obj);
    let tc_str = extract_jstring(&mut env, tool_card_json);

    let agent_arc = get_react_agent(&agent_id);
    if agent_arc.is_none() {
        return jni_error_json(&mut env, &format!("Agent {} not found", agent_id), 120100);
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
