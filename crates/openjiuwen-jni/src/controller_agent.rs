use jni::objects::{JClass, JObject, JString, JValue};
use jni::sys::jstring;
use jni::JNIEnv;
use jni::JavaVM;
use std::pin::Pin;
use std::sync::atomic::Ordering;
use std::sync::Arc;

use async_trait::async_trait;
use futures::Stream;
use openjiuwen_core::common::exception::BaseError;
use openjiuwen_core::controller::config::ControllerConfig;
use openjiuwen_core::controller::modules::event_handler::{EventHandler, EventHandlerInput};
use openjiuwen_core::controller::modules::react_task_executor::ReactTaskExecutor;
use openjiuwen_core::controller::modules::task_executor::{
    CancelCheckResult, PauseCheckResult, TaskExecutor, TaskExecutorDependencies,
};
use openjiuwen_core::controller::schema::controller_output::ControllerOutputChunk;
use openjiuwen_core::controller::schema::event::InputEvent;
use openjiuwen_core::session::session::{create_agent_session, Session};
use openjiuwen_core::single_agent::agent_card::AgentCard;
use openjiuwen_core::single_agent::base::BaseAgent;
use openjiuwen_core::single_agent::controller_agent::ControllerAgent;
use openjiuwen_core::single_agent::react_agent_config::ReActAgentConfig;

use crate::helpers::*;
use openjiuwen_core::extension::a2a::agent_registry::{
    get_controller_agent, register_controller_agent, remove_controller_agent,
};

const CLASS_PATH: &str = "com/openjiuwen/jni/JniControllerAgent";

pub fn register_controller_agent_methods(env: &mut JNIEnv) {
    let methods = [
        jni::NativeMethod {
            name: jni::strings::JNIString::from("nativeCreate"),
            sig: jni::strings::JNIString::from("(Ljava/lang/String;Ljava/lang/String;Ljava/lang/String;Ljava/lang/String;)Ljava/lang/String;"),
            fn_ptr: ctrl_native_create as *mut std::ffi::c_void,
        },
        jni::NativeMethod {
            name: jni::strings::JNIString::from("invoke"),
            sig: jni::strings::JNIString::from("(Ljava/lang/String;Ljava/lang/String;)Ljava/lang/String;"),
            fn_ptr: ctrl_native_invoke as *mut std::ffi::c_void,
        },
        jni::NativeMethod {
            name: jni::strings::JNIString::from("stream"),
            sig: jni::strings::JNIString::from("(Ljava/lang/String;Ljava/lang/String;)Ljava/lang/String;"),
            fn_ptr: ctrl_native_stream as *mut std::ffi::c_void,
        },
        jni::NativeMethod {
            name: jni::strings::JNIString::from("getCard"),
            sig: jni::strings::JNIString::from("()Ljava/lang/String;"),
            fn_ptr: ctrl_native_get_card as *mut std::ffi::c_void,
        },
        jni::NativeMethod {
            name: jni::strings::JNIString::from("destroy"),
            sig: jni::strings::JNIString::from("()V"),
            fn_ptr: ctrl_native_destroy as *mut std::ffi::c_void,
        },
        jni::NativeMethod {
            name: jni::strings::JNIString::from("setEventHandler"),
            sig: jni::strings::JNIString::from("(Lcom/openjiuwen/jni/JniEventHandler;)V"),
            fn_ptr: native_set_event_handler as *mut std::ffi::c_void,
        },
        jni::NativeMethod {
            name: jni::strings::JNIString::from("addTaskExecutor"),
            sig: jni::strings::JNIString::from("(Ljava/lang/String;Lcom/openjiuwen/jni/JniTaskExecutor;)V"),
            fn_ptr: native_add_task_executor as *mut std::ffi::c_void,
        },
    ];

    env.register_native_methods(CLASS_PATH, &methods)
        .unwrap_or_else(|e| {
            log::error!("Failed to register ControllerAgent native methods: {}", e)
        });
}

fn ctrl_get_agent_id_from_obj(env: &mut JNIEnv, obj: &JObject) -> String {
    get_field_string(env, obj, "agentId")
}

