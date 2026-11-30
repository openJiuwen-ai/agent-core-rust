//! JNI 宿主模型客户端回调桥接（memory 专属 AAR 版）。
//!
//! Java 通过 `com.openjiuwen.memory.JniModelProvider.register` 向**本库**
//! 注册进程级回调；记忆抽取模型在 `client_provider: "Custom"` 处按
//! `client_id` 解析为宿主回调（core 侧 `register_custom_model` 注册表随
//! 本 `.so` 隔离），端侧 MNN 等推理能力由此注入，记忆提取无需真实 LLM
//! 服务。
//!
//! 与主线 `crates/ffi/jni/src/jni_model_provider.rs` 同一模式、独立实现：
//! 两个 cdylib 各自静态链接 openjiuwen-core，注册表互不可见
//! （`libjiuwen_memory_jni.so` 与主线 `libjiuwenrust_jni.so` 可同 App 共存），
//! 宿主须用**对应 AAR 的** `JniModelProvider` 注册，引擎才能在本库内解析
//! 到回调。`Model::new` 在 `LongTermMemory` 创建期即完成解析，回调注册
//! 必须发生在创建之前。
//!
//! 每次模型调用转发到宿主的 `spawn_blocking` 线程（端侧推理可能阻塞数秒），
//! 回复解析为单个 terminal chunk 加一个 `Completed` 事件。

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

const CLASS_PATH: &str = "com/openjiuwen/memory/JniModelProvider";
const ON_MODEL_CALL_SIG: &str = "(Ljava/lang/String;)Ljava/lang/String;";

/// 注册被拒绝：空/null id、null 回调、`GlobalRef` 失败或重复 id。
const REGISTER_REJECTED: jboolean = JNI_FALSE;

/// 由 Java `HostModelCall` 驱动的 `CustomModelHandler` 实现。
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
            "host model call out, call_id={}, model={}, messages={}, tools={}",
            call_id,
            model,
            message_count,
            tool_count
        );

        let callback = Arc::clone(&self.callback);
        // 宿主回调在其内部同步推理期间阻塞；不能占着 async worker 等它。
        // `submit` 只负责接单，结果经 sink 异步回传。
        tokio::task::spawn_blocking(move || {
            let reply = host_model_call(callback.as_ref(), &request_json)
                .and_then(|text| parse_host_reply(&text));
            match reply {
                Ok(message) => {
                    sink(CustomModelEvent::Chunk(terminal_chunk(&message)));
                    // `None` 避免核心再追加一个空的 terminal chunk。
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
        // 宿主回调是无可打断机制的同步阻塞调用；核心只探测一次并忽略结果。
        Ok(CancelOutcome::Unsupported)
    }
}

/// 在当前阻塞线程上调用 Java 回调。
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

    // 阻塞池线程永久附着；local frame 负责防止其本地引用表溢出。
    crate::helpers::run_in_local_frame(&mut env, StatusCode::ModelCallFailed, |env| {
        call_java_model_callback(env, callback, request_json)
    })
}

/// `HostModelCall.onModelCall(String) -> String`，含必要的异常清理。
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
            // 未清理的 pending Java exception 会在下一次 JNI 进入时令 VM 中止。
            let _ = env.exception_clear();
            Err(build_error(
                StatusCode::ModelCallFailed,
                format!("Java onModelCall failed: {error}"),
            ))
        }
    }
}

/// 把宿主回复解析为 `AssistantMessage`。
///
/// 失败形态（一律映射 `ModelCallFailed`）：空白文本、非法 JSON、顶层
/// `error` 字段，或负载不是 `AssistantMessage`。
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

/// 把 `AssistantMessage` 折叠为单个 terminal chunk。
///
/// 镜像核心非流式 `to_single_chunk`：宿主回调是一次性返回，会话输出仍保持
/// 流形态。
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

/// `nativeRegister(String clientId, Object callback) -> boolean`。
///
/// 所有拒绝路径（空 id、null 回调、`GlobalRef` 失败、重复 id）一律返回
/// `false` 而非 panic；Java 门面把 `false` 转成 `IllegalStateException`。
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
            log::info!("jni host model registered: client_id={client_id}");
            JNI_TRUE
        }
        Err(error) => {
            // 被拒绝的 handler 在此析构；GlobalRef 的 Drop 负责释放。
            log::warn!("JniModelProvider.register rejected by core: {client_id} ({error})");
            REGISTER_REJECTED
        }
    }
}

/// 注册 `JniModelProvider` 原生方法，供 `JNI_OnLoad` 调用。
pub fn register_model_provider_methods(env: &mut JNIEnv) {
    let methods = [jni::NativeMethod {
        name: jni::strings::JNIString::from("nativeRegister"),
        sig: jni::strings::JNIString::from("(Ljava/lang/String;Ljava/lang/Object;)Z"),
        fn_ptr: native_register as *mut std::ffi::c_void,
    }];
    if let Err(error) = env.register_native_methods(CLASS_PATH, &methods) {
        log::error!("Failed to register JniModelProvider native methods: {error}");
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use openjiuwen_core::models::{
        CustomModelHandler, Model, ModelClientConfig, ModelRequestConfig, ToolCall,
    };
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
        let error = parse_host_reply(r#"{"error": "mnn fc failed"}"#).expect_err("error reply");
        assert_eq!(error.status(), StatusCode::ModelCallFailed);
        assert!(error.to_string().contains("mnn fc failed"));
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

    struct NoopHandler;

    impl CustomModelHandler for NoopHandler {
        fn submit(
            &self,
            _request: CustomModelRequest,
            _sink: CustomModelEventSink,
        ) -> Result<(), BaseError> {
            Ok(())
        }
    }

    #[test]
    fn custom_provider_resolves_through_model_new_under_this_feature_face() {
        // 本桥 feature 面钉 `models-custom`：Custom factory 随注册可用，
        // `Model::new` 构造期即按 client_id 解析（JVM 冒烟曾暴露注册表为空
        // 导致 MODEL_PROVIDER_INVALID 的回归，这里在单测层钉死该路径）。
        let client_id = "memory-host-model-self-test";
        register_custom_model(client_id, Arc::new(NoopHandler)).expect("register custom model");
        let client = ModelClientConfig {
            client_id: client_id.to_string(),
            client_provider: "Custom".to_string(),
            api_key: String::new(),
            api_base: String::new(),
            timeout: 30.0,
            max_retries: 0,
            verify_ssl: false,
            ssl_cert: None,
            headers: None,
            extra_fields: None,
        };
        Model::new(client, Some(ModelRequestConfig::new("mnn-test-model")))
            .expect("custom model resolves at construction");
    }
}
