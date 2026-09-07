//! JNI bridge for the Rust LLM `Model` (step 3d-1).
//!
//! Exposes `com/openjiuwen/jni/JniModelClient` native methods that build a
//! Rust `Model` (which resolves the provider's `BaseModelClient` via the
//! `FACTORIES` registry) and run `invoke` / `stream` on the tokio runtime.
//! All arguments cross the JNI boundary as JSON; results return as JSON.
//!
//! This is the LLM-behavior sink: the Java `Model` wrapper (10-arg
//! `invoke`/`stream`) delegates here, so the actual HTTP call + streaming +
//! chunk merge run in Rust, matching "核心功能都用rust来实现".

use std::collections::HashMap;
use std::sync::{Arc, Mutex};

use jni::objects::{JClass, JString};
use jni::sys::{jboolean, jint, jstring};
use jni::JNIEnv;

use openjiuwen_core::common::exception::BaseError;
use openjiuwen_core::foundation::llm::chunk::AssistantMessageChunk;
use openjiuwen_core::foundation::llm::message::BaseMessage;
use openjiuwen_core::foundation::llm::model::Model;
use openjiuwen_core::foundation::llm::model_call_id_context;
use openjiuwen_core::foundation::llm::model_request_config::{
    ModelClientConfig, ModelRequestConfig,
};
use openjiuwen_core::foundation::tool::tool_info::ToolInfo;

use crate::helpers::*;

const CLASS_PATH: &str = "com/openjiuwen/jni/JniModelClient";

// ---------------------------------------------------------------------------
// Handle registry — process-global map of Rust `Model` instances keyed by a
// synthetic string id (mirrors JniControllerAgent/JniReActAgent pattern).
// ---------------------------------------------------------------------------

lazy_static::lazy_static! {
    static ref MODEL_REGISTRY: Arc<Mutex<HashMap<String, Arc<Model>>>> =
        Arc::new(Mutex::new(HashMap::new()));
    static ref NEXT_ID: Arc<Mutex<u64>> = Arc::new(Mutex::new(0));
}

fn register_model(model: Model) -> String {
    let mut id_counter = NEXT_ID.lock().unwrap();
    *id_counter += 1;
    let id = format!("model_{}", *id_counter);
    let mut registry = MODEL_REGISTRY.lock().unwrap();
    registry.insert(id.clone(), Arc::new(model));
    id
}

fn get_model(id: &str) -> Option<Arc<Model>> {
    let registry = MODEL_REGISTRY.lock().unwrap();
    registry.get(id).cloned()
}

fn remove_model(id: &str) -> bool {
    let mut registry = MODEL_REGISTRY.lock().unwrap();
    registry.remove(id).is_some()
}