#[no_mangle]
pub extern "system" fn ctrl_native_create(
    mut env: JNIEnv,
    _class: JClass,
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

    // The config JSON carries both ControllerConfig fields (flattened) and an
    // optional `react_config` sub-object (a ReActAgentConfig). Parse the value
    // once and derive both: ControllerConfig keeps its PartialEq derive
    // (ReActAgentConfig doesn't implement it), so react_config lives outside it.
    let config_value: serde_json::Value = if config_str.is_empty() {
        serde_json::Value::Null
    } else {
        serde_json::from_str(&config_str).unwrap_or(serde_json::Value::Null)
    };
    let config: ControllerConfig = serde_json::from_value(config_value.clone()).unwrap_or_default();
    let react_config: Option<ReActAgentConfig> = config_value
        .get("react_config")
        .and_then(|v| serde_json::from_value(v.clone()).ok());

    // 3e gap: gold ControllerConfig has no default_task_type (duplex owns it);
    // the single-agent controller hard-codes the built-in ReAct executor type.
    let default_task_type = "react".to_string();
    let agent = ControllerAgent::new(card.clone(), config);

    // Wire the built-in ReAct task executor for the default task type so
    // JniControllerAgent.invoke runs a real ReAct loop on the no-matcher default
    // path. Without this, invoke finds no executor and returns empty.
    if let Some(rc) = react_config {
        let exec_card = card.clone();
        let builder: Box<dyn Fn(TaskExecutorDependencies) -> Box<dyn TaskExecutor> + Send + Sync> =
            Box::new(move |deps| {
                Box::new(ReactTaskExecutor::new(
                    exec_card.clone(),
                    rc.clone(),
                    deps.task_manager.clone(),
                )) as Box<dyn TaskExecutor>
            });
        crate::TOKIO_RUNTIME.block_on(async {
            agent.add_task_executor(&default_task_type, builder).await;
        });
    }

    let agent_id = agent.card().id().to_string();
    register_controller_agent(&agent_id, agent);

    new_jstring(&mut env, &agent_id)
}

#[no_mangle]
pub extern "system" fn ctrl_native_invoke(
    mut env: JNIEnv,
    obj: JObject,
    inputs_json: JString,
    conversation_id: JString,
) -> jstring {
    let agent_id = ctrl_get_agent_id_from_obj(&mut env, &obj);
    let inputs_str = extract_jstring(&mut env, inputs_json);
    let conv_id_str = extract_optional_jstring(&mut env, conversation_id);

    let agent_arc = get_controller_agent(&agent_id);
    if agent_arc.is_none() {
        return jni_error_json(&mut env, &format!("Agent {} not found", agent_id), 120100);
    }

    let inputs_value: serde_json::Value = serde_json::from_str(&inputs_str)
        .unwrap_or(serde_json::Value::Object(serde_json::Map::new()));

    let result = crate::TOKIO_RUNTIME.block_on(async {
        let agent_arc = agent_arc.unwrap();
        let mut agent = agent_arc.lock().await;

        let session = create_agent_session(conv_id_str.as_deref(), Some(&agent_id));
        agent.invoke(inputs_value, Some(session)).await
    });

    jni_result_or_error(&mut env, result)
}

#[no_mangle]
pub extern "system" fn ctrl_native_stream(
    mut env: JNIEnv,
    obj: JObject,
    inputs_json: JString,
    conversation_id: JString,
) -> jstring {
    let agent_id = ctrl_get_agent_id_from_obj(&mut env, &obj);
    let inputs_str = extract_jstring(&mut env, inputs_json);
    let conv_id_str = extract_optional_jstring(&mut env, conversation_id);

    let agent_arc = get_controller_agent(&agent_id);
    if agent_arc.is_none() {
        return jni_error_json(&mut env, &format!("Agent {} not found", agent_id), 120100);
    }

    let inputs_value: serde_json::Value = serde_json::from_str(&inputs_str)
        .unwrap_or(serde_json::Value::Object(serde_json::Map::new()));

    let input_event = if let Some(query) = inputs_value.get("query").and_then(|q| q.as_str()) {
        InputEvent::from_text(query)
    } else {
        InputEvent::from_json(inputs_value)
    };

    let result = crate::TOKIO_RUNTIME.block_on(async {
        let agent_arc = agent_arc.unwrap();
        let agent = agent_arc.lock().await;

        let session = create_agent_session(conv_id_str.as_deref(), Some(&agent_id));

        let (chunks, _session) = agent.controller().stream(input_event, session).await?;

        let chunks_json: Vec<serde_json::Value> = chunks
            .iter()
            .map(|chunk| serde_json::to_value(chunk).unwrap_or(serde_json::Value::Null))
            .collect();

        Ok(serde_json::Value::Array(chunks_json))
    });

    jni_result_or_error(&mut env, result)
}

