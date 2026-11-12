//! Bridges a Java `ContextProcessor` into the Rust context pipeline.
//!
//! `ContextEngine.registerProcessor` only filled a Java map. Rust creates
//! processors from its own factory table, so a Java processor never ran.
//! Registering here makes `trigger_*` / `on_*` call back into that instance.
//!
//! The callback gets a snapshot of the current messages. It does not receive a
//! `JniModelContext`, because `addMessages` already holds the context mutex and
//! a nested `getMessages` would lock it again.

use std::sync::atomic::Ordering;
use std::sync::Arc;

use async_trait::async_trait;
use jni::objects::{JObject, JString, JValue};
use jni::JNIEnv;
use serde::Deserialize;

use openjiuwen_core::context::{
    register_processor, ContextProcessor, ContextWindow, ProcessResult, ProcessorContext,
    ProcessorFactory,
};
use openjiuwen_core::models::BaseMessage;

const HOST_CLASS: &str = "com/openjiuwen/core/context/JavaContextProcessorHost";

pub fn register_java_processor_factory(processor_type: &str) {
    let type_name = processor_type.to_string();
    let factory: ProcessorFactory = Arc::new(move |config| match JavaContextProcessor::create(&type_name, &config) {
        Ok(processor) => Box::new(processor) as Box<dyn ContextProcessor + Send>,
        Err(error) => {
            log::warn!(
                "Java ContextProcessor '{}' was not created: {}",
                type_name,
                error
            );
            Box::new(InactiveJavaProcessor) as Box<dyn ContextProcessor + Send>
        }
    });
    register_processor(processor_type, factory);
}

struct JavaContextProcessor {
    processor_type: String,
    instance: jni::objects::GlobalRef,
}

struct InactiveJavaProcessor;

impl JavaContextProcessor {
    fn create(processor_type: &str, config: &serde_json::Value) -> Result<Self, String> {
        let config_json = serde_json::to_string(config).unwrap_or_else(|_| "{}".to_string());
        with_env(|env| {
            let class = crate::helpers::find_class(env, HOST_CLASS)
                .map_err(|error| format!("find JavaContextProcessorHost: {error}"))?;
            let type_name = env
                .new_string(processor_type)
                .map_err(|error| format!("processor type string: {error}"))?;
            let config_name = env
                .new_string(&config_json)
                .map_err(|error| format!("processor config string: {error}"))?;
            let created = env
                .call_static_method(
                    class,
                    "instantiate",
                    "(Ljava/lang/String;Ljava/lang/String;)Lcom/openjiuwen/core/context/processor/ContextProcessor;",
                    &[
                        JValue::Object(&JObject::from(type_name)),
                        JValue::Object(&JObject::from(config_name)),
                    ],
                )
                .map_err(|error| format!("instantiate: {error}"))?;
            let object = created
                .l()
                .map_err(|error| format!("instantiate result: {error}"))?;
            if object.is_null() {
                return Err("instantiate returned null".to_string());
            }
            let instance = env
                .new_global_ref(object)
                .map_err(|error| format!("global ref: {error}"))?;
            Ok(Self {
                processor_type: processor_type.to_string(),
                instance,
            })
        })
    }
}

#[async_trait]
impl ContextProcessor for JavaContextProcessor {
    fn processor_type(&self) -> &str {
        &self.processor_type
    }

    fn trigger_add_messages(
        &mut self,
        context: &dyn ProcessorContext,
        messages_to_add: &[BaseMessage],
    ) -> bool {
        self.call_trigger("triggerAddMessages", context, messages_to_add, None)
    }

    async fn on_add_messages(
        &mut self,
        context: &mut dyn ProcessorContext,
        messages_to_add: Vec<BaseMessage>,
    ) -> ProcessResult {
        let reply = self.call_hook("onAddMessages", context, &messages_to_add, None);
        apply_reply(context, reply, Some(messages_to_add), None)
    }

    fn trigger_get_context_window(
        &mut self,
        context: &dyn ProcessorContext,
        window: &ContextWindow,
    ) -> bool {
        self.call_trigger("triggerGetContextWindow", context, &[], Some(window))
    }

    async fn on_get_context_window(
        &mut self,
        context: &mut dyn ProcessorContext,
        window: ContextWindow,
    ) -> ProcessResult {
        let reply = self.call_hook("onGetContextWindow", context, &[], Some(&window));
        apply_reply(context, reply, None, Some(window))
    }
}

#[async_trait]
impl ContextProcessor for InactiveJavaProcessor {
    fn processor_type(&self) -> &str {
        "InactiveJavaProcessor"
    }
}

impl JavaContextProcessor {
    fn call_trigger(
        &self,
        method: &'static str,
        context: &dyn ProcessorContext,
        batch: &[BaseMessage],
        window: Option<&ContextWindow>,
    ) -> bool {
        match self.call_bool(method, context, batch, window) {
            Ok(value) => value,
            Err(error) => {
                log::warn!("{} failed for '{}': {}", method, self.processor_type, error);
                false
            }
        }
    }

    fn call_hook(
        &self,
        method: &'static str,
        context: &dyn ProcessorContext,
        batch: &[BaseMessage],
        window: Option<&ContextWindow>,
    ) -> Result<HookReply, String> {
        let json = self.call_string(method, context, batch, window)?;
        serde_json::from_str(&json).map_err(|error| format!("parse {method} reply: {error}; body={json}"))
    }