/// Register JniModelClient native methods — called from JNI_OnLoad.
pub fn register_model_methods(env: &mut JNIEnv) {
    let methods = [
        jni::NativeMethod {
            name: jni::strings::JNIString::from("nativeCreate"),
            sig: jni::strings::JNIString::from(
                "(Ljava/lang/String;Ljava/lang/String;)Ljava/lang/String;",
            ),
            fn_ptr: model_native_create as *mut std::ffi::c_void,
        },
        jni::NativeMethod {
            name: jni::strings::JNIString::from("nativeInvoke"),
            sig: jni::strings::JNIString::from(
                "(Ljava/lang/String;Ljava/lang/String;Ljava/lang/String;Ljava/lang/String;Ljava/lang/String;)Ljava/lang/String;",
            ),
            fn_ptr: model_native_invoke as *mut std::ffi::c_void,
        },
        jni::NativeMethod {
            name: jni::strings::JNIString::from("nativeStream"),
            sig: jni::strings::JNIString::from(
                "(Ljava/lang/String;Ljava/lang/String;Ljava/lang/String;Ljava/lang/String;Ljava/lang/String;)Ljava/lang/String;",
            ),
            fn_ptr: model_native_stream as *mut std::ffi::c_void,
        },
        jni::NativeMethod {
            name: jni::strings::JNIString::from("nativeGenerateImage"),
            sig: jni::strings::JNIString::from(
                "(Ljava/lang/String;Ljava/lang/String;Ljava/lang/String;Ljava/lang/String;Ljava/lang/String;IZZI)Ljava/lang/String;",
            ),
            fn_ptr: model_native_generate_image as *mut std::ffi::c_void,
        },
        jni::NativeMethod {
            name: jni::strings::JNIString::from("nativeGenerateSpeech"),
            sig: jni::strings::JNIString::from(
                "(Ljava/lang/String;Ljava/lang/String;Ljava/lang/String;Ljava/lang/String;Ljava/lang/String;)Ljava/lang/String;",
            ),
            fn_ptr: model_native_generate_speech as *mut std::ffi::c_void,
        },
        jni::NativeMethod {
            name: jni::strings::JNIString::from("nativeGenerateVideo"),
            sig: jni::strings::JNIString::from(
                "(Ljava/lang/String;Ljava/lang/String;Ljava/lang/String;Ljava/lang/String;Ljava/lang/String;Ljava/lang/String;Ljava/lang/String;IZZLjava/lang/String;I)Ljava/lang/String;",
            ),
            fn_ptr: model_native_generate_video as *mut std::ffi::c_void,
        },
        jni::NativeMethod {
            name: jni::strings::JNIString::from("nativeDestroy"),
            sig: jni::strings::JNIString::from("(Ljava/lang/String;)V"),
            fn_ptr: model_native_destroy as *mut std::ffi::c_void,
        },
    ];

    env.register_native_methods(CLASS_PATH, &methods)
        .unwrap_or_else(|e| log::error!("Failed to register JniModelClient native methods: {}", e));
}

#[no_mangle]
pub extern "system" fn model_native_create(
    mut env: JNIEnv,
    _class: JClass,
    client_config_json: JString,
    request_config_json: JString,
) -> jstring {
    let client_json_str = extract_jstring(&mut env, client_config_json);
    let request_json_str = extract_jstring(&mut env, request_config_json);

    let result: Result<String, BaseError> = (|| {
        let client_config: ModelClientConfig =
            serde_json::from_str(&client_json_str).map_err(|e| {
                openjiuwen_core::common::exception::build_error(
                    openjiuwen_core::common::exception::StatusCode::ModelServiceConfigError,
                    format!("nativeCreate: invalid client_config json: {}", e),
                )
            })?;
        // request_config is optional — fall back to default if empty.
        let request_config: ModelRequestConfig = if request_json_str.is_empty() {
            ModelRequestConfig::default()
        } else {
            serde_json::from_str(&request_json_str).map_err(|e| {
                openjiuwen_core::common::exception::build_error(
                    openjiuwen_core::common::exception::StatusCode::ModelServiceConfigError,
                    format!("nativeCreate: invalid request_config json: {}", e),
                )
            })?
        };
        let model = Model::new(client_config, Some(request_config))?;
        Ok(register_model(model))
    })();

    match result {
        Ok(id) => jni_ok_json(&mut env, &serde_json::json!({ "handle": id })),
        Err(e) => jni_result_or_error(&mut env, Err(e)),
    }
}

