//! Android 与本地 JVM 的双工智能体接入。Java 实例持有独立句柄，允许复用卡片 ID。
use crate::helpers::{
    extract_jstring, extract_optional_jstring, get_field_string, jni_error_json, jni_ok_json,
    jni_result_or_error, new_jstring,
};
use jni::objects::{JObject, JString};
use jni::sys::{jboolean, jlong, jstring, JNI_FALSE};
use jni::JNIEnv;
use openjiuwen_core::{
    agents::{AgentCard, ReActConfig},
    common::exception::{build_error, BaseError, StatusCode},
    controller::ControllerOutputConverter,
    duplexagent::{react::ReactRuntimeConfig, DuplexReActAgent, StreamFrame},
    session::create_agent_session,
    tools::ToolCard,
};
use serde::Deserialize;
use serde_json::Value;
use std::{
    collections::HashMap,
    sync::{Arc, Mutex, OnceLock},
};

fn instances() -> &'static Mutex<HashMap<String, Arc<DuplexReActAgent>>> {
    static REGISTRY: OnceLock<Mutex<HashMap<String, Arc<DuplexReActAgent>>>> = OnceLock::new();
    REGISTRY.get_or_init(Default::default)
}

pub(crate) fn get_duplex_react_agent(handle: &str) -> Option<Arc<DuplexReActAgent>> {
    instances()
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .get(handle)
        .cloned()
}
#[derive(Deserialize)]
struct Config {
    react_config: ReActConfig,
    #[serde(default)]
    system_prompt: String,
    #[serde(default)]
    llm_streaming: bool,
    #[serde(default)]
    enable_session_checkpoint: bool,
}
const CLASS_PATH: &str = "com/openjiuwen/jni/JniDuplexReActAgent";

