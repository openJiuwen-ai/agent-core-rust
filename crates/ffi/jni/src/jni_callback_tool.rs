use async_trait::async_trait;
use std::sync::Arc;

use jni::objects::JValue;
use jni::JNIEnv;

use openjiuwen_core::common::exception::{build_error, BaseError, StatusCode};
use openjiuwen_core::tools::{Tool, ToolCard};

/// JniCallbackTool — wraps a Java JniToolCallback object as a Rust Tool.
///
/// When the Rust ReAct loop calls `ability_manager.execute()`, it invokes
/// this tool's `invoke()` method, which attaches to the JVM and calls back
/// into the Java callback object.
pub struct JniCallbackTool {
    card: ToolCard,
    callback_ref: Arc<jni::objects::GlobalRef>,
}

impl JniCallbackTool {
    pub fn new(card: ToolCard, callback_ref: jni::objects::GlobalRef) -> Self {
        Self {
            card,
            callback_ref: Arc::new(callback_ref),
        }
    }
}

fn call_java_callback(
    env: &mut JNIEnv,
    callback_ref: &jni::objects::GlobalRef,
    inputs_json: &str,
) -> Result<serde_json::Value, BaseError> {
    let j_inputs = env.new_string(inputs_json).map_err(|e| {
        build_error(
            StatusCode::ToolExecutionError,
            format!("Failed to create JNI string: {}", e),
        )
    })?;

    let result = env.call_method(
        callback_ref,
        "invoke",
        "(Ljava/lang/String;)Ljava/lang/String;",
        &[JValue::Object(&j_inputs.into())],
    );

    match result {
        Ok(jvalue) => {
            let result_str = match jvalue.l() {
                Ok(obj) => {
                    let js = jni::objects::JString::from(obj);
                    env.get_string(&js).map(|s| s.into()).unwrap_or_default()
                }
                Err(_) => String::new(),
            };

            if result_str.is_empty() {
                Ok(serde_json::Value::Null)
            } else {
                serde_json::from_str(&result_str).map_err(|e| {
                    build_error(
                        StatusCode::ToolExecutionError,
                        format!("Failed to parse tool result JSON: {}", e),
                    )
                })
            }
        }
        Err(e) => {
            // A pending Java exception must be cleared before returning to Rust:
            // the next JNI entry would otherwise abort the VM with
            // "No pending exception expected".
            let _ = env.exception_clear();
            Err(build_error(
                StatusCode::ToolExecutionError,
                format!("Java callback invocation failed: {}", e),
            ))
        }
    }
}

#[async_trait]
impl Tool for JniCallbackTool {
    fn card(&self) -> &ToolCard {
        &self.card
    }

    async fn invoke_inner(&self, inputs: serde_json::Value) -> Result<serde_json::Value, BaseError> {
        // Use spawn_blocking (not block_in_place): A2A / remote tools can hold
        // the Java callback for many seconds. block_in_place pins the current
        // tokio worker, so duplex_native_stream_cb's drain task cannot pull
        // session AgentStreamEvent frames mid-flight. spawn_blocking yields the
        // worker and runs the JNI call on the blocking pool instead.
        let callback_ref = Arc::clone(&self.callback_ref);
        let inputs_json = serde_json::to_string(&inputs).unwrap_or_default();
        tokio::task::spawn_blocking(move || {
            let vm_ptr = crate::JVM_RAW.load(std::sync::atomic::Ordering::SeqCst);
            if vm_ptr.is_null() {
                return Err(build_error(
                    StatusCode::ToolExecutionError,
                    "JVM not initialized",
                ));
            }

            let vm = unsafe { jni::JavaVM::from_raw(vm_ptr) }.map_err(|e| {
                build_error(
                    StatusCode::ToolExecutionError,
                    format!("Failed to reconstruct JavaVM: {}", e),
                )
            })?;

            let mut env = vm.attach_current_thread_permanently().map_err(|e| {
                build_error(
                    StatusCode::ToolExecutionError,
                    format!("Failed to attach to JVM: {}", e),
                )
            })?;

            // Run the upcall inside a local frame: blocking-pool threads are
            // permanently attached, so local refs would otherwise accumulate.
            crate::helpers::run_in_local_frame(&mut env, StatusCode::ToolExecutionError, |env| {
                call_java_callback(env, callback_ref.as_ref(), &inputs_json)
            })
        })
        .await
        .map_err(|e| {
            build_error(
                StatusCode::ToolExecutionError,
                format!("JniCallbackTool spawn_blocking join failed: {}", e),
            )
        })?
    }
}
