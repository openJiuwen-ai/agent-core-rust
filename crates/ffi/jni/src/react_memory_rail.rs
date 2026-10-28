//! JNI adapter for attaching the standalone ReAct long-term memory rail.

use std::collections::HashMap;
use std::sync::{Arc, Mutex, OnceLock};

use jni::JNIEnv;
use jni::objects::{JClass, JString};
use jni::sys::jstring;
use openjiuwen_core::agents::rail::AgentRail;
use openjiuwen_core::agents::{BaseAgent, ReActAgent, ReActAgentMemoryRail};
use openjiuwen_core::common::exception::BaseError;
use openjiuwen_core::memory::long_term::LongTermMemory;
use openjiuwen_core::memory::long_term_memory_contract::AgentMemoryConfig;

use crate::agent_memory::{config_error, response};
use crate::jni_agent_lifecycle::{
    agent_instance_key, register_agent_cleanup, unregister_agent_cleanup,
};
use crate::long_term_memory::MemoryHandle;
use openjiuwen_core::duplexagent::agent_registry::get_react_agent_instance;

const CLASS_PATH: &str = "com/openjiuwen/jni/JniReActAgentMemoryRail";

#[derive(Clone, Default)]
struct MemoryMetadata {
    secrets: Vec<String>,
    attachment_id: Option<String>,
    rail: Option<ReActAgentMemoryRail>,
    rail_key: Option<usize>,
    cleanup_id: Option<u64>,
}

static MEMORY_METADATA: OnceLock<Mutex<HashMap<usize, MemoryMetadata>>> = OnceLock::new();

fn metadata_registry() -> &'static Mutex<HashMap<usize, MemoryMetadata>> {
    MEMORY_METADATA.get_or_init(|| Mutex::new(HashMap::new()))
}

fn metadata(agent_key: usize) -> MemoryMetadata {
    metadata_registry()
        .lock()
        .expect("ReAct memory metadata lock")
        .get(&agent_key)
        .cloned()
        .unwrap_or_default()
}

fn store_metadata(agent_key: usize, metadata: MemoryMetadata) {
    metadata_registry()
        .lock()
        .expect("ReAct memory metadata lock")
        .insert(agent_key, metadata);
}

fn remove_metadata(agent_key: usize) {
    metadata_registry()
        .lock()
        .expect("ReAct memory metadata lock")
        .remove(&agent_key);
}

fn is_current_agent(instance_id: &str, agent: &Arc<tokio::sync::Mutex<ReActAgent>>) -> bool {
    get_react_agent_instance(instance_id).is_some_and(|registered| Arc::ptr_eq(&registered, agent))
}

async fn install_rail(
    agent: &mut ReActAgent,
    engine: std::sync::Arc<LongTermMemory>,
    scope_id: &str,
    config: AgentMemoryConfig,
    vector_enabled: bool,
    metadata: &mut MemoryMetadata,
) -> Result<(), BaseError> {
    let rail = ReActAgentMemoryRail::new(engine)
        .with_config(scope_id, config)
        .with_vector_enabled(vector_enabled);
    let boxed: Box<dyn AgentRail> = Box::new(rail.clone());
    let key = boxed.as_ref() as *const dyn AgentRail as *const () as usize;
    agent.register_rail(boxed).await?;
    if let Some(old_key) = metadata.rail_key {
        if let Err(error) = agent.unregister_rail_by_key(old_key).await {
            let _ = agent.unregister_rail_by_key(key).await;
            return Err(error);
        }
    }
    metadata.rail = Some(rail);
    metadata.rail_key = Some(key);
    Ok(())
}

async fn remove_rail(
    agent: &mut ReActAgent,
    metadata: &mut MemoryMetadata,
) -> Result<(), BaseError> {
    if let Some(key) = metadata.rail_key {
        agent.unregister_rail_by_key(key).await?;
    }
    metadata.rail = None;
    metadata.rail_key = None;
    metadata.attachment_id = None;
    metadata.secrets.clear();
    Ok(())
}