#[no_mangle]
pub extern "system" fn model_native_invoke(
    mut env: JNIEnv,
    _class: JClass,
    handle: JString,
    messages_json: JString,
    tools_json: JString,
    model_name: JString,
    override_config_json: JString,
) -> jstring {
    let handle_str = extract_jstring(&mut env, handle);
    let messages_str = extract_jstring(&mut env, messages_json);
    let tools_str = extract_jstring(&mut env, tools_json);
    let model_name_str = extract_jstring(&mut env, model_name);
    let override_str = extract_jstring(&mut env, override_config_json);

    let model = match get_model(&handle_str) {
        Some(m) => m,
        None => {
            return jni_error_json(
                &mut env,
                &format!("JniModelClient: handle not found: {}", handle_str),
                120100,
            );
        }
    };

    let result: Result<serde_json::Value, BaseError> = (|| {
        let messages: Vec<BaseMessage> = serde_json::from_str(&messages_str).map_err(|e| {
            openjiuwen_core::common::exception::build_error(
                openjiuwen_core::common::exception::StatusCode::ModelServiceConfigError,
                format!("nativeInvoke: invalid messages json: {}", e),
            )
        })?;
        let tools: Option<Vec<ToolInfo>> = if tools_str.is_empty() {
            None
        } else {
            let parsed: Vec<ToolInfo> = serde_json::from_str(&tools_str).map_err(|e| {
                openjiuwen_core::common::exception::build_error(
                    openjiuwen_core::common::exception::StatusCode::ModelServiceConfigError,
                    format!("nativeInvoke: invalid tools json: {}", e),
                )
            })?;
            Some(parsed)
        };
        // Per-call override config (Java Model.invoke packs temperature/top_p/
        // max_tokens/stop/model_name into this when any arg was non-null).
        let override_config: Option<ModelRequestConfig> = if override_str.is_empty() {
            None
        } else {
            Some(serde_json::from_str(&override_str).map_err(|e| {
                openjiuwen_core::common::exception::build_error(
                    openjiuwen_core::common::exception::StatusCode::ModelServiceConfigError,
                    format!("nativeInvoke: invalid override_config json: {}", e),
                )
            })?)
        };
        // If the override carries a model_name, it wins; else fall back to the
        // explicit model arg, else the build-time config default.
        let model_name_arg = if let Some(ref oc) = override_config {
            if !oc.model_name.is_empty() {
                oc.model_name.clone()
            } else if !model_name_str.is_empty() {
                model_name_str
            } else {
                model.model_name().to_string()
            }
        } else if !model_name_str.is_empty() {
            model_name_str
        } else {
            model.model_name().to_string()
        };

        let outcome = crate::TOKIO_RUNTIME.block_on(async {
            model
                .invoke_with_config(
                    &model_name_arg,
                    &messages,
                    tools.as_deref(),
                    override_config.as_ref(),
                )
                .await
        });
        outcome.map(serde_json::to_value).and_then(|v| {
            v.map_err(|e| {
                openjiuwen_core::common::exception::build_error(
                    openjiuwen_core::common::exception::StatusCode::ModelServiceConfigError,
                    format!("nativeInvoke: serialize result failed: {}", e),
                )
            })
        })
    })();

    jni_result_or_error(&mut env, result)
}

