//! JNI bridge for host-provided custom model handlers.
//!
//! Java registers a `JniModelProvider.HostModelCall` callback once per process;
//! this module stores it as a `GlobalRef` and exposes it to the core through the
//! `CustomModelHandler` SPI. Every model call is forwarded to the host on a
//! `spawn_blocking` thread (the host may block for seconds while running its own
//! inference) and the reply is parsed back into one terminal chunk plus a
//! `Completed` event.

use std::sync::atomic::Ordering;
use std::sync::Arc;

use jni::objects::{GlobalRef, JClass, JObject, JString, JValue};
use jni::sys::{jboolean, JNI_FALSE, JNI_TRUE};
use jni::JNIEnv;

use openjiuwen_core::common::exception::{build_error, BaseError, StatusCode};
use openjiuwen_core::models::{
    register_custom_model, AssistantMessage, AssistantMessageChunk, CancelOutcome,
    CustomModelEvent, CustomModelEventSink, CustomModelHandler, CustomModelRequest,
};

const CLASS_PATH: &str = "com/openjiuwen/jni/JniModelProvider";
const ON_MODEL_CALL_SIG: &str = "(Ljava/lang/String;)Ljava/lang/String;";

/// Returned when registration is rejected: blank/null id, null callback,
/// `GlobalRef` failure, or a duplicate client id.
const REGISTER_REJECTED: jboolean = JNI_FALSE;

/// `CustomModelHandler` backed by a Java `HostModelCall` callback.
struct JniCustomModelHandler {
    callback: Arc<GlobalRef>,
}

impl CustomModelHandler for JniCustomModelHandler {
    fn submit(
        &self,
        request: CustomModelRequest,
        sink: CustomModelEventSink,
    ) -> Result<(), BaseError> {
        let call_id = request.call_id.clone();
        let model = request.model.clone();
        let message_count = request.messages.len();
        let tool_count = request.tools.as_ref().map_or(0, |tools| tools.len());
        let request_json = serde_json::to_string(&request).map_err(|error| {
            build_error(
                StatusCode::ModelCallFailed,
                format!("failed to serialize custom model request: {error}"),
            )
        })?;

        log::info!(
            "[xyb] host model call out, call_id={}, model={}, messages={}, tools={}",
            call_id,
            model,
            message_count,
            tool_count
        );

        let callback = Arc::clone(&self.callback);
        // The host callback blocks while it runs inference; never wait for it on
        // an async worker. `submit` only accepts the request.
        tokio::task::spawn_blocking(move || {
            let reply = host_model_call(callback.as_ref(), &request_json)
                .and_then(|text| parse_host_reply(&text));
            match reply {
                Ok(message) => {
                    sink(CustomModelEvent::Chunk(terminal_chunk(&message)));
                    // `None` avoids the core appending another empty terminal chunk.
                    sink(CustomModelEvent::Completed {
                        finish_reason: None,
                    });
                }
                Err(error) => sink(CustomModelEvent::Failed(error)),
            }
        });

        Ok(())
    }

    fn cancel(&self, _call_id: &str) -> Result<CancelOutcome, BaseError> {
        // The host callback is a synchronous blocking call with no interruption
        // mechanism. The core only probes here and ignores the outcome.
        Ok(CancelOutcome::Unsupported)
    }
}

/// Call the Java callback on the current blocking thread.
fn host_model_call(callback: &GlobalRef, request_json: &str) -> Result<String, BaseError> {
    let vm_ptr = crate::JVM_RAW.load(Ordering::SeqCst);
    if vm_ptr.is_null() {
        return Err(build_error(
            StatusCode::ModelCallFailed,
            "JVM not initialized",
        ));
    }

    let vm = unsafe { jni::JavaVM::from_raw(vm_ptr) }.map_err(|error| {
        build_error(
            StatusCode::ModelCallFailed,
            format!("failed to reconstruct JavaVM: {error}"),
        )
    })?;
    let mut env = vm.attach_current_thread_permanently().map_err(|error| {
        build_error(
            StatusCode::ModelCallFailed,
            format!("failed to attach to JVM: {error}"),
        )
    })?;

    // Blocking-pool threads stay attached forever; the local frame is what keeps
    // their local reference table from overflowing.
    crate::helpers::run_in_local_frame(&mut env, StatusCode::ModelCallFailed, |env| {
        call_java_model_callback(env, callback, request_json)
    })
}