#[no_mangle]
pub extern "system" fn ctrl_native_get_card(mut env: JNIEnv, obj: JObject) -> jstring {
    let agent_id = ctrl_get_agent_id_from_obj(&mut env, &obj);
    let agent_arc = get_controller_agent(&agent_id);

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

#[no_mangle]
pub extern "system" fn ctrl_native_destroy(mut env: JNIEnv, obj: JObject) {
    let agent_id = ctrl_get_agent_id_from_obj(&mut env, &obj);
    remove_controller_agent(&agent_id);
}

/// JniEventHandler — wraps a Java JniEventHandler interface as Rust EventHandler trait impl.
pub struct JniEventHandler {
    handler_ref: Arc<jni::objects::GlobalRef>,
}

impl JniEventHandler {
    pub fn new(handler_ref: jni::objects::GlobalRef) -> Self {
        Self {
            handler_ref: Arc::new(handler_ref),
        }
    }

    fn call_java_method(
        &self,
        method_name: &str,
        event_json: &str,
        session_id: &str,
    ) -> Option<serde_json::Value> {
        let vm_ptr = crate::JVM_RAW.load(Ordering::SeqCst);
        if vm_ptr.is_null() {
            log::error!("JVM not initialized for EventHandler callback");
            return None;
        }

        // Reconstruct JavaVM and attach — vm is consumed within this block
        let vm = unsafe { JavaVM::from_raw(vm_ptr) }
            .expect("Failed to reconstruct JavaVM for EventHandler");
        let mut env = vm
            .attach_current_thread_permanently()
            .expect("Failed to attach thread for EventHandler");

        let j_event = env
            .new_string(event_json)
            .unwrap_or_else(|_| env.new_string("").unwrap());
        let j_session = env
            .new_string(session_id)
            .unwrap_or_else(|_| env.new_string("").unwrap());

        let sig = "(Ljava/lang/String;Ljava/lang/String;)Ljava/lang/String;";
        let result = env.call_method(
            self.handler_ref.as_ref(),
            method_name,
            sig,
            &[
                JValue::Object(&j_event.into()),
                JValue::Object(&j_session.into()),
            ],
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
                    None
                } else {
                    serde_json::from_str(&result_str).ok()
                }
            }
            Err(e) => {
                log::error!("Java EventHandler {} call failed: {}", method_name, e);
                None
            }
        }
    }
}

#[async_trait]
impl EventHandler for JniEventHandler {
    async fn handle_input(&self, input: EventHandlerInput) -> Option<serde_json::Value> {
        let event_json = serde_json::to_string(input.event.base()).unwrap_or_default();
        tokio::task::block_in_place(|| {
            self.call_java_method("handleInput", &event_json, &input.session_id)
        })
    }

    async fn handle_task_interaction(&self, input: EventHandlerInput) -> Option<serde_json::Value> {
        let event_json = serde_json::to_string(input.event.base()).unwrap_or_default();
        tokio::task::block_in_place(|| {
            self.call_java_method("handleTaskInteraction", &event_json, &input.session_id)
        })
    }

    async fn handle_task_completion(&self, input: EventHandlerInput) -> Option<serde_json::Value> {
        let event_json = serde_json::to_string(input.event.base()).unwrap_or_default();
        tokio::task::block_in_place(|| {
            self.call_java_method("handleTaskCompletion", &event_json, &input.session_id)
        })
    }

    async fn handle_task_failed(&self, input: EventHandlerInput) -> Option<serde_json::Value> {
        let event_json = serde_json::to_string(input.event.base()).unwrap_or_default();
        tokio::task::block_in_place(|| {
            self.call_java_method("handleTaskFailed", &event_json, &input.session_id)
        })
    }

    async fn handle_follow_up(&self, input: EventHandlerInput) -> Option<serde_json::Value> {
        let event_json = serde_json::to_string(input.event.base()).unwrap_or_default();
        tokio::task::block_in_place(|| {
            self.call_java_method("handleFollowUp", &event_json, &input.session_id)
        })
    }
}

