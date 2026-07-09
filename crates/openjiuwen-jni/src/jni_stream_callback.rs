//! True streaming bridge: Rust calls back into Java on each stream chunk
//! instead of collecting all chunks and returning them at once.
//!
//! Pattern mirrors `jni_callback_tool.rs`: store a `GlobalRef` to the Java
//! callback object, and on each chunk (delivered on a tokio worker thread)
//! attach to the JVM via `JVM_RAW` + `attach_current_thread_permanently`
//! and invoke `JniStreamCallback.onChunk(type, payloadJson)`.

use std::sync::atomic::Ordering;
use std::sync::Arc;

use jni::objects::JValue;

use openjiuwen_core::common::exception::{BaseError, StatusCode, build_error};
use openjiuwen_core::session::stream::OutputSchema;

/// Wraps a Java `JniStreamCallback` object so Rust can push stream chunks
/// to it incrementally as the ReAct loop produces them.
pub struct JniStreamCallback {
    callback_ref: Arc<jni::objects::GlobalRef>,
}

impl JniStreamCallback {
    pub fn new(callback_ref: jni::objects::GlobalRef) -> Self {
        Self {
            callback_ref: Arc::new(callback_ref),
        }
    }

    /// Called from a tokio worker thread for each OutputSchema chunk.
    /// Attaches to the JVM and invokes `onChunk(String type, String payloadJson)`.
    pub fn send_chunk(&self, schema: &OutputSchema) -> Result<(), BaseError> {
        tokio::task::block_in_place(|| {
            let vm_ptr = crate::JVM_RAW.load(Ordering::SeqCst);
            if vm_ptr.is_null() {
                return Err(build_error(
                    StatusCode::AgentControllerRuntimeError,
                    "JVM not initialized for stream callback",
                ));
            }

            let vm = unsafe { jni::JavaVM::from_raw(vm_ptr) }
                .map_err(|e| build_error(StatusCode::AgentControllerRuntimeError, format!("Failed to reconstruct JavaVM: {}", e)))?;

            let mut env = vm.attach_current_thread_permanently()
                .map_err(|e| build_error(StatusCode::AgentControllerRuntimeError, format!("Failed to attach to JVM: {}", e)))?;

            let type_jstr = env.new_string(&schema.type_)
                .map_err(|e| build_error(StatusCode::AgentControllerRuntimeError, format!("Failed to create type jstring: {}", e)))?;
            let payload_jstr = env.new_string(schema.payload.to_string().as_str())
                .map_err(|e| build_error(StatusCode::AgentControllerRuntimeError, format!("Failed to create payload jstring: {}", e)))?;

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
                Err(e) => Err(build_error(StatusCode::AgentControllerRuntimeError, format!("Java onChunk callback failed: {}", e))),
            }
        })
    }
}