async fn attach_memory(
    agent: &mut ReActAgent,
    memory: MemoryHandle,
    scope_id: &str,
    config: AgentMemoryConfig,
    attachment_id: &str,
    metadata: &mut MemoryMetadata,
) -> Result<serde_json::Value, BaseError> {
    if attachment_id.trim().is_empty() {
        return Err(config_error("Memory attachment id must not be empty"));
    }
    let MemoryHandle {
        engine,
        vector_enabled,
        secrets,
    } = memory;
    install_rail(agent, engine, scope_id, config, vector_enabled, metadata).await?;
    metadata.secrets = secrets;
    metadata.attachment_id = Some(attachment_id.to_owned());
    Ok(serde_json::json!({
        "status":"ok",
        "agent_type":"react",
        "memory_rail_registered":metadata.rail.is_some(),
        "attachment_id":attachment_id
    }))
}

async fn detach_memory(
    agent: &mut ReActAgent,
    attachment_id: &str,
    metadata: &mut MemoryMetadata,
) -> Result<serde_json::Value, BaseError> {
    if metadata.attachment_id.as_deref() != Some(attachment_id) {
        return Ok(serde_json::json!({"status":"ok", "detached":false}));
    }
    remove_rail(agent, metadata).await?;
    Ok(serde_json::json!({
        "status":"ok",
        "detached":true,
        "memory_rail_registered":false
    }))
}

fn read_string(env: &mut JNIEnv, value: JString) -> Result<String, BaseError> {
    if value.is_null() {
        return Err(config_error("Memory rail arguments must not be null"));
    }
    env.get_string(&value)
        .map(|value| value.into())
        .map_err(|_| config_error("Invalid memory rail string argument"))
}

fn result(
    env: &mut JNIEnv,
    secrets: &[String],
    value: Result<serde_json::Value, BaseError>,
) -> jstring {
    response(env, value, secrets)
}

pub fn register_react_agent_memory_rail_methods(env: &mut JNIEnv) {
    let methods = [
        jni::NativeMethod {
            name: "attach".into(),
            sig: "(Ljava/lang/String;Ljava/lang/String;Ljava/lang/String;Ljava/lang/String;Ljava/lang/String;)Ljava/lang/String;".into(),
            fn_ptr: native_attach as *mut std::ffi::c_void,
        },
        jni::NativeMethod {
            name: "detach".into(),
            sig: "(Ljava/lang/String;Ljava/lang/String;)Ljava/lang/String;".into(),
            fn_ptr: native_detach as *mut std::ffi::c_void,
        },
        jni::NativeMethod {
            name: "waitForMemory".into(),
            sig: "(Ljava/lang/String;)Ljava/lang/String;".into(),
            fn_ptr: native_wait_for_memory as *mut std::ffi::c_void,
        },
    ];
    if let Err(error) = env.register_native_methods(CLASS_PATH, &methods) {
        let _ = env.exception_clear();
        log::warn!("ReActAgent memory rail JNI methods unavailable: {error}");
    }
}

extern "system" fn native_attach(
    mut env: JNIEnv,
    _class: JClass,
    instance_id: JString,
    attachment_id: JString,
    scope_id: JString,
    memory_id: JString,
    config_json: JString,
) -> jstring {
    let args = (|| {
        Ok((
            read_string(&mut env, instance_id)?,
            read_string(&mut env, attachment_id)?,
            read_string(&mut env, scope_id)?,
            read_string(&mut env, memory_id)?,
            read_string(&mut env, config_json)?,
        ))
    })();
    let (instance_id, attachment_id, scope_id, memory_id, config_json) = match args {
        Ok(args) => args,
        Err(error) => return response(&mut env, Err(error), &[]),
    };
    let Some(handle) = get_react_agent_instance(&instance_id) else {
        return response(
            &mut env,
            Err(config_error("ReActAgent has been destroyed")),
            &[],
        );
    };
    let agent_key = agent_instance_key(&handle);
    let mut secrets = metadata(agent_key).secrets;
    let memory = match crate::long_term_memory::get_memory(&memory_id) {
        Ok(memory) => memory,
        Err(error) => return response(&mut env, Err(error), &secrets),
    };
    let config: AgentMemoryConfig = match serde_json::from_str(&config_json) {
        Ok(config) => config,
        Err(_) => {
            return response(
                &mut env,
                Err(config_error("Invalid memory rail configuration")),
                &secrets,
            );
        }
    };
    for secret in &memory.secrets {
        if !secrets.contains(secret) {
            secrets.push(secret.clone());
        }
    }
    let fallback_secrets = secrets.clone();
    let (attached, response_secrets) = crate::TOKIO_RUNTIME.block_on(async {
        let mut agent = handle.lock().await;
        if !is_current_agent(&instance_id, &handle) {
            return (Err(config_error("ReActAgent has been destroyed")), secrets);
        }
        let mut memory_metadata = metadata(agent_key);
        let result = attach_memory(
            &mut agent,
            memory,
            &scope_id,
            config,
            &attachment_id,
            &mut memory_metadata,
        )
        .await;
        if result.is_ok() {
            if memory_metadata.cleanup_id.is_none() {
                let cleanup_key = agent_key;
                memory_metadata.cleanup_id = Some(register_agent_cleanup(&handle, move || {
                    remove_metadata(cleanup_key);
                }));
            }
            store_metadata(agent_key, memory_metadata.clone());
            (result, memory_metadata.secrets)
        } else {
            (result, fallback_secrets)
        }
    });
    response(&mut env, attached, &response_secrets)
}