#[no_mangle]
pub extern "system" fn native_set_event_handler(mut env: JNIEnv, obj: JObject, handler: JObject) {
    let agent_id = ctrl_get_agent_id_from_obj(&mut env, &obj);

    let agent_arc = get_controller_agent(&agent_id);
    if agent_arc.is_none() {
        log::error!("Agent {} not found in registry", agent_id);
        return;
    }

    let global_ref = env
        .new_global_ref(&handler)
        .expect("Failed to create GlobalRef for EventHandler");

    let jni_handler = Arc::new(JniEventHandler::new(global_ref));

    let agent_arc = agent_arc.unwrap();
    crate::TOKIO_RUNTIME.block_on(async {
        let agent = agent_arc.lock().await;
        agent.set_event_handler(jni_handler).await;
    });
}

/// JniTaskExecutor — wraps a Java JniTaskExecutor interface as Rust TaskExecutor trait impl.
pub struct JniTaskExecutor {
    executor_ref: Arc<jni::objects::GlobalRef>,
}

impl JniTaskExecutor {
    pub fn new(executor_ref: jni::objects::GlobalRef) -> Self {
        Self {
            executor_ref: Arc::new(executor_ref),
        }
    }

    fn call_java_string_method(
        &self,
        method_name: &str,
        task_id: &str,
        session_id: &str,
    ) -> String {
        let vm_ptr = crate::JVM_RAW.load(Ordering::SeqCst);
        if vm_ptr.is_null() {
            return String::new();
        }

        let vm = unsafe { JavaVM::from_raw(vm_ptr) }
            .expect("Failed to reconstruct JavaVM for TaskExecutor");
        let mut env = vm
            .attach_current_thread_permanently()
            .expect("Failed to attach thread for TaskExecutor");

        let j_task = env
            .new_string(task_id)
            .unwrap_or_else(|_| env.new_string("").unwrap());
        let j_session = env
            .new_string(session_id)
            .unwrap_or_else(|_| env.new_string("").unwrap());

        let sig = "(Ljava/lang/String;Ljava/lang/String;)Ljava/lang/String;";
        let result = env.call_method(
            self.executor_ref.as_ref(),
            method_name,
            sig,
            &[
                JValue::Object(&j_task.into()),
                JValue::Object(&j_session.into()),
            ],
        );

        match result {
            Ok(jvalue) => match jvalue.l() {
                Ok(obj) => {
                    let js = jni::objects::JString::from(obj);
                    env.get_string(&js).map(|s| s.into()).unwrap_or_default()
                }
                Err(_) => String::new(),
            },
            Err(e) => {
                log::error!("Java TaskExecutor {} call failed: {}", method_name, e);
                String::new()
            }
        }
    }

    fn call_java_boolean_method(&self, method_name: &str, task_id: &str, session_id: &str) -> bool {
        let vm_ptr = crate::JVM_RAW.load(Ordering::SeqCst);
        if vm_ptr.is_null() {
            return false;
        }

        let vm = unsafe { JavaVM::from_raw(vm_ptr) }
            .expect("Failed to reconstruct JavaVM for TaskExecutor");
        let mut env = vm
            .attach_current_thread_permanently()
            .expect("Failed to attach thread for TaskExecutor");

        let j_task = env
            .new_string(task_id)
            .unwrap_or_else(|_| env.new_string("").unwrap());
        let j_session = env
            .new_string(session_id)
            .unwrap_or_else(|_| env.new_string("").unwrap());

        let sig = "(Ljava/lang/String;Ljava/lang/String;)Z";
        let result = env.call_method(
            self.executor_ref.as_ref(),
            method_name,
            sig,
            &[
                JValue::Object(&j_task.into()),
                JValue::Object(&j_session.into()),
            ],
        );

        match result {
            Ok(jvalue) => jvalue.z().unwrap_or(false),
            Err(e) => {
                log::error!("Java TaskExecutor {} call failed: {}", method_name, e);
                false
            }
        }
    }
}