/// `HostModelCall.onModelCall(String) -> String` with the required exception cleanup.
fn call_java_model_callback(
    env: &mut JNIEnv,
    callback: &GlobalRef,
    request_json: &str,
) -> Result<String, BaseError> {
    let j_request = env.new_string(request_json).map_err(|error| {
        build_error(
            StatusCode::ModelCallFailed,
            format!("failed to create JNI string: {error}"),
        )
    })?;
    let j_request = JObject::from(j_request);

    let result = env.call_method(
        callback,
        "onModelCall",
        ON_MODEL_CALL_SIG,
        &[JValue::Object(&j_request)],
    );

    match result {
        Ok(value) => {
            let object = value.l().map_err(|error| {
                build_error(
                    StatusCode::ModelCallFailed,
                    format!("host model callback returned a non-object: {error}"),
                )
            })?;
            if object.is_null() {
                return Err(build_error(
                    StatusCode::ModelCallFailed,
                    "host model callback returned null",
                ));
            }
            let text = JString::from(object);
            env.get_string(&text).map(|s| s.into()).map_err(|error| {
                let _ = env.exception_clear();
                build_error(
                    StatusCode::ModelCallFailed,
                    format!("failed to read host model callback result: {error}"),
                )
            })
        }
        Err(error) => {
            // A pending Java exception aborts the VM on the next JNI entry if
            // it is not cleared.
            let _ = env.exception_clear();
            Err(build_error(
                StatusCode::ModelCallFailed,
                format!("Java onModelCall failed: {error}"),
            ))
        }
    }
}

/// Parse the host reply into an `AssistantMessage`.
///
/// Failure forms (all map to `ModelCallFailed`): blank text, invalid JSON,
/// a top-level `error` field, or a payload that is not an `AssistantMessage`.
fn parse_host_reply(text: &str) -> Result<AssistantMessage, BaseError> {
    let trimmed = text.trim();
    if trimmed.is_empty() {
        return Err(build_error(
            StatusCode::ModelCallFailed,
            "host model callback returned an empty response",
        ));
    }

    let value: serde_json::Value = serde_json::from_str(trimmed).map_err(|error| {
        build_error(
            StatusCode::ModelCallFailed,
            format!("host model response is not valid JSON: {error}"),
        )
    })?;

    if let Some(error) = value.get("error") {
        if !error.is_null() {
            let message = error
                .as_str()
                .map(str::to_string)
                .unwrap_or_else(|| error.to_string());
            return Err(build_error(
                StatusCode::ModelCallFailed,
                format!("host model error: {message}"),
            ));
        }
    }

    serde_json::from_value::<AssistantMessage>(value).map_err(|error| {
        build_error(
            StatusCode::ModelCallFailed,
            format!("host model response is not an AssistantMessage: {error}"),
        )
    })
}

/// Fold an `AssistantMessage` into a single terminal chunk.
///
/// Mirrors the core's non-streaming `to_single_chunk` so the session output
/// stays stream-shaped even though the host callback is single-shot.
fn terminal_chunk(message: &AssistantMessage) -> AssistantMessageChunk {
    AssistantMessageChunk {
        content: match &message.content {
            serde_json::Value::String(text) => Some(text.clone()),
            serde_json::Value::Null => None,
            other => Some(other.to_string()),
        },
        reasoning_content: message.reasoning_content.clone(),
        tool_calls: message.tool_calls.clone(),
        usage_metadata: message.usage_metadata.clone(),
        finish_reason: message.finish_reason.clone(),
        prompt_token_ids: message.prompt_token_ids.clone(),
        completion_token_ids: message.completion_token_ids.clone(),
        role: Some(message.role.clone()),
        ..AssistantMessageChunk::empty()
    }
}