#[no_mangle]
pub extern "system" fn model_native_stream(
    mut env: JNIEnv,
    _class: JClass,
    handle: JString,
    messages_json: JString,
    tools_json: JString,
    model_name: JString,
    override_config_json: JString,
) -> jstring {
    let handle_str = extract_jstring(&mut env, handle);
    let messages_str = extract_jstring(&mut env, messages_json);
    let tools_str = extract_jstring(&mut env, tools_json);
    let model_name_str = extract_jstring(&mut env, model_name);
    let override_str = extract_jstring(&mut env, override_config_json);

    let model = match get_model(&handle_str) {
        Some(m) => m,
        None => {
            return jni_error_json(
                &mut env,
                &format!("JniModelClient: handle not found: {}", handle_str),
                120100,
            );
        }
    };

    let result: Result<serde_json::Value, BaseError> = (|| {
        let messages: Vec<BaseMessage> = serde_json::from_str(&messages_str).map_err(|e| {
            openjiuwen_core::common::exception::build_error(
                openjiuwen_core::common::exception::StatusCode::ModelServiceConfigError,
                format!("nativeStream: invalid messages json: {}", e),
            )
        })?;
        let tools: Option<Vec<ToolInfo>> = if tools_str.is_empty() {
            None
        } else {
            let parsed: Vec<ToolInfo> = serde_json::from_str(&tools_str).map_err(|e| {
                openjiuwen_core::common::exception::build_error(
                    openjiuwen_core::common::exception::StatusCode::ModelServiceConfigError,
                    format!("nativeStream: invalid tools json: {}", e),
                )
            })?;
            Some(parsed)
        };
        let override_config: Option<ModelRequestConfig> = if override_str.is_empty() {
            None
        } else {
            Some(serde_json::from_str(&override_str).map_err(|e| {
                openjiuwen_core::common::exception::build_error(
                    openjiuwen_core::common::exception::StatusCode::ModelServiceConfigError,
                    format!("nativeStream: invalid override_config json: {}", e),
                )
            })?)
        };
        let model_name_arg = if let Some(ref oc) = override_config {
            if !oc.model_name.is_empty() {
                oc.model_name.clone()
            } else if !model_name_str.is_empty() {
                model_name_str
            } else {
                model.model_name().to_string()
            }
        } else if !model_name_str.is_empty() {
            model_name_str
        } else {
            model.model_name().to_string()
        };

        // block_on: pull all chunks (JSON array). True streaming via JniStreamCallback
        // is a follow-up (step 3d-2 reuses the react_agent callback bridge); for the
        // sink verification, collecting is sufficient.
        let outcome = crate::TOKIO_RUNTIME.block_on(async {
            let stream = model.stream_with_config(
                &model_name_arg,
                &messages,
                tools.as_deref(),
                override_config.as_ref(),
            );
            use futures::StreamExt;
            let mut chunks: Vec<AssistantMessageChunk> = Vec::new();
            let mut s = stream;
            while let Some(item) = s.next().await {
                match item {
                    Ok(c) => chunks.push(c),
                    Err(e) => return Err(e),
                }
            }
            Ok(chunks)
        });
        outcome
            .map(|chunks| serde_json::to_value(&chunks).unwrap_or(serde_json::Value::Array(vec![])))
    })();

    jni_result_or_error(&mut env, result)
}

#[no_mangle]
pub extern "system" fn model_native_destroy(mut env: JNIEnv, _class: JClass, handle: JString) {
    let handle_str = extract_jstring(&mut env, handle);
    remove_model(&handle_str);
}

// ---------------------------------------------------------------------------
// Image / Speech / Video generation (step 1.1d). These delegate to the Rust
// `Model.generate_image/speech/video`, which in turn hit the underlying
// `BaseModelClient` trait method. The default trait impl returns
// `ModelCallFailed` until a provider wires a real generation endpoint - the
// Java side surfaces that as a regular error (replacing the prior
// `UnsupportedOperationException` stub).
// ---------------------------------------------------------------------------

#[no_mangle]
pub extern "system" fn model_native_generate_image(
    mut env: JNIEnv,
    _class: JClass,
    handle: JString,
    messages_json: JString,
    model_name: JString,
    size: JString,
    negative_prompt: JString,
    n: jint,
    prompt_extend: jboolean,
    watermark: jboolean,
    seed: jint,
) -> jstring {
    let handle_str = extract_jstring(&mut env, handle);
    let messages_str = extract_jstring(&mut env, messages_json);
    let model_name_str = extract_jstring(&mut env, model_name);
    let size_str = extract_jstring(&mut env, size);
    let negative_prompt_str = extract_jstring(&mut env, negative_prompt);

    let model = match get_model(&handle_str) {
        Some(m) => m,
        None => {
            return jni_error_json(
                &mut env,
                &format!("JniModelClient: handle not found: {}", handle_str),
                120100,
            );
        }
    };

    let result: Result<serde_json::Value, BaseError> = (|| {
        let messages: Vec<BaseMessage> = serde_json::from_str(&messages_str).map_err(|e| {
            openjiuwen_core::common::exception::build_error(
                openjiuwen_core::common::exception::StatusCode::ModelServiceConfigError,
                format!("nativeGenerateImage: invalid messages json: {}", e),
            )
        })?;
        let model_name_arg = if model_name_str.is_empty() {
            model.model_name().to_string()
        } else {
            model_name_str
        };
        let outcome = crate::TOKIO_RUNTIME.block_on(async {
            model
                .generate_image(
                    &model_name_arg,
                    &messages,
                    &size_str,
                    &negative_prompt_str,
                    n as u32,
                    prompt_extend != 0,
                    watermark != 0,
                    seed as u32,
                )
                .await
        });
        outcome.map(serde_json::to_value).and_then(|v| {
            v.map_err(|e| {
                openjiuwen_core::common::exception::build_error(
                    openjiuwen_core::common::exception::StatusCode::ModelServiceConfigError,
                    format!("nativeGenerateImage: serialize result failed: {}", e),
                )
            })
        })
    })();

    jni_result_or_error(&mut env, result)
}