    fn call_bool(
        &self,
        method: &'static str,
        context: &dyn ProcessorContext,
        batch: &[BaseMessage],
        window: Option<&ContextWindow>,
    ) -> Result<bool, String> {
        let args = hook_args(context, batch, window)?;
        with_env(|env| {
            let class = crate::helpers::find_class(env, HOST_CLASS)
                .map_err(|error| format!("find host: {error}"))?;
            let existing = env.new_string(&args.existing_json).map_err(|error| error.to_string())?;
            let payload = env.new_string(&args.payload_json).map_err(|error| error.to_string())?;
            let session_id = env.new_string(&args.session_id).map_err(|error| error.to_string())?;
            let context_id = env.new_string(&args.context_id).map_err(|error| error.to_string())?;
            let value = env
                .call_static_method(
                    class,
                    method,
                    "(Lcom/openjiuwen/core/context/processor/ContextProcessor;Ljava/lang/String;Ljava/lang/String;Ljava/lang/String;Ljava/lang/String;)Z",
                    &[
                        JValue::Object(self.instance.as_obj()),
                        JValue::Object(&JObject::from(existing)),
                        JValue::Object(&JObject::from(payload)),
                        JValue::Object(&JObject::from(session_id)),
                        JValue::Object(&JObject::from(context_id)),
                    ],
                )
                .map_err(|error| format!("call {method}: {error}"))?;
            value.z().map_err(|error| format!("{method} boolean: {error}"))
        })
    }

    fn call_string(
        &self,
        method: &'static str,
        context: &dyn ProcessorContext,
        batch: &[BaseMessage],
        window: Option<&ContextWindow>,
    ) -> Result<String, String> {
        let args = hook_args(context, batch, window)?;
        with_env(|env| {
            let class = crate::helpers::find_class(env, HOST_CLASS)
                .map_err(|error| format!("find host: {error}"))?;
            let existing = env.new_string(&args.existing_json).map_err(|error| error.to_string())?;
            let payload = env.new_string(&args.payload_json).map_err(|error| error.to_string())?;
            let session_id = env.new_string(&args.session_id).map_err(|error| error.to_string())?;
            let context_id = env.new_string(&args.context_id).map_err(|error| error.to_string())?;
            let value = env
                .call_static_method(
                    class,
                    method,
                    "(Lcom/openjiuwen/core/context/processor/ContextProcessor;Ljava/lang/String;Ljava/lang/String;Ljava/lang/String;Ljava/lang/String;)Ljava/lang/String;",
                    &[
                        JValue::Object(self.instance.as_obj()),
                        JValue::Object(&JObject::from(existing)),
                        JValue::Object(&JObject::from(payload)),
                        JValue::Object(&JObject::from(session_id)),
                        JValue::Object(&JObject::from(context_id)),
                    ],
                )
                .map_err(|error| format!("call {method}: {error}"))?;
            let object = value.l().map_err(|error| format!("{method} result: {error}"))?;
            if object.is_null() {
                return Err(format!("{method} returned null"));
            }
            let text: String = env
                .get_string(&JString::from(object))
                .map_err(|error| format!("{method} string: {error}"))?
                .into();
            Ok(text)
        })
    }
}

struct HookArgs {
    existing_json: String,
    payload_json: String,
    session_id: String,
    context_id: String,
}

fn hook_args(
    context: &dyn ProcessorContext,
    batch: &[BaseMessage],
    window: Option<&ContextWindow>,
) -> Result<HookArgs, String> {
    let payload_json = match window {
        Some(window) => serde_json::to_string(window).map_err(|error| error.to_string())?,
        None => serde_json::to_string(batch).map_err(|error| error.to_string())?,
    };
    Ok(HookArgs {
        existing_json: serde_json::to_string(context.messages()).map_err(|error| error.to_string())?,
        payload_json,
        session_id: context.session_id().to_string(),
        context_id: context.context_id().to_string(),
    })
}

#[derive(Deserialize)]
struct HookReply {
    #[serde(default)]
    passthrough: bool,
    #[serde(default)]
    messages: Vec<BaseMessage>,
    context_messages: Option<Vec<BaseMessage>>,
    context_window: Option<ContextWindow>,
}

fn apply_reply(
    context: &mut dyn ProcessorContext,
    reply: Result<HookReply, String>,
    original_batch: Option<Vec<BaseMessage>>,
    original_window: Option<ContextWindow>,
) -> ProcessResult {
    let reply = match reply {
        Ok(reply) => reply,
        Err(error) => {
            log::warn!("Java ContextProcessor hook failed: {error}");
            return match original_window {
                Some(window) => ProcessResult::of_context_window(None, window),
                None => ProcessResult::of_messages(None, original_batch.unwrap_or_default()),
            };
        }
    };
    if let Some(messages) = reply.context_messages {
        context.set_messages(messages);
    }
    if let Some(window) = original_window {
        return ProcessResult::of_context_window(None, reply.context_window.unwrap_or(window));
    }
    let batch = if reply.passthrough {
        original_batch.unwrap_or(reply.messages)
    } else {
        reply.messages
    };
    ProcessResult::of_messages(None, batch)
}

fn with_env<T>(body: impl FnOnce(&mut JNIEnv) -> Result<T, String>) -> Result<T, String> {
    let vm_ptr = crate::JVM_RAW.load(Ordering::SeqCst);
    if vm_ptr.is_null() {
        return Err("JVM is not initialized".to_string());
    }
    let vm = unsafe { jni::JavaVM::from_raw(vm_ptr) }.map_err(|error| error.to_string())?;
    let mut env = vm
        .attach_current_thread_permanently()
        .map_err(|error| format!("attach JVM thread: {error}"))?;
    let result = body(&mut env);
    if env.exception_check().unwrap_or(false) {
        let _ = env.exception_describe();
        let _ = env.exception_clear();
        if result.is_ok() {
            return Err("Java ContextProcessor threw an exception".to_string());
        }
    }
    result
}