/// `nativeRegister(String clientId, Object callback) -> boolean`.
///
/// Returns `false` (instead of panicking) on every rejection path: blank id,
/// null callback, `GlobalRef` failure, or a duplicate client id. The Java
/// facade turns `false` into `IllegalStateException`.
#[no_mangle]
pub extern "system" fn native_register(
    mut env: JNIEnv,
    _class: JClass,
    client_id: JString,
    callback: JObject,
) -> jboolean {
    if client_id.is_null() {
        log::warn!("JniModelProvider.register rejected: null client_id");
        return REGISTER_REJECTED;
    }
    let client_id = crate::helpers::extract_jstring(&mut env, client_id);
    if client_id.trim().is_empty() {
        log::warn!("JniModelProvider.register rejected: blank client_id");
        return REGISTER_REJECTED;
    }
    if callback.is_null() {
        log::warn!("JniModelProvider.register rejected: null callback (client_id={client_id})");
        return REGISTER_REJECTED;
    }

    let callback = match env.new_global_ref(&callback) {
        Ok(callback) => callback,
        Err(error) => {
            let _ = env.exception_clear();
            log::warn!(
                "JniModelProvider.register failed to create GlobalRef for {client_id}: {error}"
            );
            return REGISTER_REJECTED;
        }
    };

    let handler = Arc::new(JniCustomModelHandler {
        callback: Arc::new(callback),
    });
    match register_custom_model(client_id.as_str(), handler) {
        Ok(()) => {
            log::info!("[xyb] jni custom model registered: client_id={client_id}");
            JNI_TRUE
        }
        Err(error) => {
            // A rejected handler is dropped here; GlobalRef's Drop frees it.
            log::warn!("JniModelProvider.register rejected by core: {client_id} ({error})");
            REGISTER_REJECTED
        }
    }
}

/// Register `JniModelProvider` natives — called from `JNI_OnLoad`.
pub fn register_model_provider_methods(env: &mut JNIEnv) {
    let methods = [jni::NativeMethod {
        name: jni::strings::JNIString::from("nativeRegister"),
        sig: jni::strings::JNIString::from("(Ljava/lang/String;Ljava/lang/Object;)Z"),
        fn_ptr: native_register as *mut std::ffi::c_void,
    }];

    env.register_native_methods(CLASS_PATH, &methods)
        .unwrap_or_else(|error| {
            log::error!("Failed to register JniModelProvider native methods: {error}")
        });
}

#[cfg(test)]
mod tests {
    use super::*;
    use openjiuwen_core::models::ToolCall;
    use serde_json::json;

    #[test]
    fn parse_host_reply_accepts_assistant_message() {
        let reply = r#"{
            "role": "assistant",
            "content": "",
            "tool_calls": [{
                "id": "call_0",
                "type": "function",
                "name": "set_wakeup_free_mode",
                "arguments": "{\"switch\":\"On\"}"
            }],
            "finish_reason": "tool_calls",
            "usage_metadata": {
                "input_tokens": 1098,
                "output_tokens": 28,
                "total_tokens": 1126,
                "cache_tokens": 0,
                "model_name": "fc-on-device"
            }
        }"#;

        let message = parse_host_reply(reply).expect("valid host reply");
        assert_eq!(message.finish_reason.as_deref(), Some("tool_calls"));
        let tool_calls = message.tool_calls.expect("tool calls");
        assert_eq!(tool_calls.len(), 1);
        assert_eq!(tool_calls[0].name, "set_wakeup_free_mode");
        let usage = message.usage_metadata.expect("usage metadata");
        assert_eq!(usage.total_tokens, 1126);
    }

    #[test]
    fn parse_host_reply_rejects_error_payload() {
        let error = parse_host_reply(r#"{"error": "hiai fc failed"}"#).expect_err("error reply");
        assert_eq!(error.status(), StatusCode::ModelCallFailed);
        assert!(error.to_string().contains("hiai fc failed"));
    }

    #[test]
    fn parse_host_reply_rejects_blank_invalid_and_null() {
        for reply in ["", "   ", "not json", "null"] {
            let error = parse_host_reply(reply).expect_err("invalid reply");
            assert_eq!(error.status(), StatusCode::ModelCallFailed);
        }
    }

    #[test]
    fn terminal_chunk_maps_message_fields() {
        let message =
            AssistantMessage::with_tool_calls("hello", vec![ToolCall::new("call_1", "tool", "{}")]);

        let chunk = terminal_chunk(&message);
        assert_eq!(chunk.content.as_deref(), Some("hello"));
        assert_eq!(chunk.finish_reason, None);
        assert_eq!(chunk.tool_calls.as_ref().map(Vec::len), Some(1));
        assert_eq!(chunk.role.as_deref(), Some("assistant"));
    }

    #[test]
    fn terminal_chunk_serializes_non_string_content() {
        let message = AssistantMessage {
            content: json!([{"type": "text", "text": "hi"}]),
            ..AssistantMessage::new("")
        };

        let chunk = terminal_chunk(&message);
        let content: serde_json::Value =
            serde_json::from_str(chunk.content.as_deref().expect("content")).expect("json content");
        assert_eq!(content[0]["type"], "text");
        assert_eq!(content[0]["text"], "hi");
    }
}