#[no_mangle]
pub extern "system" fn model_native_generate_speech(
    mut env: JNIEnv,
    _class: JClass,
    handle: JString,
    messages_json: JString,
    model_name: JString,
    voice: JString,
    language_type: JString,
) -> jstring {
    let handle_str = extract_jstring(&mut env, handle);
    let messages_str = extract_jstring(&mut env, messages_json);
    let model_name_str = extract_jstring(&mut env, model_name);
    let voice_str = extract_jstring(&mut env, voice);
    let language_type_str = extract_jstring(&mut env, language_type);

    let model = match get_model(&handle_str) {
        Some(m) => m,
        None => {
            return jni_error_json(
                &mut env,
                &format!("JniModelClient: handle not found: {}", handle_str),
                120100,
            );
        }
    };

    let result: Result<serde_json::Value, BaseError> = (|| {
        let messages: Vec<BaseMessage> = serde_json::from_str(&messages_str).map_err(|e| {
            openjiuwen_core::common::exception::build_error(
                openjiuwen_core::common::exception::StatusCode::ModelServiceConfigError,
                format!("nativeGenerateSpeech: invalid messages json: {}", e),
            )
        })?;
        let model_name_arg = if model_name_str.is_empty() {
            model.model_name().to_string()
        } else {
            model_name_str
        };
        let outcome = crate::TOKIO_RUNTIME.block_on(async {
            model
                .generate_speech(&model_name_arg, &messages, &voice_str, &language_type_str)
                .await
        });
        outcome.map(serde_json::to_value).and_then(|v| {
            v.map_err(|e| {
                openjiuwen_core::common::exception::build_error(
                    openjiuwen_core::common::exception::StatusCode::ModelServiceConfigError,
                    format!("nativeGenerateSpeech: serialize result failed: {}", e),
                )
            })
        })
    })();

    jni_result_or_error(&mut env, result)
}

#[no_mangle]
pub extern "system" fn model_native_generate_video(
    mut env: JNIEnv,
    _class: JClass,
    handle: JString,
    messages_json: JString,
    img_url: JString,
    audio_url: JString,
    model_name: JString,
    size: JString,
    resolution: JString,
    duration: jint,
    prompt_extend: jboolean,
    watermark: jboolean,
    negative_prompt: JString,
    seed: jint,
) -> jstring {
    let handle_str = extract_jstring(&mut env, handle);
    let messages_str = extract_jstring(&mut env, messages_json);
    let img_url_str = extract_jstring(&mut env, img_url);
    let audio_url_str = extract_jstring(&mut env, audio_url);
    let model_name_str = extract_jstring(&mut env, model_name);
    let size_str = extract_jstring(&mut env, size);
    let resolution_str = extract_jstring(&mut env, resolution);
    let negative_prompt_str = extract_jstring(&mut env, negative_prompt);

    let model = match get_model(&handle_str) {
        Some(m) => m,
        None => {
            return jni_error_json(
                &mut env,
                &format!("JniModelClient: handle not found: {}", handle_str),
                120100,
            );
        }
    };

    let result: Result<serde_json::Value, BaseError> = (|| {
        let messages: Vec<BaseMessage> = serde_json::from_str(&messages_str).map_err(|e| {
            openjiuwen_core::common::exception::build_error(
                openjiuwen_core::common::exception::StatusCode::ModelServiceConfigError,
                format!("nativeGenerateVideo: invalid messages json: {}", e),
            )
        })?;
        let model_name_arg = if model_name_str.is_empty() {
            model.model_name().to_string()
        } else {
            model_name_str
        };
        let seed_opt = if seed < 0 { None } else { Some(seed as u32) };
        let outcome = crate::TOKIO_RUNTIME.block_on(async {
            model
                .generate_video(
                    &model_name_arg,
                    &messages,
                    &img_url_str,
                    &audio_url_str,
                    &size_str,
                    &resolution_str,
                    duration as u32,
                    prompt_extend != 0,
                    watermark != 0,
                    &negative_prompt_str,
                    seed_opt,
                )
                .await
        });
        outcome.map(serde_json::to_value).and_then(|v| {
            v.map_err(|e| {
                openjiuwen_core::common::exception::build_error(
                    openjiuwen_core::common::exception::StatusCode::ModelServiceConfigError,
                    format!("nativeGenerateVideo: serialize result failed: {}", e),
                )
            })
        })
    })();

    jni_result_or_error(&mut env, result)
}

