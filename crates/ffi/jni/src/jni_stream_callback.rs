//! 标准 ReAct 和团队的 JNI 流式输出回调。
use jni::objects::JValue;
use std::sync::atomic::Ordering;
use std::sync::Arc;

use openjiuwen_core::common::exception::{build_error, BaseError, StatusCode};
use openjiuwen_core::session::OutputSchema;
/// Wraps a Java `JniStreamCallback` object so Rust can push stream chunks
/// to it incrementally as the ReAct loop produces them.
#[derive(Clone)]
pub struct JniStreamCallback {
    callback_ref: Arc<jni::objects::GlobalRef>,
}

impl JniStreamCallback {
    /// 保存回调对象的全局引用，允许 Tokio 工作线程投递输出。
    pub fn new(callback_ref: jni::objects::GlobalRef) -> Self {
        Self {
            callback_ref: Arc::new(callback_ref),
        }
    }

    /// Called from a tokio worker thread for each OutputSchema chunk.
    /// Attaches to the JVM and invokes `onChunk(String type, String payloadJson)`.
    pub fn send_chunk(&self, schema: &OutputSchema) -> Result<(), BaseError> {
        self.send_raw(&schema.type_, schema.payload.to_string().as_str())
    }

    /// Generic push for bridges whose frames are already `{type, payload}`
    /// pairs (e.g. the multi-agent team stream).
    #[cfg(any(feature = "cockipt_device", feature = "l2", feature = "full"))]
    pub fn send_event(&self, type_: &str, payload_json: &str) -> Result<(), BaseError> {
        self.send_raw(type_, payload_json)
    }

    fn send_raw(&self, type_: &str, payload_json: &str) -> Result<(), BaseError> {
        let vm_ptr = crate::JVM_RAW.load(Ordering::SeqCst);
        if vm_ptr.is_null() {
            return Err(build_error(
                StatusCode::AgentControllerRuntimeError,
                "JVM not initialized for stream callback",
            ));
        }

        let vm = unsafe { jni::JavaVM::from_raw(vm_ptr) }.map_err(|e| {
            build_error(
                StatusCode::AgentControllerRuntimeError,
                format!("Failed to reconstruct JavaVM: {}", e),
            )
        })?;

        let mut env = vm.attach_current_thread_permanently().map_err(|e| {
            build_error(
                StatusCode::AgentControllerRuntimeError,
                format!("Failed to attach to JVM: {}", e),
            )
        })?;

        let type_jstr = env.new_string(type_).map_err(|e| {
            build_error(
                StatusCode::AgentControllerRuntimeError,
                format!("Failed to create type jstring: {}", e),
            )
        })?;
        let payload_jstr = env.new_string(payload_json).map_err(|e| {
            build_error(
                StatusCode::AgentControllerRuntimeError,
                format!("Failed to create payload jstring: {}", e),
            )
        })?;

        let result = env.call_method(
            self.callback_ref.as_ref(),
            "onChunk",
            "(Ljava/lang/String;Ljava/lang/String;)V",
            &[
                JValue::Object(&type_jstr.into()),
                JValue::Object(&payload_jstr.into()),
            ],
        );

        match result {
            Ok(_) => Ok(()),
            Err(e) => Err(build_error(
                StatusCode::AgentControllerRuntimeError,
                format!("Java onChunk callback failed: {}", e),
            )),
        }
    }
}
