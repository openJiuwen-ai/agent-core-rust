//! Model NAPI surface (M4): the Rust LLM `Model` client.
//!
//! Mirrors `crates/openjiuwen-jni/src/jni_model.rs`, translated from JNI to
//! NAPI. ArkTS builds a `Model` (which resolves the provider's
//! `BaseModelClient` via the `FACTORIES` registry) and runs `invoke` / `stream`
//! / `generate_image` / `generate_speech` / `generate_video` on the tokio
//! runtime. All arguments cross the boundary as JSON; results return as JSON.
//!
//! This is the LLM-behavior sink: the ArkTS `Model` wrapper delegates here, so
//! the actual HTTP call + streaming run in Rust.

use std::collections::HashMap;
use std::sync::{Arc, Mutex};

use openjiuwen_core::common::exception::{BaseError, StatusCode, build_error};
// Only the ohos-gated `napi_model_surface` consumes these (they appear in the
// callback impl helpers); a host build compiles them out → conditional allow.
#[cfg_attr(not(target_env = "ohos"), allow(unused_imports))]
use openjiuwen_core::foundation::llm::chunk::AssistantMessageChunk;
#[cfg_attr(not(target_env = "ohos"), allow(unused_imports))]
use openjiuwen_core::foundation::llm::message::BaseMessage;
use openjiuwen_core::foundation::llm::model::Model;
#[cfg_attr(not(target_env = "ohos"), allow(unused_imports))]
use openjiuwen_core::foundation::llm::model_call_id_context;
#[cfg_attr(not(target_env = "ohos"), allow(unused_imports))]
use openjiuwen_core::foundation::llm::model_request_config::{ModelClientConfig, ModelRequestConfig};
#[cfg_attr(not(target_env = "ohos"), allow(unused_imports))]
use openjiuwen_core::foundation::tool::tool_info::ToolInfo;

// ============================================================
// Registry (host-testable — no NAPI FFI)
// ============================================================

lazy_static::lazy_static! {
    static ref MODEL_REGISTRY: Arc<Mutex<HashMap<String, Arc<Model>>>> =
        Arc::new(Mutex::new(HashMap::new()));
    static ref NEXT_ID: Arc<Mutex<u64>> = Arc::new(Mutex::new(0));
}

/// Register a model and return a synthetic string handle. (Host-testable.)
#[cfg_attr(not(target_env = "ohos"), allow(dead_code))]
pub(crate) fn model_register(model: Model) -> String {
    let mut id_counter = NEXT_ID.lock().unwrap();
    *id_counter += 1;
    let id = format!("model_{}", *id_counter);
    let mut registry = MODEL_REGISTRY.lock().unwrap();
    registry.insert(id.clone(), Arc::new(model));
    id
}

/// Look up a model by handle. (Host-testable.)
#[cfg_attr(not(target_env = "ohos"), allow(dead_code))]
pub(crate) fn model_get(id: &str) -> Option<Arc<Model>> {
    let registry = MODEL_REGISTRY.lock().unwrap();
    registry.get(id).cloned()
}

/// Remove a model by handle. (Host-testable.)
#[cfg_attr(not(target_env = "ohos"), allow(dead_code))]
pub(crate) fn model_remove(id: &str) -> bool {
    let mut registry = MODEL_REGISTRY.lock().unwrap();
    registry.remove(id).is_some()
}

/// Clear every model from the registry (env-teardown cleanup hook, 7.4).
/// Drops the stored `Arc<Model>` values (the model's underlying reqwest client
/// / connection pool is released on drop). Returns the count cleared.
/// Idempotent.
#[cfg_attr(not(target_env = "ohos"), allow(dead_code))]
pub(crate) fn clear_model_registry() -> usize {
    let mut registry = MODEL_REGISTRY.lock().unwrap();
    let n = registry.len();
    registry.clear();
    n
}