extern "system" fn native_detach(
    mut env: JNIEnv,
    _class: JClass,
    agent_id: JString,
    attachment_id: JString,
) -> jstring {
    let args = (|| {
        Ok((
            read_string(&mut env, agent_id)?,
            read_string(&mut env, attachment_id)?,
        ))
    })();
    let (instance_id, attachment_id) = match args {
        Ok(args) => args,
        Err(error) => return response(&mut env, Err(error), &[]),
    };
    let Some(handle) = get_react_agent_instance(&instance_id) else {
        return response(
            &mut env,
            Err(config_error("ReActAgent has been destroyed")),
            &[],
        );
    };
    let agent_key = agent_instance_key(&handle);
    let (detached, secrets) = crate::TOKIO_RUNTIME.block_on(async {
        let mut agent = handle.lock().await;
        if !is_current_agent(&instance_id, &handle) {
            return (
                Err(config_error("ReActAgent has been destroyed")),
                Vec::new(),
            );
        }
        let mut memory_metadata = metadata(agent_key);
        let secrets = memory_metadata.secrets.clone();
        let value = detach_memory(&mut agent, &attachment_id, &mut memory_metadata).await;
        if value.is_ok()
            && value
                .as_ref()
                .ok()
                .and_then(|value| value["detached"].as_bool())
                == Some(true)
        {
            if let Some(cleanup_id) = memory_metadata.cleanup_id {
                unregister_agent_cleanup(&handle, cleanup_id);
            }
            remove_metadata(agent_key);
        }
        (value, secrets)
    });
    response(&mut env, detached, &secrets)
}