#[async_trait]
impl TaskExecutor for JniTaskExecutor {
    async fn execute_ability(
        &self,
        task_id: &str,
        session: &mut Session,
    ) -> Pin<Box<dyn Stream<Item = ControllerOutputChunk> + Send>> {
        let session_id = session.get_session_id().to_string();
        let result_str = tokio::task::block_in_place(|| {
            self.call_java_string_method("executeAbility", task_id, &session_id)
        });

        let chunks: Vec<ControllerOutputChunk> =
            serde_json::from_str(&result_str).unwrap_or_default();

        Box::pin(futures::stream::iter(chunks))
    }

    async fn can_pause(&self, task_id: &str, session_id: &str) -> PauseCheckResult {
        let result_str = tokio::task::block_in_place(|| {
            self.call_java_string_method("canPause", task_id, session_id)
        });
        let result: serde_json::Value =
            serde_json::from_str(&result_str).unwrap_or(serde_json::Value::Null);
        let can = result.get("can").and_then(|c| c.as_bool()).unwrap_or(false);
        let reason = result
            .get("reason")
            .and_then(|r| r.as_str())
            .unwrap_or("")
            .to_string();
        PauseCheckResult::new(can, reason)
    }

    async fn pause(&self, task_id: &str, session_id: &str) -> bool {
        tokio::task::block_in_place(|| self.call_java_boolean_method("pause", task_id, session_id))
    }

    async fn can_cancel(&self, task_id: &str, session_id: &str) -> CancelCheckResult {
        let result_str = tokio::task::block_in_place(|| {
            self.call_java_string_method("canCancel", task_id, session_id)
        });
        let result: serde_json::Value =
            serde_json::from_str(&result_str).unwrap_or(serde_json::Value::Null);
        let can = result.get("can").and_then(|c| c.as_bool()).unwrap_or(false);
        let reason = result
            .get("reason")
            .and_then(|r| r.as_str())
            .unwrap_or("")
            .to_string();
        CancelCheckResult::new(can, reason)
    }

    async fn cancel(&self, task_id: &str, session_id: &str) -> bool {
        tokio::task::block_in_place(|| self.call_java_boolean_method("cancel", task_id, session_id))
    }
}

#[no_mangle]
pub extern "system" fn native_add_task_executor(
    mut env: JNIEnv,
    obj: JObject,
    task_type: JString,
    executor: JObject,
) {
    let agent_id = ctrl_get_agent_id_from_obj(&mut env, &obj);
    let tt_str = extract_jstring(&mut env, task_type);

    let agent_arc = get_controller_agent(&agent_id);
    if agent_arc.is_none() {
        log::error!("Agent {} not found in registry", agent_id);
        return;
    }

    let global_ref = env
        .new_global_ref(&executor)
        .expect("Failed to create GlobalRef for TaskExecutor");

    let jni_executor = Arc::new(JniTaskExecutor::new(global_ref));

    let executor_arc = jni_executor.clone();
    let builder: Box<dyn Fn(TaskExecutorDependencies) -> Box<dyn TaskExecutor> + Send + Sync> =
        Box::new(move |_deps| {
            Box::new(JniTaskExecutorWrapper {
                inner: executor_arc.clone(),
            })
        });

    let agent_arc = agent_arc.unwrap();
    crate::TOKIO_RUNTIME.block_on(async {
        let agent = agent_arc.lock().await;
        agent.add_task_executor(&tt_str, builder).await;
    });
}

struct JniTaskExecutorWrapper {
    inner: Arc<JniTaskExecutor>,
}

#[async_trait]
impl TaskExecutor for JniTaskExecutorWrapper {
    async fn execute_ability(
        &self,
        task_id: &str,
        session: &mut Session,
    ) -> Pin<Box<dyn Stream<Item = ControllerOutputChunk> + Send>> {
        self.inner.execute_ability(task_id, session).await
    }

    async fn can_pause(&self, task_id: &str, session_id: &str) -> PauseCheckResult {
        self.inner.can_pause(task_id, session_id).await
    }

    async fn pause(&self, task_id: &str, session_id: &str) -> bool {
        self.inner.pause(task_id, session_id).await
    }

    async fn can_cancel(&self, task_id: &str, session_id: &str) -> CancelCheckResult {
        self.inner.can_cancel(task_id, session_id).await
    }

    async fn cancel(&self, task_id: &str, session_id: &str) -> bool {
        self.inner.cancel(task_id, session_id).await
    }
}