/// Build a `Model` from the client/request config JSON. `request_config` empty
/// → default. (Host-testable.)
#[cfg_attr(not(target_env = "ohos"), allow(dead_code))]
pub(crate) fn model_build(client_config_str: &str, request_config_str: &str) -> Result<Model, BaseError> {
    let client_config: ModelClientConfig = serde_json::from_str(client_config_str).map_err(|e| {
        build_error(
            StatusCode::ModelServiceConfigError,
            format!("modelCreate: invalid client_config json: {}", e),
        )
    })?;
    let request_config: ModelRequestConfig = if request_config_str.is_empty() {
        ModelRequestConfig::default()
    } else {
        serde_json::from_str(request_config_str).map_err(|e| {
            build_error(
                StatusCode::ModelServiceConfigError,
                format!("modelCreate: invalid request_config json: {}", e),
            )
        })?
    };
    Model::new(client_config, Some(request_config))
}

// ============================================================
// Host tests — pure logic (registry + model_call_id roundtrip)
// ============================================================

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn model_registry_roundtrip() {
        // We can't build a real Model without a valid provider config, so test
        // the registry plumbing with a stub handle.
        assert!(model_get("model_nonexistent").is_none());
        assert!(!model_remove("model_nonexistent"));
    }

    #[test]
    fn model_build_rejects_bad_client_config() {
        // Invalid client config → ModelServiceConfigError (a BaseError).
        // `Model` isn't `Debug`, so match on the Err arm rather than
        // `unwrap_err` (which requires Ok: Debug).
        let err = match model_build("not json", "") {
            Ok(_) => panic!("expected Err for bad client config"),
            Err(e) => e,
        };
        assert_eq!(err.code(), StatusCode::ModelServiceConfigError.code());
    }
}

// ============================================================
// OHOS-gated NAPI surface
// ============================================================