extern "system" fn native_wait_for_memory(
    mut env: JNIEnv,
    _class: JClass,
    agent_id: JString,
) -> jstring {
    let instance_id = match read_string(&mut env, agent_id) {
        Ok(value) => value,
        Err(error) => return response(&mut env, Err(error), &[]),
    };
    let Some(handle) = get_react_agent_instance(&instance_id) else {
        return result(
            &mut env,
            &[],
            Err(config_error("ReActAgent has been destroyed")),
        );
    };
    let agent_key = agent_instance_key(&handle);
    let (waited, secrets) = crate::TOKIO_RUNTIME.block_on(async {
        let _agent = handle.lock().await;
        if !is_current_agent(&instance_id, &handle) {
            return (
                Err(config_error("ReActAgent has been destroyed")),
                Vec::new(),
            );
        }
        let metadata = metadata(agent_key);
        let secrets = metadata.secrets.clone();
        match metadata.rail {
            Some(rail) => rail.wait_for_memory().await,
            None => {
                return (
                    Ok(serde_json::json!({"status":"ok", "attached":false})),
                    secrets,
                );
            }
        }
        .map(|()| {
            (
                Ok(serde_json::json!({"status":"ok", "attached":true})),
                secrets.clone(),
            )
        })
        .unwrap_or_else(|error| (Err(error), secrets))
    });
    result(&mut env, &secrets, waited)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::jni_agent_lifecycle::run_agent_cleanups;

    #[tokio::test]
    async fn stale_attachment_cannot_detach_replacement_memory() {
        let mut agent = ReActAgent::new(openjiuwen_core::agents::AgentCard::new(
            "memory-identity",
            "test",
            "test",
        ));
        let mut metadata = MemoryMetadata::default();
        let first_result = attach_memory(
            &mut agent,
            MemoryHandle {
                engine: std::sync::Arc::new(LongTermMemory::new()),
                vector_enabled: false,
                secrets: vec!["old-secret".into()],
            },
            "scope-one",
            AgentMemoryConfig::default(),
            "attachment-one",
            &mut metadata,
        )
        .await
        .unwrap();
        let first_id = first_result["attachment_id"].as_str().unwrap().to_owned();
        let replacement = std::sync::Arc::new(LongTermMemory::new());
        let second_result = attach_memory(
            &mut agent,
            MemoryHandle {
                engine: replacement.clone(),
                vector_enabled: false,
                secrets: vec!["new-secret".into()],
            },
            "scope-two",
            AgentMemoryConfig::default(),
            "attachment-two",
            &mut metadata,
        )
        .await
        .unwrap();
        let second_id = second_result["attachment_id"].as_str().unwrap();
        assert_ne!(first_id, second_id);
        assert_eq!(metadata.secrets, ["new-secret"]);

        let stale = detach_memory(&mut agent, &first_id, &mut metadata)
            .await
            .unwrap();
        assert_eq!(stale["detached"], false);
        assert!(std::sync::Arc::ptr_eq(
            metadata.rail.as_ref().unwrap().engine(),
            &replacement
        ));
        let current = detach_memory(&mut agent, second_id, &mut metadata)
            .await
            .unwrap();
        assert_eq!(current["detached"], true);
        assert!(metadata.rail.is_none());
        assert!(metadata.attachment_id.is_none());
        assert!(metadata.secrets.is_empty());
        assert_eq!(
            detach_memory(&mut agent, second_id, &mut metadata)
                .await
                .unwrap()["detached"],
            false
        );
    }

    #[test]
    fn destroyed_instance_is_rejected_and_cleanup_does_not_touch_reused_id() {
        let id = "react-memory-instance-cleanup-test";
        let first = ReActAgent::new(openjiuwen_core::agents::AgentCard::new(id, "first", "test"));
        let (old_instance_id, old_handle) =
            openjiuwen_core::duplexagent::agent_registry::register_react_agent(id, first)
                .expect("first agent registered");
        let old_key = agent_instance_key(&old_handle);
        assert!(is_current_agent(&old_instance_id, &old_handle));
        store_metadata(
            old_key,
            MemoryMetadata {
                secrets: vec!["old".into()],
                ..MemoryMetadata::default()
            },
        );
        let cleanup_key = old_key;
        let cleanup_id = register_agent_cleanup(&old_handle, move || {
            remove_metadata(cleanup_key);
        });

        let removed = openjiuwen_core::duplexagent::agent_registry::take_react_agent_instance(
            &old_instance_id,
        )
        .expect("first agent removed");
        assert!(Arc::ptr_eq(&removed, &old_handle));
        assert!(!is_current_agent(&old_instance_id, &old_handle));

        let second = ReActAgent::new(openjiuwen_core::agents::AgentCard::new(
            id, "second", "test",
        ));
        let (new_instance_id, new_handle) =
            openjiuwen_core::duplexagent::agent_registry::register_react_agent(id, second)
                .expect("second agent registered");
        let new_key = agent_instance_key(&new_handle);
        store_metadata(
            new_key,
            MemoryMetadata {
                secrets: vec!["new".into()],
                ..MemoryMetadata::default()
            },
        );

        run_agent_cleanups(&removed);
        assert_eq!(metadata(new_key).secrets, ["new"]);
        assert!(metadata(old_key).secrets.is_empty());
        unregister_agent_cleanup(&removed, cleanup_id);
        openjiuwen_core::duplexagent::agent_registry::take_react_agent_instance(&new_instance_id);
        remove_metadata(new_key);
    }
}