// ---------------------------------------------------------------------------
// ModelCallIdContext (step 1.1d) - thread-scoped id for one chat-model
// invocation. The Java `ModelCallIdContext` becomes a thin native shell; the
// ThreadLocal state lives in the Rust `model_call_id_context` module (thread_local!).
// JNI native methods execute on the calling Java thread, so the rust
// thread_local and the java ThreadLocal occupy the same thread.
// ---------------------------------------------------------------------------

const MODEL_CALL_ID_CLASS_PATH: &str = "com/openjiuwen/core/foundation/llm/ModelCallIdContext";

/// Register ModelCallIdContext native methods - called from JNI_OnLoad.
pub fn register_model_call_id_methods(env: &mut JNIEnv) {
    let methods = [
        jni::NativeMethod {
            name: jni::strings::JNIString::from("nativeSetModelCallId"),
            sig: jni::strings::JNIString::from("(Ljava/lang/String;)V"),
            fn_ptr: model_call_id_native_set as *mut std::ffi::c_void,
        },
        jni::NativeMethod {
            name: jni::strings::JNIString::from("nativeGetModelCallId"),
            sig: jni::strings::JNIString::from("()Ljava/lang/String;"),
            fn_ptr: model_call_id_native_get as *mut std::ffi::c_void,
        },
        jni::NativeMethod {
            name: jni::strings::JNIString::from("nativeClearModelCallId"),
            sig: jni::strings::JNIString::from("()V"),
            fn_ptr: model_call_id_native_clear as *mut std::ffi::c_void,
        },
    ];

    env.register_native_methods(MODEL_CALL_ID_CLASS_PATH, &methods)
        .unwrap_or_else(|e| {
            log::error!(
                "Failed to register ModelCallIdContext native methods: {}",
                e
            )
        });
}

#[no_mangle]
pub extern "system" fn model_call_id_native_set(
    mut env: JNIEnv,
    _class: JClass,
    model_call_id: JString,
) {
    let id = extract_jstring(&mut env, model_call_id);
    model_call_id_context::set(&id);
}

#[no_mangle]
pub extern "system" fn model_call_id_native_get(mut env: JNIEnv, _class: JClass) -> jstring {
    let id = model_call_id_context::get();
    new_jstring(&mut env, &id)
}

#[no_mangle]
pub extern "system" fn model_call_id_native_clear(_env: JNIEnv, _class: JClass) {
    model_call_id_context::clear();
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn model_registry_roundtrip() {
        // We can't build a real Model without a valid provider config, so test
        // the registry plumbing with a stub handle.
        let id = NEXT_ID.lock().unwrap();
        let start = *id;
        drop(id);

        // register_model requires a Model; just exercise get/remove on a fake id.
        assert!(get_model("nonexistent_step3d1").is_none());
        assert!(!remove_model("nonexistent_step3d1"));
        let _ = start; // suppress unused
    }
}