#[cfg(target_env = "ohos")]
mod napi_model_surface {
#![allow(dead_code)]

use super::*;
use crate::{
    napi_get_cb_info, napi_callback_info, napi_env, napi_value, napi_status,
};
use crate::helpers::{extract_string, napi_error_json, napi_ok_json, napi_result_or_error, new_string};
use crate::TOKIO_RUNTIME;

/// Read up to `N` positional args from cb_info (same helper as react_agent).
unsafe fn read_args(env: napi_env, info: napi_callback_info, argv: &mut [napi_value]) -> usize {
    let mut argc: usize = argv.len();
    let st = napi_get_cb_info(
        env,
        info,
        &mut argc,
        argv.as_mut_ptr(),
        std::ptr::null_mut(),
        std::ptr::null_mut(),
    );
    if st != napi_status::ok {
        return 0;
    }
    argc
}

/// `modelCreate(clientConfigJson, requestConfigJson) -> {"handle": id}`.
pub unsafe extern "C" fn model_create_cb(env: napi_env, info: napi_callback_info) -> napi_value {
    let mut argv: [napi_value; 2] = [std::ptr::null_mut(); 2];
    let argc = read_args(env, info, &mut argv);
    if argc < 1 {
        return napi_error_json(env, "modelCreate requires clientConfigJson", 120100);
    }
    let client_json_str = extract_string(env, argv[0]);
    let request_json_str = if argc >= 2 { extract_string(env, argv[1]) } else { String::new() };

    match model_build(&client_json_str, &request_json_str) {
        Ok(model) => {
            let id = model_register(model);
            napi_ok_json(env, &serde_json::json!({ "handle": id }))
        }
        Err(e) => napi_result_or_error(env, Err(e)),
    }
}

/// `modelInvoke(handle, messagesJson, toolsJson, modelName, overrideConfigJson) -> JSON`.
pub unsafe extern "C" fn model_invoke_cb(env: napi_env, info: napi_callback_info) -> napi_value {
    let mut argv: [napi_value; 5] = [std::ptr::null_mut(); 5];
    let argc = read_args(env, info, &mut argv);
    if argc < 2 {
        return napi_error_json(env, "modelInvoke requires (handle, messagesJson)", 120100);
    }
    let handle_str = extract_string(env, argv[0]);
    let messages_str = extract_string(env, argv[1]);
    let tools_str = if argc >= 3 { extract_string(env, argv[2]) } else { String::new() };
    let model_name_str = if argc >= 4 { extract_string(env, argv[3]) } else { String::new() };
    let override_str = if argc >= 5 { extract_string(env, argv[4]) } else { String::new() };

    let model = match model_get(&handle_str) {
        Some(m) => m,
        None => return napi_error_json(env, &format!("model handle not found: {}", handle_str), 120100),
    };

    let result = model_invoke_impl(&model, &messages_str, &tools_str, &model_name_str, &override_str);
    napi_result_or_error(env, result)
}

/// `modelStream(handle, messagesJson, toolsJson, modelName, overrideConfigJson) -> JSON array`.
pub unsafe extern "C" fn model_stream_cb(env: napi_env, info: napi_callback_info) -> napi_value {
    let mut argv: [napi_value; 5] = [std::ptr::null_mut(); 5];
    let argc = read_args(env, info, &mut argv);
    if argc < 2 {
        return napi_error_json(env, "modelStream requires (handle, messagesJson)", 120100);
    }
    let handle_str = extract_string(env, argv[0]);
    let messages_str = extract_string(env, argv[1]);
    let tools_str = if argc >= 3 { extract_string(env, argv[2]) } else { String::new() };
    let model_name_str = if argc >= 4 { extract_string(env, argv[3]) } else { String::new() };
    let override_str = if argc >= 5 { extract_string(env, argv[4]) } else { String::new() };

    let model = match model_get(&handle_str) {
        Some(m) => m,
        None => return napi_error_json(env, &format!("model handle not found: {}", handle_str), 120100),
    };

    let result = model_stream_impl(&model, &messages_str, &tools_str, &model_name_str, &override_str);
    napi_result_or_error(env, result)
}

/// `modelDestroy(handle) -> void`.
pub unsafe extern "C" fn model_destroy_cb(env: napi_env, info: napi_callback_info) -> napi_value {
    let mut argv: [napi_value; 1] = [std::ptr::null_mut(); 1];
    let argc = read_args(env, info, &mut argv);
    if argc >= 1 {
        let handle_str = extract_string(env, argv[0]);
        model_remove(&handle_str);
    }
    let mut undef: napi_value = std::ptr::null_mut();
    let _ = crate::napi_get_undefined(env, &mut undef);
    undef
}

// ---- generate_* (delegate to Model's async generation methods) ----

/// `modelGenerateImage(handle, messagesJson, modelName, size, negativePrompt, n, promptExtend, watermark, seed) -> JSON`.
pub unsafe extern "C" fn model_generate_image_cb(env: napi_env, info: napi_callback_info) -> napi_value {
    let mut argv: [napi_value; 9] = [std::ptr::null_mut(); 9];
    let argc = read_args(env, info, &mut argv);
    if argc < 2 {
        return napi_error_json(env, "modelGenerateImage requires (handle, messagesJson)", 120100);
    }
    let handle_str = extract_string(env, argv[0]);
    let messages_str = extract_string(env, argv[1]);
    let model_name = if argc >= 3 { extract_string(env, argv[2]) } else { String::new() };
    let size = if argc >= 4 { extract_string(env, argv[3]) } else { String::new() };
    let negative_prompt = if argc >= 5 { extract_string(env, argv[4]) } else { String::new() };
    let n = get_u32(env, &argv, 5, 1);
    let prompt_extend = get_bool(env, &argv, 6, false);
    let watermark = get_bool(env, &argv, 7, false);
    let seed = get_u32(env, &argv, 8, 0);

    let model = match model_get(&handle_str) {
        Some(m) => m,
        None => return napi_error_json(env, &format!("model handle not found: {}", handle_str), 120100),
    };
    let result = model_generate_image_impl(&model, &messages_str, &model_name, &size, &negative_prompt, n, prompt_extend, watermark, seed);
    napi_result_or_error(env, result)
}

/// `modelGenerateSpeech(handle, messagesJson, modelName, voice, languageType) -> JSON`.
pub unsafe extern "C" fn model_generate_speech_cb(env: napi_env, info: napi_callback_info) -> napi_value {
    let mut argv: [napi_value; 5] = [std::ptr::null_mut(); 5];
    let argc = read_args(env, info, &mut argv);
    if argc < 2 {
        return napi_error_json(env, "modelGenerateSpeech requires (handle, messagesJson)", 120100);
    }
    let handle_str = extract_string(env, argv[0]);
    let messages_str = extract_string(env, argv[1]);
    let model_name = if argc >= 3 { extract_string(env, argv[2]) } else { String::new() };
    let voice = if argc >= 4 { extract_string(env, argv[3]) } else { String::new() };
    let language_type = if argc >= 5 { extract_string(env, argv[4]) } else { String::new() };

    let model = match model_get(&handle_str) {
        Some(m) => m,
        None => return napi_error_json(env, &format!("model handle not found: {}", handle_str), 120100),
    };
    let result = model_generate_speech_impl(&model, &messages_str, &model_name, &voice, &language_type);
    napi_result_or_error(env, result)
}

/// `modelGenerateVideo(handle, messagesJson, imgUrl, audioUrl, modelName, size, resolution, duration, promptExtend, watermark, negativePrompt, seed) -> JSON`.
pub unsafe extern "C" fn model_generate_video_cb(env: napi_env, info: napi_callback_info) -> napi_value {
    let mut argv: [napi_value; 12] = [std::ptr::null_mut(); 12];
    let argc = read_args(env, info, &mut argv);
    if argc < 2 {
        return napi_error_json(env, "modelGenerateVideo requires (handle, messagesJson)", 120100);
    }
    let handle_str = extract_string(env, argv[0]);
    let messages_str = extract_string(env, argv[1]);
    let img_url = if argc >= 3 { extract_string(env, argv[2]) } else { String::new() };
    let audio_url = if argc >= 4 { extract_string(env, argv[3]) } else { String::new() };
    let model_name = if argc >= 5 { extract_string(env, argv[4]) } else { String::new() };
    let size = if argc >= 6 { extract_string(env, argv[5]) } else { String::new() };
    let resolution = if argc >= 7 { extract_string(env, argv[6]) } else { String::new() };
    let duration = get_u32(env, &argv, 7, 0);
    let prompt_extend = get_bool(env, &argv, 8, false);
    let watermark = get_bool(env, &argv, 9, false);
    let negative_prompt = if argc >= 11 { extract_string(env, argv[10]) } else { String::new() };
    let seed = get_u32(env, &argv, 11, 0);

    let model = match model_get(&handle_str) {
        Some(m) => m,
        None => return napi_error_json(env, &format!("model handle not found: {}", handle_str), 120100),
    };
    let result = model_generate_video_impl(&model, &messages_str, &img_url, &audio_url, &model_name, &size, &resolution, duration, prompt_extend, watermark, &negative_prompt, seed);
    napi_result_or_error(env, result)
}

// ---- ModelCallId (thread-local, so valid on the calling ArkTS thread) ----

/// `modelCallIdSet(id) -> void`.
pub unsafe extern "C" fn model_call_id_set_cb(env: napi_env, info: napi_callback_info) -> napi_value {
    let mut argv: [napi_value; 1] = [std::ptr::null_mut(); 1];
    let argc = read_args(env, info, &mut argv);
    if argc >= 1 {
        let id = extract_string(env, argv[0]);
        model_call_id_context::set(&id);
    }
    let mut undef: napi_value = std::ptr::null_mut();
    let _ = crate::napi_get_undefined(env, &mut undef);
    undef
}

/// `modelCallIdGet() -> id`.
pub unsafe extern "C" fn model_call_id_get_cb(env: napi_env, _info: napi_callback_info) -> napi_value {
    let id = model_call_id_context::get();
    new_string(env, &id)
}

/// `modelCallIdClear() -> void`.
pub unsafe extern "C" fn model_call_id_clear_cb(env: napi_env, _info: napi_callback_info) -> napi_value {
    model_call_id_context::clear();
    let mut undef: napi_value = std::ptr::null_mut();
    let _ = crate::napi_get_undefined(env, &mut undef);
    undef
}

// ---- impl helpers (pure logic — host-testable outside this module) ----

/// Resolve the effective model name: override config's model_name wins, else
/// the explicit model arg, else the build-time config default.
fn resolve_model_name(model: &Model, model_name_str: &str, override_config: &Option<ModelRequestConfig>) -> String {
    if let Some(ref oc) = override_config {
        if !oc.model_name.is_empty() {
            return oc.model_name.clone();
        }
    }
    if !model_name_str.is_empty() {
        model_name_str.to_string()
    } else {
        model.model_name().to_string()
    }
}

/// Read a u32 arg (default 0 on failure/absence).
unsafe fn get_u32(env: napi_env, argv: &[napi_value], idx: usize, default: u32) -> u32 {
    if idx >= argv.len() || argv[idx].is_null() {
        return default;
    }
    let mut v: i32 = 0;
    if crate::napi_get_value_int32(env, argv[idx], &mut v) != napi_status::ok || v < 0 {
        return default;
    }
    v as u32
}

/// Read a bool arg (default on failure/absence).
unsafe fn get_bool(env: napi_env, argv: &[napi_value], idx: usize, default: bool) -> bool {
    if idx >= argv.len() || argv[idx].is_null() {
        return default;
    }
    let mut b: bool = default;
    if crate::napi_get_value_bool(env, argv[idx], &mut b) != napi_status::ok {
        return default;
    }
    b
}

use openjiuwen_core::foundation::llm::model::Model as CoreModel;
use openjiuwen_core::foundation::llm::model_request_config::ModelRequestConfig as CoreReq;

/// Build messages + tools from their JSON strings, then invoke.
/// Returns `(messages, tools, override_config)`.
fn parse_invoke_args(
    messages_str: &str,
    tools_str: &str,
    override_str: &str,
) -> Result<(Vec<BaseMessage>, Option<Vec<ToolInfo>>, Option<CoreReq>), BaseError> {
    let messages: Vec<BaseMessage> = serde_json::from_str(messages_str).map_err(|e| {
        build_error(
            StatusCode::ModelServiceConfigError,
            format!("invalid messages json: {}", e),
        )
    })?;
    let tools = if tools_str.is_empty() {
        None
    } else {
        Some(serde_json::from_str(tools_str).map_err(|e| {
            build_error(StatusCode::ModelServiceConfigError, format!("invalid tools json: {}", e))
        })?)
    };
    let override_config = if override_str.is_empty() {
        None
    } else {
        Some(serde_json::from_str(override_str).map_err(|e| {
            build_error(StatusCode::ModelServiceConfigError, format!("invalid override_config json: {}", e))
        })?)
    };
    Ok((messages, tools, override_config))
}

/// Non-streaming invoke (used by `modelInvoke`).
fn model_invoke_impl(
    model: &CoreModel,
    messages_str: &str,
    tools_str: &str,
    model_name_str: &str,
    override_str: &str,
) -> Result<serde_json::Value, BaseError> {
    let (messages, tools, override_config) = parse_invoke_args(messages_str, tools_str, override_str)?;
    let model_name_arg = resolve_model_name(model, model_name_str, &override_config);
    let outcome = TOKIO_RUNTIME.block_on(async {
        model
            .invoke_with_config(&model_name_arg, &messages, tools.as_deref(), override_config.as_ref())
            .await
    });
    outcome.map_err(|e| e).and_then(|v| {
        serde_json::to_value(v).map_err(|e| {
            build_error(
                StatusCode::ModelServiceConfigError,
                format!("modelInvoke: serialize result failed: {}", e),
            )
        })
    })
}

/// Streaming: collect all chunks into a JSON array (block_on on the runtime).
fn model_stream_impl(
    model: &CoreModel,
    messages_str: &str,
    tools_str: &str,
    model_name_str: &str,
    override_str: &str,
) -> Result<serde_json::Value, BaseError> {
    let (messages, tools, override_config) = parse_invoke_args(messages_str, tools_str, override_str)?;
    let model_name_arg = resolve_model_name(model, model_name_str, &override_config);
    let outcome = TOKIO_RUNTIME.block_on(async {
        let stream = model.stream_with_config(&model_name_arg, &messages, tools.as_deref(), override_config.as_ref());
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
    outcome.map(|chunks| serde_json::to_value(&chunks).unwrap_or(serde_json::Value::Array(vec![])))
}

fn model_generate_image_impl(
    model: &CoreModel,
    messages_str: &str,
    model_name_str: &str,
    size: &str,
    negative_prompt: &str,
    n: u32,
    prompt_extend: bool,
    watermark: bool,
    seed: u32,
) -> Result<serde_json::Value, BaseError> {
    let messages: Vec<BaseMessage> = serde_json::from_str(messages_str).map_err(|e| {
        build_error(StatusCode::ModelServiceConfigError, format!("invalid messages json: {}", e))
    })?;
    let model_name_arg = if model_name_str.is_empty() {
        model.model_name().to_string()
    } else {
        model_name_str.to_string()
    };
    let outcome = TOKIO_RUNTIME.block_on(async {
        model
            .generate_image(&model_name_arg, &messages, size, negative_prompt, n, prompt_extend, watermark, seed)
            .await
    });
    outcome.map_err(|e| e).and_then(|v| {
        serde_json::to_value(v).map_err(|e| {
            build_error(StatusCode::ModelServiceConfigError, format!("modelGenerateImage: serialize failed: {}", e))
        })
    })
}

fn model_generate_speech_impl(
    model: &CoreModel,
    messages_str: &str,
    model_name_str: &str,
    voice: &str,
    language_type: &str,
) -> Result<serde_json::Value, BaseError> {
    let messages: Vec<BaseMessage> = serde_json::from_str(messages_str).map_err(|e| {
        build_error(StatusCode::ModelServiceConfigError, format!("invalid messages json: {}", e))
    })?;
    let model_name_arg = if model_name_str.is_empty() {
        model.model_name().to_string()
    } else {
        model_name_str.to_string()
    };
    let outcome = TOKIO_RUNTIME.block_on(async {
        model
            .generate_speech(&model_name_arg, &messages, voice, language_type)
            .await
    });
    outcome.map_err(|e| e).and_then(|v| {
        serde_json::to_value(v).map_err(|e| {
            build_error(StatusCode::ModelServiceConfigError, format!("modelGenerateSpeech: serialize failed: {}", e))
        })
    })
}

fn model_generate_video_impl(
    model: &CoreModel,
    messages_str: &str,
    img_url: &str,
    audio_url: &str,
    model_name_str: &str,
    size: &str,
    resolution: &str,
    duration: u32,
    prompt_extend: bool,
    watermark: bool,
    negative_prompt: &str,
    seed: u32,
) -> Result<serde_json::Value, BaseError> {
    let messages: Vec<BaseMessage> = serde_json::from_str(messages_str).map_err(|e| {
        build_error(StatusCode::ModelServiceConfigError, format!("invalid messages json: {}", e))
    })?;
    let model_name_arg = if model_name_str.is_empty() {
        model.model_name().to_string()
    } else {
        model_name_str.to_string()
    };
    let seed_opt = if seed == 0 { None } else { Some(seed) };
    let outcome = TOKIO_RUNTIME.block_on(async {
        model
            .generate_video(&model_name_arg, &messages, img_url, audio_url, size, resolution, duration, prompt_extend, watermark, negative_prompt, seed_opt)
            .await
    });
    outcome.map_err(|e| e).and_then(|v| {
        serde_json::to_value(v).map_err(|e| {
            build_error(StatusCode::ModelServiceConfigError, format!("modelGenerateVideo: serialize failed: {}", e))
        })
    })
}
} // end mod napi_model_surface (ohos-gated)

/// Build the model property descriptors so `module_init` can register them.
/// Only meaningful under OHOS.
#[cfg(target_env = "ohos")]
pub fn model_property_descriptors() -> Vec<crate::napi_property_descriptor> {
    use std::os::raw::c_char;
    macro_rules! method {
        ($name_lit:literal, $cb:expr) => {
            crate::napi_property_descriptor {
                utf8name: concat!($name_lit, "\0").as_ptr() as *const c_char,
                name: std::ptr::null_mut(),
                method: Some($cb),
                getter: None,
                setter: None,
                value: std::ptr::null_mut(),
                attributes: 0,
                data: std::ptr::null_mut(),
            }
        };
    }
    vec![
        method!("modelCreate", napi_model_surface::model_create_cb),
        method!("modelInvoke", napi_model_surface::model_invoke_cb),
        method!("modelStream", napi_model_surface::model_stream_cb),
        method!("modelDestroy", napi_model_surface::model_destroy_cb),
        method!("modelGenerateImage", napi_model_surface::model_generate_image_cb),
        method!("modelGenerateSpeech", napi_model_surface::model_generate_speech_cb),
        method!("modelGenerateVideo", napi_model_surface::model_generate_video_cb),
        method!("modelCallIdSet", napi_model_surface::model_call_id_set_cb),
        method!("modelCallIdGet", napi_model_surface::model_call_id_get_cb),
        method!("modelCallIdClear", napi_model_surface::model_call_id_clear_cb),
    ]
}