/// 注册端侧会用到的构造、工具和调用方法。
pub fn register_duplex_react_agent_methods(env: &mut JNIEnv) {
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
            name: jni::strings::JNIString::from("addTool"),
            // (toolCardJson) -> ok/error json string
            sig: jni::strings::JNIString::from("(Ljava/lang/String;)Ljava/lang/String;"),
            fn_ptr: duplex_native_add_tool as *mut std::ffi::c_void,
        },
        jni::NativeMethod {
            name: jni::strings::JNIString::from("configureWindow"),
            sig: jni::strings::JNIString::from("(JJZ)V"),
            fn_ptr: duplex_configure_window as *mut std::ffi::c_void,
        },
        jni::NativeMethod {
            name: jni::strings::JNIString::from("releaseSession"),
            sig: jni::strings::JNIString::from("(Ljava/lang/String;)V"),
            fn_ptr: duplex_native_release_session as *mut std::ffi::c_void,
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

fn duplex_get_agent_id_from_obj(env: &mut JNIEnv, obj: &JObject) -> String {
    get_field_string(env, obj, "agentId")
}
#[no_mangle]
extern "system" fn duplex_native_create(
    mut env: JNIEnv,
    _obj: JObject,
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

    let parsed = serde_json::from_str::<Config>(&config_str);
    let config = match parsed {
        Ok(config) if !id_str.trim().is_empty() => config,
        _ => {
            let _ = env.throw_new(
                "java/lang/IllegalArgumentException",
                "invalid duplex card or model config",
            );
            return std::ptr::null_mut();
        }
    };
    let runtime = ReactRuntimeConfig::new(config.react_config, config.system_prompt)
        .with_streaming(config.llm_streaming)
        .with_session_checkpoint(config.enable_session_checkpoint);
    match crate::TOKIO_RUNTIME.block_on(DuplexReActAgent::new(card, runtime)) {
        Ok(agent) => {
            let key = uuid::Uuid::new_v4().to_string();
            let handle = new_jstring(&mut env, &key);
            if !handle.is_null() {
                instances()
                    .lock()
                    .unwrap_or_else(|e| e.into_inner())
                    .insert(key, agent);
            }
            handle
        }
        Err(error) => {
            let _ = env.throw_new("java/lang/IllegalStateException", error.message());
            std::ptr::null_mut()
        }
    }
}

fn request(
    env: &mut JNIEnv,
    obj: JObject,
    inputs: JString,
    conversation: JString,
    streaming: bool,
) -> jstring {
    let key = duplex_get_agent_id_from_obj(env, &obj);
    let Some(agent) = get_duplex_react_agent(&key) else {
        return jni_error_json(env, "duplex agent is closed", 120100);
    };
    let Ok(value) = serde_json::from_str::<Value>(&extract_jstring(env, inputs)) else {
        return jni_error_json(env, "invalid input JSON", 120101);
    };
    let id = extract_optional_jstring(env, conversation);
    let result: Result<Value, BaseError> = crate::TOKIO_RUNTIME.block_on(async {
        let session = create_agent_session(id.as_deref(), Some(agent.card().id()));
        if !streaming {
            let answer = agent.invoke_controller(value, &session).await?;
            return Ok(ControllerOutputConverter::to_invoke_result(Some(&answer)));
        }
        let mut stream = agent.stream_via_controller(value, &session, None).await?;
        let mut frames = Vec::new();
        while let Some(frame) = stream.next_frame().await? {
            let value = match frame {
                StreamFrame::Chunk(chunk) => serde_json::to_value(chunk),
                StreamFrame::Raw(schema) => serde_json::to_value(schema),
            }
            .map_err(|e| build_error(StatusCode::AgentControllerRuntimeError, e.to_string()))?;
            frames.push(value);
        }
        Ok(Value::Array(frames))
    });
    jni_result_or_error(env, result)
}
#[no_mangle]
extern "system" fn duplex_native_invoke(
    mut env: JNIEnv,
    obj: JObject,
    inputs_json: JString,
    conversation_id: JString,
) -> jstring {
    request(&mut env, obj, inputs_json, conversation_id, false)
}
#[no_mangle]
extern "system" fn duplex_native_stream(
    mut env: JNIEnv,
    obj: JObject,
    inputs_json: JString,
    conversation_id: JString,
) -> jstring {
    request(&mut env, obj, inputs_json, conversation_id, true)
}
#[no_mangle]
extern "system" fn duplex_native_add_tool(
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

    let Ok(tc_value) = serde_json::from_str::<Value>(&tc_str) else {
        return jni_error_json(&mut env, "invalid tool card", 120101);
    };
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

extern "system" fn duplex_configure_window(
    mut env: JNIEnv,
    obj: JObject,
    wait: jlong,
    extend: jlong,
    timeout_settle: jboolean,
) {
    if wait < 0 || extend < 0 {
        let _ = env.throw_new(
            "java/lang/IllegalArgumentException",
            "Negative merge window",
        );
        return;
    }
    let handle = duplex_get_agent_id_from_obj(&mut env, &obj);
    let Some(agent) = get_duplex_react_agent(&handle) else {
        let _ = env.throw_new("java/lang/IllegalStateException", "Duplex agent is closed");
        return;
    };
    let _guard = crate::TOKIO_RUNTIME.enter();
    if let Err(error) = agent.configure_window_with_progress(
        wait as u64,
        extend as u64,
        timeout_settle != JNI_FALSE,
    ) {
        let _ = env.throw_new("java/lang/IllegalArgumentException", error.message());
    }
}

extern "system" fn duplex_native_release_session(mut env: JNIEnv, obj: JObject, id: JString) {
    let handle = duplex_get_agent_id_from_obj(&mut env, &obj);
    let session_id = extract_jstring(&mut env, id);
    let Some(agent) = get_duplex_react_agent(&handle) else {
        let _ = env.throw_new("java/lang/IllegalStateException", "duplex agent is closed");
        return;
    };
    if let Err(error) = crate::TOKIO_RUNTIME.block_on(agent.try_release_session(&session_id)) {
        let _ = env.throw_new("java/lang/IllegalStateException", error.message());
    }
}

#[no_mangle]
extern "system" fn duplex_native_destroy(mut env: JNIEnv, obj: JObject) {
    let agent_id = duplex_get_agent_id_from_obj(&mut env, &obj);

    let removed = instances()
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .remove(&agent_id);
    if let Some(agent) = removed {
        crate::TOKIO_RUNTIME.block_on(agent.stop());
    }
}
